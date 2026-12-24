//! The tables with columns of their own, and the presets that come with them.

use slop_media_organizer::{
    folder::{COLUMNS, Column},
    tags::{DatePart, Field},
};

use super::{super::presets::Presets, Arrangement};

/// A table whose columns the user arranges.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::ui) enum Table {
    Files,
    Playlist,
    #[default]
    EditTags,
}

/// What the settings call the built-in presets of each table, in their order.
pub(super) const KEYS: [&str; 2] = ["simple", "advanced"];

const YEAR: Column = Column::DatePart(Field::Date, DatePart::Year);

/// The columns of **Playlist Simple**, which **Files Simple** starts with.
const SONG: [Column; 6] = [
    Column::Tag(Field::Artist),
    Column::Tag(Field::Title),
    Column::Duration,
    Column::Tag(Field::AlbumArtist),
    Column::Tag(Field::Album),
    YEAR,
];

const FILES_SIMPLE: [Column; 7] = [
    Column::Tag(Field::TrackNumber),
    Column::Tag(Field::TrackTotal),
    Column::Tag(Field::DiscNumber),
    Column::Tag(Field::DiscTotal),
    Column::Tag(Field::Genre),
    Column::Folder,
    Column::FileName,
];

const FILES_ADVANCED: [Column; 23] = [
    Column::Tag(Field::Artist),
    Column::Tag(Field::Title),
    Column::Duration,
    Column::Tag(Field::AlbumArtist),
    Column::Tag(Field::Album),
    Column::Tag(Field::ReleaseType),
    Column::Tag(Field::Date),
    Column::Tag(Field::OriginalDate),
    Column::Tag(Field::TrackNumber),
    Column::Tag(Field::TrackTotal),
    Column::Tag(Field::DiscNumber),
    Column::Tag(Field::DiscTotal),
    Column::Tag(Field::Genre),
    Column::Tag(Field::Composer),
    Column::Tag(Field::Label),
    Column::Tag(Field::Comment),
    Column::Format,
    Column::Bitrate,
    Column::SampleRate,
    Column::Channels,
    Column::Size,
    Column::Folder,
    Column::FileName,
];

const PLAYLIST_ADVANCED: [Column; 15] = [
    Column::Tag(Field::Artist),
    Column::Tag(Field::Title),
    Column::Duration,
    Column::Tag(Field::AlbumArtist),
    Column::Tag(Field::Album),
    Column::Tag(Field::Date),
    Column::Tag(Field::TrackNumber),
    Column::Tag(Field::DiscNumber),
    Column::Tag(Field::Genre),
    Column::Tag(Field::Composer),
    Column::Format,
    Column::Bitrate,
    Column::Size,
    Column::Folder,
    Column::FileName,
];

/// The file name comes first, as it tells which file a row changes.
const EDIT_TAGS_SIMPLE: [Column; 11] = [
    Column::FileName,
    Column::Tag(Field::Title),
    Column::Tag(Field::Artist),
    Column::Tag(Field::Album),
    Column::Tag(Field::AlbumArtist),
    Column::Tag(Field::TrackNumber),
    Column::Tag(Field::TrackTotal),
    Column::Tag(Field::DiscNumber),
    Column::Tag(Field::DiscTotal),
    Column::Tag(Field::Date),
    Column::Tag(Field::Genre),
];

impl Table {
    /// What the user reads.
    pub(in crate::ui) const fn name(self) -> &'static str {
        match self {
            Self::Files => "Files",
            Self::Playlist => "Playlist",
            Self::EditTags => "Edit Tags",
        }
    }

    /// The built-in presets, of which the table's default is chosen.
    pub(in crate::ui) fn presets(self) -> Presets<Arrangement> {
        let name = |kind| format!("{} {kind}", self.name());
        let (simple, advanced, default) = match self {
            Self::Files => {
                let shown: Vec<_> = SONG.into_iter().chain(FILES_SIMPLE).collect();
                (only(&shown), with_custom_tags(&FILES_ADVANCED), 0)
            }
            Self::Playlist => (only(&SONG), with_custom_tags(&PLAYLIST_ADVANCED), 0),
            // The columns that an editor usually starts with, in their usual order.
            Self::EditTags => (only(&EDIT_TAGS_SIMPLE), with_others(&[]), 1),
        };
        let built_in = vec![(name("Simple"), simple), (name("Advanced"), advanced)];
        Presets::new(built_in, default)
    }
}

fn arrangement(shown: &[Column], others: bool) -> Arrangement {
    Arrangement {
        columns: shown
            .iter()
            .map(|column| (column.key().into_owned(), true))
            .collect(),
        others,
    }
}

/// These columns and no others.
fn only(shown: &[Column]) -> Arrangement {
    arrangement(shown, false)
}

/// These columns, and the others that a grid usually shows.
fn with_others(shown: &[Column]) -> Arrangement {
    arrangement(shown, true)
}

/// These columns and those of all custom tags.
fn with_custom_tags(shown: &[Column]) -> Arrangement {
    let mut arrangement = with_others(shown);
    let hidden = COLUMNS.iter().filter(|column| !shown.contains(column));
    let hidden = hidden.map(|column| (column.key().into_owned(), false));
    arrangement.columns.extend(hidden);
    arrangement
}
