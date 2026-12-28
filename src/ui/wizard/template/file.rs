//! The templates to choose from, and the file that keeps the choice and the user's own ones.

use std::{collections::HashSet, path::PathBuf};

use gtk::glib;
use media_organizer::tags::Field;

use super::{Entry, Tab, Template, built_in, is_text};
use crate::ui::{
    key_file,
    presets::{self, Presets},
};

/// Where the choice of a template is kept.
const GROUP: &str = "Wizard";
const CHOSEN: &str = "template";

/// How the keys of the tabs of a template start, which are numbered from 1.
const TAB: &str = "tab-";
/// How those of what is in them start.
const TAGS: &str = "tags-";
/// What stands for the custom tags that are nowhere else.
const OTHER_CUSTOM: &str = "other-custom-tags";

pub(in crate::ui::wizard) struct Templates {
    presets: Presets<Template>,
    path: PathBuf,
}

impl Templates {
    /// Read the user's own templates and the choice from the file at `path`.
    pub(in crate::ui::wizard) fn load(path: PathBuf) -> Self {
        let file = key_file::read(&path);
        let mut presets = Presets::new(built_in(), 0);
        presets.load(&file, load);
        if let Ok(chosen) = file.string(GROUP, CHOSEN) {
            let index = presets.names().position(|name| name == chosen);
            presets.choose(index.unwrap_or(0));
        }
        Self { presets, path }
    }

    pub(in crate::ui::wizard) fn names(&self) -> Vec<&str> {
        self.presets.names().collect()
    }

    pub(in crate::ui::wizard) fn index(&self) -> usize {
        self.presets.index()
    }

    pub(in crate::ui::wizard) fn chosen(&self) -> &Template {
        self.presets.chosen()
    }

    pub(in crate::ui::wizard) fn name(&self) -> &str {
        self.names()[self.index()]
    }

    /// Whether the chosen one is the user's own.
    pub(in crate::ui::wizard) fn is_own(&self) -> bool {
        self.presets.own_name().is_some()
    }

    /// Choose a template, also for the next time.
    pub(in crate::ui::wizard) fn choose(&mut self, index: usize) -> Result<(), String> {
        self.presets.choose(index);
        key_file::change(&self.path, |file| {
            file.set_string(GROUP, CHOSEN, self.name());
        })
    }

    /// Whether a template has this name. The case makes no difference.
    pub(in crate::ui::wizard) fn is_taken(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.presets
            .names()
            .any(|other| other.to_lowercase() == name)
    }

    /// A name for a copy of the chosen template.
    pub(in crate::ui::wizard) fn free_name(&self) -> String {
        let mut names = (2..).map(|count| format!("{} {count}", self.name()));
        let free = names.find(|name| !self.is_taken(name));
        free.expect("there are more numbers than templates")
    }

    /// Keep a template and choose it, in place of the chosen one or as another one, unless the file
    /// cannot keep that.
    pub(in crate::ui::wizard) fn save(
        &mut self,
        name: &str,
        template: Template,
        replaces: bool,
    ) -> Result<(), String> {
        let former = self.presets.own_name().filter(|_| replaces);
        key_file::change(&self.path, |file| {
            let store = |file: &_, group: &_| store(&template, file, group);
            presets::replace(file, former, Some((name, store)));
            file.set_string(GROUP, CHOSEN, name);
        })?;
        if replaces {
            self.presets.replace(name, template);
        } else {
            self.presets.save(name, template);
        }
        Ok(())
    }

    /// Forget the chosen template, if it is the user's own, and choose the default.
    pub(in crate::ui::wizard) fn delete(&mut self) -> Result<(), String> {
        let former = self.presets.own_name();
        key_file::change(&self.path, |file| {
            presets::replace(file, former, None::<(_, fn(&_, &_))>);
            file.set_string(GROUP, CHOSEN, self.presets.default_name());
        })?;
        self.presets.delete();
        Ok(())
    }
}

fn store(template: &Template, file: &glib::KeyFile, group: &str) {
    for (number, tab) in (1..).zip(&template.tabs) {
        file.set_string(group, &format!("{TAB}{number}"), &tab.title);
        let entries = tab.entries.iter().map(|entry| match entry {
            Entry::Tag(tag) => tag.key(),
            Entry::OtherCustom => OTHER_CUSTOM.into(),
        });
        let entries: Vec<_> = entries.collect();
        let entries = entries.iter().map(|entry| &**entry);
        key_file::set_texts(file, group, &format!("{TAGS}{number}"), entries);
    }
}

/// Read a template without what this build does not know, and with each tag in one place only. The
/// file keeps the rest until the user changes this template.
fn load(file: &glib::KeyFile, group: &str) -> Option<Template> {
    let mut placed = HashSet::new();
    let tabs = (1..).map_while(|number| {
        let title = file.string(group, &format!("{TAB}{number}")).ok()?;
        let entries = key_file::texts(file, group, &format!("{TAGS}{number}"));
        let entries = entries.unwrap_or_default().into_iter();
        let entries = entries.filter_map(|key| {
            if key == OTHER_CUSTOM {
                return Some(Entry::OtherCustom);
            }
            let tag = Field::from_key(&key).filter(|tag| is_text(*tag));
            tag.map(Entry::Tag)
        });
        Some(Tab {
            title: title.into(),
            entries: entries.filter(|entry| placed.insert(*entry)).collect(),
        })
    });
    let tabs: Vec<_> = tabs.collect();
    (!tabs.is_empty()).then_some(Template { tabs })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use media_organizer::tags::CustomId;

    use super::*;

    fn mine() -> Template {
        let tab = |title: &str, entries: &[Entry]| Tab {
            title: title.to_owned(),
            entries: entries.to_vec(),
        };
        let custom = Entry::Tag(Field::Custom(CustomId(7)));
        Template {
            tabs: vec![
                tab("Mix; one", &[Entry::Tag(Field::Bpm), custom]),
                tab("Empty", &[]),
                tab("Rest", &[Entry::OtherCustom, Entry::Tag(Field::Title)]),
            ],
        }
    }

    #[test]
    fn templates_and_the_choice_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/wizard.ini");
        let mut templates = Templates::load(path.clone());
        assert_eq!((templates.name(), templates.is_own()), ("Default", false));
        assert_eq!(templates.free_name(), "Default 2");
        templates.save("Mine", mine(), false).unwrap();
        assert!(templates.is_taken("mine") && templates.is_taken("DEFAULT"));

        let mut templates = Templates::load(path.clone());
        assert_eq!(templates.names(), ["Default", "Advanced", "Mine"]);
        assert_eq!((templates.name(), templates.is_own()), ("Mine", true));
        assert_eq!(*templates.chosen(), mine());
        let mut changed = mine();
        changed.tabs.pop();
        templates.save("Other", mine(), false).unwrap();
        templates.choose(2).unwrap();
        templates.save("Renamed", changed.clone(), true).unwrap();

        let mut templates = Templates::load(path.clone());
        assert_eq!(
            templates.names(),
            ["Default", "Advanced", "Renamed", "Other"]
        );
        assert_eq!(*templates.chosen(), changed);
        templates.delete().unwrap();
        assert_eq!(templates.name(), "Default");
        let templates = Templates::load(path);
        assert_eq!(templates.names(), ["Default", "Advanced", "Other"]);
        assert_eq!(templates.name(), "Default");
    }

    #[test]
    fn a_file_with_unknown_and_repeated_tags_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wizard.ini");
        let text = "[Wizard]\ntemplate=Mine\n[Preset 1]\nname=Mine\ntab-1=A\n\
                    tags-1=title;a-tag-of-later;title;\ntab-2=B\ntags-2=title;artist;\n\
                    [Preset 2]\nname=Without tabs\n";
        fs::write(&path, text).unwrap();
        let templates = Templates::load(path);
        assert_eq!(templates.names(), ["Default", "Advanced", "Mine"]);
        let entries = |tab: usize| templates.chosen().tabs[tab].entries.clone();
        assert_eq!(entries(0), [Entry::Tag(Field::Title)]);
        assert_eq!(entries(1), [Entry::Tag(Field::Artist)]);
    }

    #[test]
    fn a_change_leaves_the_other_templates_in_the_file_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wizard.ini");
        let of_later = "[Preset 2]\nname=Later\ntab-1=A\ntags-1=title;a-tag-of-later;\n\n\
                        [Preset 7]\nname=Other kind\nlayout=3\n";
        let twice = "[Preset 4]\nname=Mine\ntab-1=Old\ntags-1=artist;\n\n\
                     [Preset 5]\nname=Mine\ntab-1=A\ntags-1=title;\n\n";
        fs::write(
            &path,
            format!("[Wizard]\ntemplate=Mine\n\n{twice}{of_later}"),
        )
        .unwrap();
        let has_later = || {
            let text = fs::read_to_string(&path).unwrap();
            of_later
                .split("\n\n")
                .all(|group| text.contains(group.trim_end()))
        };
        let mut templates = Templates::load(path.clone());
        assert_eq!(templates.names()[2..], ["Later", "Mine"]);
        assert_eq!(templates.chosen().tabs[0].title, "A");
        templates.choose(1).unwrap();
        assert!(has_later());
        assert_eq!(Templates::load(path.clone()).name(), "Advanced");
        templates.save("New", mine(), false).unwrap();
        templates.choose(3).unwrap();
        templates.save("Renamed", mine(), true).unwrap();
        assert!(has_later());

        let mut templates = Templates::load(path.clone());
        assert_eq!(templates.names()[2..], ["Later", "Renamed", "New"]);
        assert_eq!(*templates.chosen(), mine());
        templates.delete().unwrap();
        assert!(has_later());
        let templates = Templates::load(path.clone());
        assert_eq!(templates.names()[2..], ["Later", "New"]);
        assert_eq!(templates.name(), "Default");
    }

    #[test]
    fn a_change_that_cannot_be_kept_is_not_made() {
        let dir = tempfile::tempdir().unwrap();
        // A folder is in the way.
        let mut templates = Templates::load(dir.path().to_owned());
        assert!(templates.save("Mine", mine(), false).is_err());
        assert_eq!(templates.names(), ["Default", "Advanced"]);
        assert_eq!(templates.name(), "Default");
    }
}
