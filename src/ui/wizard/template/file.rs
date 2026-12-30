//! The templates to choose from, and the file that keeps the choice and the user's own ones.

mod share;

use std::{borrow::Cow, collections::HashSet, path::PathBuf};

use gtk::glib;
use media_organizer::tags::Field;

use super::{BUILT_IN, Entry, Tab, TabTitle, Template, built_in};
use crate::ui::{
    key_file,
    presets::{self, Presets},
};

/// Where the choice of a template is kept.
const GROUP: &str = "Wizard";
const CHOSEN: &str = "template";

/// How the keys of the tabs of a template start, which are numbered from 1.
const TAB: &str = "tab-";
/// How the keys start that say that the user typed a title which is also that of a tab that comes
/// with the app. Otherwise, that tab is meant, and has another title in another language.
const TYPED: &str = "typed-";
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
            match BUILT_IN.iter().position(|(name, _)| *name == chosen) {
                Some(index) => presets.choose(index),
                None => presets.choose_named(&chosen),
            }
        }
        Self { presets, path }
    }

    /// What the file calls the chosen template. Those that come with the app have the same name
    /// there in every language.
    fn stored_name(&self) -> &str {
        let built_in = BUILT_IN.get(self.index());
        built_in.map_or_else(|| self.name(), |(name, _)| name)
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
            file.set_string(GROUP, CHOSEN, self.stored_name());
        })
    }

    /// Whether a template has this name. The case makes no difference.
    pub(in crate::ui::wizard) fn is_taken(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.taken().any(|other| other.to_lowercase() == name)
    }

    /// The names that a new template cannot have. The file takes the English ones for those of the
    /// templates that come with the app, whatever the user reads.
    fn taken(&self) -> impl Iterator<Item = &str> {
        self.presets.names().chain(self.presets.built_in_names())
    }

    /// The same without the name of the chosen template, if it is the user's own.
    pub(in crate::ui::wizard) fn others(&self) -> Vec<String> {
        let own = self.presets.own_name().map(str::to_lowercase);
        let others = self.taken().map(ToOwned::to_owned);
        others
            .filter(|name| Some(name.to_lowercase()) != own)
            .collect()
    }

    /// A name for a copy of the chosen template.
    pub(in crate::ui::wizard) fn free_name(&self) -> String {
        self.numbered(self.name())
    }

    fn numbered(&self, name: &str) -> String {
        let mut names = (2..).map(|count| format!("{name} {count}"));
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
            file.set_string(GROUP, CHOSEN, BUILT_IN[0].0);
        })?;
        self.presets.delete();
        Ok(())
    }
}

impl Entry {
    fn key(self) -> Cow<'static, str> {
        match self {
            Self::Tag(tag) => tag.key(),
            Self::OtherCustom => OTHER_CUSTOM.into(),
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        if key == OTHER_CUSTOM {
            return Some(Self::OtherCustom);
        }
        Field::from_key(key)
            .filter(|tag| tag.has_column())
            .map(Self::Tag)
    }
}

fn store(template: &Template, file: &glib::KeyFile, group: &str) {
    for (number, tab) in (1..).zip(&template.tabs) {
        let (title, typed) = tab.title.stored();
        file.set_string(group, &format!("{TAB}{number}"), title);
        if typed {
            file.set_boolean(group, &format!("{TYPED}{number}"), true);
        }
        let entries: Vec<_> = tab.entries.iter().map(|entry| entry.key()).collect();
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
        // Usually, it is not there.
        let typed = file.boolean(group, &format!("{TYPED}{number}"));
        let entries = key_file::texts(file, group, &format!("{TAGS}{number}"));
        let entries = entries.unwrap_or_default().into_iter();
        let entries = entries.filter_map(|key| Entry::from_key(&key));
        Some(Tab {
            title: TabTitle::read(&title, typed.unwrap_or(false)),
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
    use crate::ui::presets::BuiltIn;

    fn mine() -> Template {
        let tab = |title: &str, entries: &[Entry]| Tab {
            title: TabTitle::Own(title.to_owned()),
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
    fn one_template_with_empty_tabs_and_other_custom_tags_can_travel_by_itself() {
        use media_organizer::tags::{Custom, CustomTag};

        let dir = tempfile::tempdir().unwrap();
        let mut list = Templates::load(dir.path().join("wizard.ini"));
        let mut custom = Custom::default();
        custom.insert(CustomTag::named(CustomId(7), "Edition"));
        list.save("My tabs", mine(), false).unwrap();
        let data = list.export(&custom).unwrap();

        let path = dir.path().join("other.ini");
        let mut other = Templates::load(path.clone());
        let mut local = Custom::default();
        local.insert(CustomTag::named(CustomId(7), "Room"));
        local.insert(CustomTag::named(CustomId(9), "Edition"));
        assert_eq!(other.import(&data, &local).unwrap(), None);
        let mut expected = mine();
        expected.tabs[0].entries[1] = Entry::Tag(Field::Custom(CustomId(9)));
        assert_eq!(other.chosen(), &expected);
        assert_eq!(other.name(), "My tabs");
        let warning = other.import(&data, &Custom::default()).unwrap().unwrap();
        assert!(warning.contains("Edition"));
        expected.tabs[0].entries.pop();
        let saved = Templates::load(path);
        assert_eq!(saved.name(), "My tabs 2");
        assert_eq!(saved.chosen(), &expected);
        assert_eq!(
            saved.names(),
            ["Default", "Advanced", "My tabs", "My tabs 2"]
        );
    }

    #[test]
    fn only_a_complete_wizard_template_can_be_imported() {
        use media_organizer::tags::Custom;
        use serde_json::json;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wizard.ini");
        let mut list = Templates::load(path.clone());
        let custom = Custom::default();
        let data = list.export(&custom).unwrap();
        let mut doc: serde_json::Value = serde_json::from_str(&data).unwrap();
        let mut error =
            |doc: &serde_json::Value| list.import(&doc.to_string(), &custom).unwrap_err();
        doc["version"] = 2.into();
        assert!(error(&doc).contains("newer"));
        doc["version"] = 1.into();
        doc["kind"] = "rename".into();
        assert!(error(&doc).contains("Rename Files"));
        doc["kind"] = "wizard".into();
        doc["template"]["tabs"] =
            json!([{"title":"Main","tags":["title"]},{"title":"More","tags":["title"]}]);
        assert!(error(&doc).contains("more than once"));
        doc["template"]["tabs"][1]["tags"] = json!(["new-tag"]);
        assert!(error(&doc).contains("unknown"));
        doc["template"]["tabs"] = json!([{"title":"Main","tags":["custom-3"]}]);
        doc["custom_tags"]["3"] = "Shelf".into();
        assert!(error(&doc).contains("Shelf"));
        for bad in ["", "{", "{}", &data.replace("Default", "A\\u0000B")] {
            assert!(list.import(bad, &custom).is_err());
        }
        assert!(!path.exists());
        assert_eq!(list.name(), "Default");
    }

    #[test]
    fn the_choice_of_a_built_in_template_is_stored_in_english() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wizard.ini");
        let presets = BUILT_IN.into_iter().zip(["Standard", "Avancerad"]);
        let presets =
            presets.map(|((name, template), shown)| BuiltIn::new(name, shown, template()));
        let mut templates = Templates {
            presets: Presets::new(presets.collect(), 0),
            path: path.clone(),
        };
        templates.choose(1).unwrap();
        assert_eq!(templates.names(), ["Standard", "Avancerad"]);
        assert_eq!(templates.name(), "Avancerad");
        assert_eq!(Templates::load(path).name(), "Advanced");
        assert!(templates.is_taken("advanced") && templates.is_taken("avancerad"));
        let data = templates.export(&media_organizer::tags::Custom::default());
        let data = data.unwrap();
        assert!(data.contains("\"Advanced\"") && !data.contains("Avancerad"));
        assert_eq!(
            templates.others(),
            ["Standard", "Avancerad", "Default", "Advanced"]
        );
        // One that was made in another language can keep its name. The built-in one goes by its
        // English name then.
        templates.presets.save("standard", mine());
        assert_eq!(templates.names(), ["Default", "Avancerad", "standard"]);
        assert!(!templates.others().contains(&"Standard".to_owned()));
    }

    #[test]
    fn a_title_that_the_user_typed_is_told_from_that_of_a_built_in_tab() {
        use media_organizer::tags::Custom;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wizard.ini");
        let mut template = BUILT_IN[0].1();
        assert_eq!(template.tabs[1].title, TabTitle::BuiltIn("Album"));
        template.tabs[0].title = TabTitle::Own("Lyrics".to_owned());
        let mut templates = Templates::load(path.clone());
        templates.save("Mine", template.clone(), false).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        for line in ["tab-1=Lyrics", "typed-1=true", "tab-2=Album"] {
            assert!(text.lines().any(|other| other == line), "{line}: {text}");
        }
        assert!(!text.contains("typed-2"), "{text}");
        let mut templates = Templates::load(path);
        assert_eq!(*templates.chosen(), template);

        let data = templates.export(&Custom::default()).unwrap();
        assert_eq!(data.matches("typed").count(), 1, "{data}");
        templates.import(&data, &Custom::default()).unwrap();
        assert_eq!(templates.name(), "Mine 2");
        assert_eq!(*templates.chosen(), template);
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
        assert_eq!(templates.chosen().tabs[0].title.shown(), "A");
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
