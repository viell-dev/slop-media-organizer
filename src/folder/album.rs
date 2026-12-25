//! Which files are of the same album, by their tags.

use std::path::{Path, PathBuf};

use crate::tags::Field;

/// What tells an album apart from others.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Album {
    name: String,
    by: By,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum By {
    Artist(String),
    /// Albums of several artists can have the same name, so the folder decides.
    Folder(PathBuf),
}

impl Album {
    /// The album of the file at `path`, if `text`, which gives the values of its tags, has one.
    #[must_use]
    pub fn of(text: impl Fn(Field) -> String, path: &Path) -> Option<Self> {
        let name = Some(text(Field::Album)).filter(|name| !name.is_empty())?;
        let artist = text(Field::AlbumArtist);
        let by = if artist.is_empty() {
            By::Folder(path.parent().map_or_else(PathBuf::new, Path::to_owned))
        } else {
            By::Artist(artist)
        };
        Some(Self { name, by })
    }
}
