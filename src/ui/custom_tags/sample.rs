//! A file that shows what the definition of a tag does: what it has in the tag's fields, which
//! value is shown, and which fields an edit writes.

use std::path::{Path, PathBuf};

use slop_media_organizer::tags::{self, Custom, Field, Items, Location, TagKind};

/// A file and the text items of its tag.
#[derive(Clone, Debug)]
pub(in crate::ui) struct Sample {
    pub(in crate::ui) path: PathBuf,
    pub(in crate::ui) tag: TagKind,
    pub(in crate::ui) items: Items,
}

/// What a sample has in one of the fields of a tag.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Found {
    /// Empty without any.
    pub(super) values: Vec<String>,
    /// Whether this is the first field with a value, which is the one the tag shows.
    pub(super) shown: bool,
    /// Whether another value for the tag is written to this field. Clearing the tag clears all.
    pub(super) written: bool,
}

/// What a sample has in a field that does not belong to the tag.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Other {
    pub(super) key: String,
    pub(super) values: Vec<String>,
    /// The tag that has the field.
    pub(super) owner: Option<Field>,
}

impl Sample {
    pub(super) fn read(path: &Path) -> Result<Self, tags::Error> {
        let metadata = tags::read(path, &Custom::default())?;
        Ok(Self {
            path: path.to_owned(),
            tag: metadata.tag,
            items: metadata.items,
        })
    }

    pub(super) fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.display().to_string()
    }

    /// The format whose keys say where this file has its tags, if they can be chosen.
    pub(in crate::ui) fn location(&self) -> Option<Location> {
        self.tag.location()
    }

    /// What the file has under each key of a tag, in the order of the keys.
    pub(super) fn found(&self, field: Field, custom: &Custom) -> Vec<Found> {
        // Which fields an edit writes does not depend on the text, unless it clears the tag.
        let edit = ["edited".to_owned()];
        let written = tags::written(self.tag, &self.items, field, &edit, custom);
        let stored = tags::stored(self.tag, &self.items, field, custom);
        let first = stored.iter().position(|stored| !stored.values.is_empty());
        let found = stored.into_iter().enumerate();
        found
            .map(|(index, stored)| Found {
                shown: first == Some(index),
                written: written.contains(&stored.key.as_str()),
                values: stored.values,
            })
            .collect()
    }

    /// Whether the fields of a tag have different values, all of which an edit would replace.
    pub(super) fn disagrees(&self, field: Field, custom: &Custom) -> bool {
        tags::conflict(self.tag, &self.items, field, custom)
    }

    /// The fields with text that do not belong to a tag, first those that belong to no other one.
    pub(super) fn others(&self, field: Field, custom: &Custom) -> Vec<Other> {
        let Some(location) = self.location() else {
            return Vec::new();
        };
        let items = tags::unrelated(self.tag, &self.items, field, custom);
        let mut others: Vec<_> = items
            .map(|(key, values)| Other {
                key: key.to_owned(),
                values: values.into_iter().map(str::to_owned).collect(),
                owner: custom.other_owner(field, location, key),
            })
            .collect();
        others.sort_by_key(|other| other.owner.is_some());
        others
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(items: &[(&str, &str)]) -> Sample {
        Sample {
            path: "a.flac".into(),
            tag: TagKind::Vorbis,
            items: items.iter().copied().collect(),
        }
    }

    fn found(values: &[&str], shown: bool, written: bool) -> Found {
        Found {
            values: values.iter().map(|&value| value.to_owned()).collect(),
            shown,
            written,
        }
    }

    #[test]
    fn the_first_field_with_a_value_is_shown_and_an_edit_writes_every_chosen_field() {
        let sample = sample(&[("LABELNO", "CN-041"), ("CATALOG NUMBER", "41")]);
        let mut custom = Custom::default();
        let field = Field::CatalogNumber;
        assert_eq!(sample.found(field, &custom), [found(&[], false, true)]);
        for key in ["LABELNO", "CATALOG NUMBER"] {
            custom.add_key(field, Location::Vorbis, key).unwrap();
        }
        assert_eq!(
            sample.found(field, &custom),
            [
                found(&[], false, true),
                found(&["CN-041"], true, true),
                found(&["41"], false, true),
            ]
        );
        assert!(sample.disagrees(field, &custom));
        assert_eq!(sample.others(field, &custom), []);
    }

    #[test]
    fn a_further_built_in_field_with_another_value_is_not_written() {
        let sample = sample(&[
            ("ARTIST", "Björk"),
            ("LABEL", "One"),
            ("ORGANIZATION", "Two"),
            ("PUBLISHER", "One"),
            ("SHELF", "3"),
        ]);
        let custom = Custom::default();
        assert_eq!(
            sample.found(Field::Label, &custom),
            [
                found(&["One"], true, true),
                found(&["One"], false, true),
                found(&["Two"], false, false),
            ]
        );
        assert!(!sample.disagrees(Field::Label, &custom));
        let others = sample.others(Field::Label, &custom);
        let others: Vec<_> = others
            .iter()
            .map(|other| (other.key.as_str(), other.owner))
            .collect();
        assert_eq!(others, [("SHELF", None), ("ARTIST", Some(Field::Artist))]);
    }
}
