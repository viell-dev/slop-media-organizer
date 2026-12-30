//! The templates that there are to choose from, and the file that keeps the user's own ones.

mod share;

use std::path::PathBuf;

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    rename::{Action, Place, Template, text},
    tr_in,
};

use crate::ui::key_file;

/// The part of the file that says which template was used last.
const GENERAL: &str = "Rename Files";
const LAST: &str = "last";

/// How the parts of the file with a template each start.
const TEMPLATE: &str = "Template ";
const NAME: &str = "name";
const ACTION: &str = "action";
/// Where its folders are. Without this, they are in the library folder of each file.
const PLACE: &str = "place";
const OTHERS: &str = "other-files";
const EXTENSIONS: &str = "correct-extensions";
/// How the keys of its folders start, which are numbered from 1.
const FOLDER: &str = "folder-";
const FILE: &str = "file";

const ACTIONS: [(Action, &str); 3] = [
    (Action::Rename, "rename"),
    (Action::Move, "move"),
    (Action::Copy, "copy"),
];

/// A template of the user's own.
struct Own {
    /// The part of the file that it is in.
    group: String,
    template: Template,
}

/// Every template, of which one is chosen. An index counts the built-in ones first.
pub(in crate::ui) struct Templates {
    path: PathBuf,
    built_in: Vec<Template>,
    own: Vec<Own>,
    /// Parts of the file with a template that cannot be read, such as one of a later version. They
    /// stay as they are.
    unread: Vec<String>,
    /// The names of those that have one.
    taken: Vec<String>,
    chosen: usize,
}

impl Templates {
    /// Read the templates in the file at `path`, and choose the one that was used last.
    pub(in crate::ui) fn load(path: PathBuf) -> Self {
        let file = key_file::read(&path);
        let mut this = Self {
            path,
            built_in: Template::built_in().into(),
            own: Vec::new(),
            unread: Vec::new(),
            taken: Vec::new(),
            chosen: 0,
        };
        // One that was changed is at the end of the file, but keeps its number.
        let groups = file.groups();
        let groups = groups.iter().map(ToString::to_string);
        let mut groups: Vec<_> = groups.filter(|group| group.starts_with(TEMPLATE)).collect();
        groups.sort_by_key(|group| number(group));
        for group in groups {
            if let Some(template) = read(&file, &group) {
                this.own.push(Own { group, template });
            } else {
                let name = file.string(&group, NAME).ok();
                this.taken.extend(name.map(Into::into));
                this.unread.push(group);
            }
        }
        if let Ok(last) = file.string(GENERAL, LAST) {
            let last = this.all().position(|template| template.name == last);
            this.chosen = last.unwrap_or(0);
        }
        this
    }

    pub(in crate::ui) fn all(&self) -> impl Iterator<Item = &Template> {
        let own = self.own.iter().map(|own| &own.template);
        self.built_in.iter().chain(own)
    }

    /// What each of them is called in a list. Only this translates the names of the built-in ones:
    /// the file, exports, copies and the names that are taken have the English ones. So does the
    /// list if the user has one with the translated name, from the time with another language.
    pub(in crate::ui) fn titles(&self) -> impl Iterator<Item = &str> {
        let built_in = self.built_in.iter().map(|template| {
            let title = title(&template.name);
            let lowercase = title.to_lowercase();
            let mut own = self.own.iter().map(|own| own.template.name.to_lowercase());
            if own.any(|own| own == lowercase) {
                template.name.as_str()
            } else {
                title
            }
        });
        built_in.chain(self.own.iter().map(|own| own.template.name.as_str()))
    }

    /// How many come with the app.
    pub(super) fn built_in(&self) -> usize {
        self.built_in.len()
    }

    pub(in crate::ui) fn index(&self) -> usize {
        self.chosen
    }

    pub(in crate::ui) fn chosen(&self) -> &Template {
        self.all().nth(self.chosen).expect("one is always chosen")
    }

    /// Whether the chosen one is the user's own.
    pub(super) fn is_own(&self) -> bool {
        self.chosen >= self.built_in()
    }

    pub(in crate::ui) fn choose(&mut self, index: usize) {
        if index < self.built_in.len() + self.own.len() {
            self.chosen = index;
        }
    }

    /// Whether a name cannot be given to a template, apart from the chosen one if that is what gets
    /// `renamed`.
    pub(super) fn is_taken(&self, name: &str, renamed: bool) -> bool {
        let mut others = self.all().enumerate();
        let name = name.trim().to_lowercase();
        let alike = |other: &str| other.to_lowercase() == name;
        others.any(|(index, other)| !(renamed && index == self.chosen) && alike(&other.name))
            || self.taken.iter().any(|taken| alike(taken))
            || self.is_shown(&name, renamed)
    }

    /// Whether the list has this name for a built-in template in the language of the app. A template
    /// that got it in another language can keep it.
    fn is_shown(&self, lowercase: &str, renamed: bool) -> bool {
        let alike = |other: &str| other.to_lowercase() == lowercase;
        let mut built_in = self.built_in.iter();
        built_in.any(|template| alike(title(&template.name)))
            && !(renamed && alike(&self.chosen().name))
    }

    /// A copy of a template with a name of its own.
    pub(super) fn copy(&self, template: &Template) -> Template {
        let name = title(&template.name);
        let mut names = (2..).map(|count| format!("{name} {count}"));
        let free = names.find(|name| !self.is_taken(name, false));
        Template {
            name: free.expect("there are more numbers than templates"),
            ..template.clone()
        }
    }

    /// Keep a template, in place of the chosen one if it `replaces` that, and choose it.
    pub(super) fn save(&mut self, template: Template, replaces: bool) -> Result<(), String> {
        let place = self
            .chosen
            .checked_sub(self.built_in())
            .filter(|_| replaces);
        let group = match place {
            Some(own) => self.own[own].group.clone(),
            None => self.free_group(),
        };
        self.change(|file| {
            if was_last(file, &group) {
                file.set_string(GENERAL, LAST, &template.name);
            }
            let _ = file.remove_group(&group);
            write(file, &group, &template);
        })?;
        let own = Own { group, template };
        if let Some(place) = place {
            self.own[place] = own;
        } else {
            self.own.push(own);
            self.chosen = self.built_in() + self.own.len() - 1;
        }
        Ok(())
    }

    /// Forget the chosen template, if it is the user's own, and choose the first one.
    pub(super) fn delete(&mut self) -> Result<(), String> {
        if let Some(own) = self.chosen.checked_sub(self.built_in()) {
            let group = &self.own[own].group;
            self.change(|file| {
                if was_last(file, group) {
                    let _ = file.remove_key(GENERAL, LAST);
                }
                let _ = file.remove_group(group);
            })?;
            self.own.remove(own);
            self.chosen = 0;
        }
        Ok(())
    }

    /// Have the chosen template be the one to start with the next time.
    pub(super) fn remember(&self) {
        let name = self.chosen().name.clone();
        let _ = self.change(|file| file.set_string(GENERAL, LAST, &name));
    }

    fn change(&self, change: impl FnOnce(&glib::KeyFile)) -> Result<(), String> {
        key_file::change(&self.path, change)
    }

    fn free_group(&self) -> String {
        let own = self.own.iter().map(|own| &own.group);
        let last = own
            .chain(&self.unread)
            .filter_map(|group| number(group))
            .max();
        format!("{TEMPLATE}{}", last.unwrap_or(0).saturating_add(1))
    }
}

/// What a built-in template is called in a list, given its English name.
fn title(name: &str) -> &str {
    match name {
        "Loose Tracks" => tr_in!("rename template", "Loose Tracks"),
        "Albums" => tr_in!("rename template", "Albums"),
        _ => name,
    }
}

/// Whether the template in a part of the file was used last.
fn was_last(file: &glib::KeyFile, group: &str) -> bool {
    let last = file.string(GENERAL, LAST).ok();
    last.is_some_and(|last| file.string(group, NAME).is_ok_and(|name| name == last))
}

/// The number of a part of the file.
fn number(group: &str) -> Option<u32> {
    group.strip_prefix(TEMPLATE)?.parse().ok()
}

/// The template in a part of the file, if there is nothing in it that this version does not know.
fn read(file: &glib::KeyFile, group: &str) -> Option<Template> {
    let string = |key: &str| file.string(group, key).ok();
    let known = |key: &str| file.has_key(group, key).unwrap_or(false);
    let switch = |key: &str| {
        if known(key) {
            file.boolean(group, key).ok()
        } else {
            Some(false)
        }
    };
    let action = string(ACTION)?;
    let (action, _) = ACTIONS.into_iter().find(|(_, key)| *key == action)?;
    let place = if known(PLACE) {
        Place::Folder(gio::File::for_uri(&string(PLACE)?).path()?)
    } else {
        Place::Own
    };
    let mut folders = Vec::new();
    while let key = format!("{FOLDER}{}", folders.len() + 1)
        && known(&key)
    {
        folders.push(text::read(&string(&key)?)?);
    }
    let file = text::read(&string(FILE)?)?;
    let name = string(NAME)?.to_string();
    (!name.trim().is_empty() && !file.is_empty()).then_some(Template {
        name,
        action,
        place,
        others: switch(OTHERS)?,
        extensions: switch(EXTENSIONS)?,
        folders,
        file,
    })
}

fn action_key(action: Action) -> &'static str {
    ACTIONS
        .into_iter()
        .find(|(value, _)| *value == action)
        .expect("every action has a key")
        .1
}

fn write(file: &glib::KeyFile, group: &str, template: &Template) {
    file.set_string(group, NAME, &template.name);
    file.set_string(group, ACTION, action_key(template.action));
    if let Place::Folder(folder) = &template.place {
        file.set_string(group, PLACE, &gio::File::for_path(folder).uri());
    }
    file.set_boolean(group, OTHERS, template.others);
    file.set_boolean(group, EXTENSIONS, template.extensions);
    for (index, folder) in template.folders.iter().enumerate() {
        file.set_string(
            group,
            &format!("{FOLDER}{}", index + 1),
            &text::write(folder),
        );
    }
    file.set_string(group, FILE, &text::write(&template.file));
}

#[cfg(test)]
mod tests {
    use std::fs;

    use media_organizer::{
        rename::{Part, Value},
        tags::Field,
    };

    use super::*;

    fn template(name: &str) -> Template {
        Template {
            name: name.to_owned(),
            ..Template::built_in()[1].clone()
        }
    }

    #[test]
    fn the_users_own_templates_are_kept() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("rename.ini");
        let load = || Templates::load(path.clone());
        let mut templates = load();
        assert_eq!(templates.chosen().name, "Loose Tracks");
        assert!(!templates.is_own());

        let mut first = template("  My “albums”; [one] ");
        first.action = Action::Copy;
        first.place = Place::Folder("/media/my player/Müsic".into());
        first.others = false;
        first.extensions = true;
        first.file.push(Part::text(" ; \\ \n="));
        templates.save(first.clone(), false).unwrap();
        assert!(templates.is_own());
        templates.save(template("Second"), false).unwrap();
        let mut loose = Template::built_in()[0].clone();
        loose.name = "Third".to_owned();
        templates.save(loose.clone(), false).unwrap();
        templates.remember();

        let mut templates = load();
        let names: Vec<_> = templates.all().map(|template| &*template.name).collect();
        let own = [&*first.name, "Second", "Third"];
        assert_eq!(names, [&["Loose Tracks", "Albums"], &own[..]].concat());
        assert_eq!(templates.all().nth(2), Some(&first));
        assert_eq!(templates.chosen(), &loose);

        // One that is changed keeps its place, and nothing of the old one stays.
        templates.choose(3);
        templates
            .save(
                Template {
                    name: "Other".to_owned(),
                    ..loose.clone()
                },
                true,
            )
            .unwrap();
        assert_eq!(templates.index(), 3);
        templates.choose(2);
        templates.delete().unwrap();
        assert_eq!(templates.index(), 0);
        let mut templates = load();
        let names: Vec<_> = templates
            .all()
            .skip(2)
            .map(|template| &*template.name)
            .collect();
        assert_eq!(names, ["Other", "Third"]);
        templates.choose(2);
        assert_eq!(templates.chosen().folders, loose.folders);
        assert_eq!(templates.chosen().file, loose.file);

        // A built-in one cannot be deleted.
        templates.choose(1);
        templates.delete().unwrap();
        assert_eq!((templates.index(), templates.all().count()), (1, 4));

        // The one that was used last stays that with another name, but not once it is deleted.
        templates.choose(3);
        templates.save(template("Fourth"), true).unwrap();
        let mut templates = load();
        assert_eq!(templates.chosen().name, "Fourth");
        templates.delete().unwrap();
        assert!(!fs::read_to_string(&path).unwrap().contains("Fourth"));
    }

    #[test]
    fn templates_of_a_later_version_stay_and_keep_their_names() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("rename.ini");
        let later = "[Template 1]\nname=Later\naction=move\nfile={title sparkle=\"2\"}\n\n\
                     [Template 3]\nname=Link\naction=link\nfile={title}\n";
        fs::write(&path, later).unwrap();
        let mut templates = Templates::load(path.clone());
        assert_eq!(templates.all().count(), 2);
        assert!(templates.is_taken("later", false));
        templates.save(template("Mine"), false).unwrap();
        templates.save(template("Mine too"), false).unwrap();
        templates.remember();
        let file = key_file::read(&path);
        assert_eq!(
            file.string("Template 1", "file").unwrap(),
            "{title sparkle=\"2\"}"
        );
        assert_eq!(file.string("Template 3", "action").unwrap(), "link");
        assert_eq!(file.string("Template 4", "name").unwrap(), "Mine");
        assert_eq!(file.string("Template 5", "name").unwrap(), "Mine too");
        assert_eq!(Templates::load(path).chosen().name, "Mine too");
    }

    #[test]
    fn a_copy_gets_a_name_that_is_free() {
        let folder = tempfile::tempdir().unwrap();
        let mut templates = Templates::load(folder.path().join("rename.ini"));
        let albums = template("Albums");
        assert_eq!(templates.copy(&albums).name, "Albums 2");
        templates.save(template("ALBUMS 2"), false).unwrap();
        assert_eq!(templates.copy(&albums).name, "Albums 3");
        assert!(templates.is_taken(" albums ", false) && templates.is_taken("albums 2", false));
        assert!(
            !templates.is_taken("Albums 2", true),
            "it can keep its name"
        );
        assert_eq!(templates.copy(&albums).file, albums.file);
        let title = Part::value(Value::Tag(Field::Title));
        assert!(albums.file.contains(&title));
    }
}
