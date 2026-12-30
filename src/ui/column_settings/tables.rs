//! The tables with columns of their own, and the presets that come with the app.

use media_organizer::{
    folder::{COLUMNS, Column},
    tags::{DatePart, Field},
    tr, tr_mark, translation,
};

use super::Arrangement;
use crate::ui::presets::{self, Presets};

/// A table whose columns the user arranges.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::ui) enum Table {
    Files,
    Playlist,
    #[default]
    EditTags,
}

/// A preset that comes with the app. Every table offers all of them.
pub(super) struct BuiltIn {
    /// What the settings call it.
    pub(super) key: &'static str,
    /// In English.
    pub(super) name: &'static str,
    /// The columns that it shows, in their order.
    shown: &'static [Column],
    /// Whether it also shows the columns of all custom tags.
    custom_tags: bool,
}

const YEAR: Column = Column::DatePart(Field::ReleaseDate, DatePart::Year);
const MONTH: Column = Column::DatePart(Field::ReleaseDate, DatePart::Month);
const DAY: Column = Column::DatePart(Field::ReleaseDate, DatePart::Day);

/// In the order in which the user reads them.
pub(super) const BUILT_IN: [BuiltIn; 5] = [
    BuiltIn {
        key: "files-simple",
        name: tr_mark!("Files Simple"),
        shown: &[
            Column::Tag(Field::Artist),
            Column::Tag(Field::Title),
            Column::Duration,
            Column::Tag(Field::TrackNumber),
            Column::Tag(Field::DiscNumber),
            Column::Tag(Field::Album),
            YEAR,
            Column::Tag(Field::AlbumArtist),
            Column::Tag(Field::Genre),
            Column::Tag(Field::Favorite),
            Column::Tag(Field::Rating),
            Column::Folder,
            Column::FileName,
        ],
        custom_tags: false,
    },
    BuiltIn {
        key: "files-advanced",
        name: tr_mark!("Files Advanced"),
        shown: &[
            Column::Tag(Field::Artist),
            Column::Tag(Field::Title),
            Column::Tag(Field::Subtitle),
            Column::Tag(Field::Version),
            Column::Tag(Field::AlbumArtist),
            Column::Tag(Field::Album),
            Column::Tag(Field::AlbumSubtitle),
            Column::Tag(Field::AlbumVersion),
            Column::Tag(Field::ReleaseDate),
            Column::Tag(Field::TrackNumber),
            Column::Tag(Field::TrackTotal),
            Column::Tag(Field::DiscNumber),
            Column::Tag(Field::DiscTotal),
            Column::Tag(Field::Genre),
            Column::Tag(Field::Favorite),
            Column::Tag(Field::Rating),
            Column::Tag(Field::ReleaseType),
            Column::Tag(Field::CatalogNumber),
            Column::Tag(Field::Label),
            Column::Tag(Field::Bpm),
            Column::Folder,
            Column::FileName,
        ],
        custom_tags: true,
    },
    BuiltIn {
        key: "playlist-simple",
        name: tr_mark!("Playlist Simple"),
        shown: &[
            Column::Tag(Field::Artist),
            Column::Tag(Field::Title),
            Column::Duration,
            Column::Tag(Field::Album),
            YEAR,
            Column::Tag(Field::Genre),
            Column::Tag(Field::Favorite),
            Column::Tag(Field::Rating),
        ],
        custom_tags: false,
    },
    BuiltIn {
        key: "tag-editor-simple",
        name: tr_mark!("Tag Editor Simple"),
        shown: &[
            Column::Tag(Field::TrackNumber),
            Column::Tag(Field::DiscNumber),
            Column::Tag(Field::Artist),
            Column::Tag(Field::Title),
            Column::Tag(Field::AlbumArtist),
            Column::Tag(Field::Album),
            Column::Tag(Field::ReleaseDate),
            Column::Tag(Field::Genre),
        ],
        custom_tags: false,
    },
    BuiltIn {
        key: "tag-editor-advanced",
        name: tr_mark!("Tag Editor Advanced"),
        shown: &[
            Column::Tag(Field::TrackNumber),
            Column::Tag(Field::TrackTotal),
            Column::Tag(Field::DiscNumber),
            Column::Tag(Field::DiscTotal),
            Column::Tag(Field::Artist),
            Column::Tag(Field::Title),
            Column::Tag(Field::Subtitle),
            Column::Tag(Field::Version),
            Column::Tag(Field::AlbumArtist),
            Column::Tag(Field::Album),
            Column::Tag(Field::AlbumSubtitle),
            Column::Tag(Field::AlbumVersion),
            YEAR,
            MONTH,
            DAY,
            Column::Tag(Field::Genre),
            Column::Tag(Field::ArtistSort),
            Column::Tag(Field::TitleSort),
            Column::Tag(Field::AlbumArtistSort),
            Column::Tag(Field::AlbumSort),
            Column::Tag(Field::ReleaseType),
            Column::Tag(Field::CatalogNumber),
            Column::Tag(Field::Label),
            Column::Tag(Field::Bpm),
            Column::Tag(Field::ReplayGainTrackGain),
            Column::Tag(Field::ReplayGainAlbumGain),
            Column::Tag(Field::Lyrics),
        ],
        custom_tags: true,
    },
];

impl BuiltIn {
    pub(super) fn arrangement(&self) -> Arrangement {
        let shown = self.shown.iter().map(|column| (column, true));
        // What is not listed is shown if the app usually does, as it does with custom tags.
        let hidden = COLUMNS
            .iter()
            .filter(|column| self.custom_tags && !self.shown.contains(column))
            .map(|column| (column, false));
        Arrangement {
            columns: shown
                .chain(hidden)
                .map(|(column, shown)| (column.key().into_owned(), shown))
                .collect(),
            others: self.custom_tags,
        }
    }
}

impl Table {
    /// What the user reads.
    pub(in crate::ui) fn name(self) -> &'static str {
        match self {
            // Translators: The name of a table: the files of the library.
            Self::Files => tr!("Files"),
            Self::Playlist => tr!("Playlist"),
            Self::EditTags => tr!("Edit Tags"),
        }
    }

    /// What the settings call the preset that the table starts with.
    const fn default_preset(self) -> &'static str {
        match self {
            Self::Files => "files-simple",
            Self::Playlist => "playlist-simple",
            Self::EditTags => "tag-editor-simple",
        }
    }

    /// The built-in presets, of which the table's default is chosen.
    pub(in crate::ui) fn presets(self) -> Presets<Arrangement> {
        let presets = BUILT_IN.iter();
        let presets = presets.map(|preset| {
            let shown = translation::find(preset.name);
            presets::BuiltIn::new(preset.name, shown, preset.arrangement())
        });
        let default = position(self.default_preset()).expect("there is such a preset");
        Presets::new(presets.collect(), default)
    }
}

/// Which built-in preset the settings mean.
pub(super) fn position(key: &str) -> Option<usize> {
    BUILT_IN.iter().position(|preset| preset.key == key)
}
