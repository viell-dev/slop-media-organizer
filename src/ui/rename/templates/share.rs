//! One Rename Files template. Use the same names, folders and conditions as in the settings.

use media_organizer::{
    rename::{Content, Level, Missing, Test, Value},
    tags::Custom,
    tr,
};
use serde::{Deserialize, Serialize};

use super::{ACTIONS, Action, Place, Template, Templates, action_key, text};
use crate::ui::template_file::{Kind, Tags};
use gtk::{gio, prelude::FileExt};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pattern {
    action: String,
    place: Option<String>,
    others: bool,
    extensions: bool,
    folders: Vec<String>,
    file: String,
}

impl Templates {
    pub(in crate::ui::rename) fn export(&self, custom: &Custom) -> Result<String, String> {
        let template = self.chosen();
        let pattern = Pattern {
            action: action_key(template.action).into(),
            place: match &template.place {
                Place::Own => None,
                Place::Folder(path) => Some(gio::File::for_path(path).uri().into()),
            },
            others: template.others,
            extensions: template.extensions,
            folders: template
                .folders
                .iter()
                .map(|level| text::write(level))
                .collect(),
            file: text::write(&template.file),
        };
        let tags = template.values().filter_map(|value| match value {
            Value::Tag(field) => Some(field),
            _ => None,
        });
        Kind::Rename.write(&template.name, pattern, tags, custom)
    }

    pub(in crate::ui::rename) fn import(
        &mut self,
        data: &str,
        custom: &Custom,
    ) -> Result<Option<String>, String> {
        let (name, pattern, mut tags) = Kind::Rename.read::<Pattern>(data, custom)?;
        let (action, _) = ACTIONS
            .into_iter()
            .find(|(_, key)| *key == pattern.action)
            .ok_or_else(|| tr!("The template has an unknown action."))?;
        let place = if let Some(uri) = pattern.place {
            let path = gio::File::for_uri(&uri)
                .path()
                .filter(|path| path.is_absolute())
                .ok_or_else(|| tr!("The destination folder is not a path on this computer."))?;
            Place::Folder(path)
        } else {
            Place::Own
        };
        if action == Action::Rename && !pattern.folders.is_empty() {
            return Err(tr!("A template that only renames files cannot make folders.").into());
        }
        let folders = pattern
            .folders
            .iter()
            .map(|part| level(part, &mut tags))
            .collect::<Result<_, _>>()?;
        let file = level(&pattern.file, &mut tags)?;
        if file.is_empty() {
            return Err(tags.empty(tr!("The template has no usable file name.")));
        }
        let mut template = Template {
            name,
            action,
            place,
            others: pattern.others,
            extensions: pattern.extensions,
            folders,
            file,
        }
        .tidy();
        if self.is_taken(&template.name, false) {
            template = self.copy(&template);
        }
        self.save(template, false)?;
        Ok(tags.warning())
    }
}

fn level(source: &str, tags: &mut Tags) -> Result<Level, String> {
    let parts = text::read(source)
        .ok_or_else(|| tr!("The template has an invalid file or folder name."))?;
    let mut level = Vec::new();
    for mut part in parts {
        if matches!(&part.content, Content::Text(text) if text.is_empty()) {
            return Err(tr!("The template has an empty text part.").into());
        }
        // Never make a conditional part unconditional, even when only the comparison is missing.
        let mut keep = true;
        let mut resolve = |value: &mut Value| -> Result<(), String> {
            if let Value::Tag(field) = value {
                if !field.has_text_column() {
                    return Err(tr!("A tag in the template cannot be used in names.").into());
                }
                keep &= tags.resolve(field)?;
            }
            Ok(())
        };
        if let Content::Value(written) = &mut part.content {
            if !(1..=9).contains(&written.digits)
                || written.length > 999
                || written.unknown.chars().count() > 1
            {
                return Err(tr!("The template has an invalid number or length setting.").into());
            }
            resolve(&mut written.value)?;
            if let Missing::Other(other, _) = &mut written.missing {
                resolve(other)?;
            }
        }
        for condition in &mut part.when.conditions {
            resolve(&mut condition.value)?;
            if let Test::SameAs(other) | Test::DiffersFrom(other) = &mut condition.test {
                resolve(other)?;
            }
        }
        if keep {
            level.push(part);
        }
    }
    Ok(level)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use media_organizer::tags::{CustomId, CustomTag};

    use super::*;

    #[test]
    fn folders_conditions_and_fallbacks_follow_the_custom_tag_to_another_library() {
        let dir = tempfile::tempdir().unwrap();
        let mut source = Templates::load(dir.path().join("source.ini"));
        let mut custom = Custom::default();
        custom.insert(CustomTag::named(CustomId(7), "Edition"));
        custom.insert(CustomTag::named(CustomId(8), "Unused"));
        let mut album = Template::built_in()[1].clone();
        album.action = Action::Copy;
        album.place = Place::Folder(dir.path().join("New folder"));
        album.extensions = true;
        album.folders.push(text::read("{custom-7}").unwrap());
        let pattern = r#"{artist or=custom-7 missing="Various"}{" — " if=custom-7 there}{album if=title differs="custom-7"}{title}"#;
        album.file = text::read(pattern).unwrap();
        source.save(album.clone(), false).unwrap();
        let data = source.export(&custom).unwrap();
        assert!(!data.contains("Unused"));

        let mut local = Custom::default();
        local.insert(CustomTag::named(CustomId(7), "Shelf"));
        local.insert(CustomTag::named(CustomId(3), "EDITION"));
        let path = dir.path().join("local.ini");
        let mut dest = Templates::load(path.clone());
        assert_eq!(dest.import(&data, &local).unwrap(), None);
        album.name.push_str(" 2");
        *album.folders.last_mut().unwrap() = text::read("{custom-3}").unwrap();
        album.file = text::read(&pattern.replace("custom-7", "custom-3")).unwrap();
        assert_eq!(*dest.chosen(), album);
        assert!(Templates::load(path).all().any(|t| t == &album));

        local.remove(CustomId(3));
        let warning = dest.import(&data, &local).unwrap().unwrap();
        assert!(warning.contains("Edition"));
        assert_eq!(dest.chosen().name, "Albums 3");
        assert_eq!(dest.chosen().file, text::read("{title}").unwrap());
        assert_eq!(dest.chosen().folders.len(), album.folders.len() - 1);
    }

    #[test]
    fn a_bad_file_leaves_the_choice_and_the_settings_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rename.ini");
        let mut list = Templates::load(path.clone());
        let custom = Custom::default();
        list.choose(1);
        list.remember();
        let before = fs::read(&path).unwrap();
        let data = list.export(&custom).unwrap();
        let mut doc: serde_json::Value = serde_json::from_str(&data).unwrap();
        for bad in [
            "{title}{bad}",
            "{title digits=0}",
            r#"{""}"#,
            "{custom-7}",
            "{pictures}",
            "",
        ] {
            doc["template"]["file"] = bad.into();
            assert!(list.import(&doc.to_string(), &custom).is_err());
        }
        doc["template"]["file"] = "{custom-7}".into();
        doc["custom_tags"]["7"] = "Shelf".into();
        assert!(
            list.import(&doc.to_string(), &custom)
                .unwrap_err()
                .contains("Shelf")
        );
        assert_eq!(list.index(), 1);
        assert_eq!(list.all().count(), 2);
        assert_eq!(fs::read(path).unwrap(), before);
    }
}
