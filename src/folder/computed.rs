//! Columns of the user's own that show a text made of several values of a file.

use crate::{
    library::Entry,
    rename::{self, Level, Part, Value, Written},
    tags::{Custom, Field},
    tr_mark_in, translation,
};

/// Identifies a computed column for as long as the user keeps it. A column made after it was deleted
/// has another one.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ComputedId(pub u32);

/// A column whose texts are made of the values of each file. It cannot be edited.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Computed {
    /// Which column it is.
    pub id: ComputedId,
    /// Its heading.
    pub name: String,
    /// What it shows, as in a template for file names.
    pub parts: Level,
}

const TITLE: ComputedId = ComputedId(1);
const FULL_TITLE: &str = tr_mark_in!("file column", "Full title");

impl Computed {
    /// Translate the original heading as long as it still belongs to the built-in column.
    /// The settings keep its English name even after another column has been added.
    #[must_use]
    pub fn display_name(&self) -> &str {
        if self.id == TITLE && self.name == FULL_TITLE {
            translation::find_in("file column", FULL_TITLE)
        } else {
            &self.name
        }
    }

    /// The columns that come with the app, which the user can change and delete.
    #[must_use]
    pub fn built_in() -> Vec<Self> {
        let around = |before: &str, field, after: &str| -> Part {
            Written {
                before: before.to_owned(),
                after: after.to_owned(),
                ..Written::new(Value::Tag(field))
            }
            .into()
        };
        vec![Self {
            id: TITLE,
            name: FULL_TITLE.to_owned(),
            parts: vec![
                Part::value(Value::Tag(Field::Title)),
                around(" - ", Field::Subtitle, ""),
                around(" (", Field::Version, ")"),
            ],
        }]
    }

    /// What it shows for a file or a song within one, without spaces around it. Whether the sound of a
    /// file is lossless takes a look into some files, which is too slow for a column.
    #[must_use]
    pub fn text(&self, entry: &Entry, custom: &Custom) -> String {
        let text = rename::level(&self.parts, &|value| value.of(entry, None, custom));
        text.trim().to_owned()
    }
}
