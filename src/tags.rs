//! Read audio properties and edit the tags of a file without a display.
//!
//! A file can have several kinds of metadata, such as `ID3v2` and `ID3v1` ([`Location`]). A read
//! gives every text item of each by its native key ([`Tags`]). What these mean is up to the
//! definitions in [`Custom`]: every [`Field`] has one list of keys over all kinds of metadata, and
//! the first one with a value gives the field its value ([`InFile`]). The built-in lists follow
//! [MusicBrainz Picard's mapping](https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html)
//! and know where other programs store the same. A custom tag ([`CustomTag`]) is a field whose keys
//! the user chose. As the items outlive the read, the values can be found again for other
//! definitions without the file.
//!
//! Each kind of metadata in each format, and each key of a field, has a [`Use`]: whether the app
//! reads it, writes it or takes it out of the file. From those, the edits and the values that only
//! the library has, a [`Plan`] works out what a save changes in a file. [`save::Change`] does that
//! in a copy, reads it back, and puts it in the place of the file if it is as planned.

mod binary;
mod custom;
mod date;
mod error;
mod format;
mod genre;
mod id3;
mod id3v1;
mod items;
mod kept;
mod keys;
mod lyrics3;
mod native;
mod plan;
mod preview;
pub mod release;
pub mod save;
mod split;
mod text;
mod values;
pub use custom::{Custom, CustomId, CustomTag, Invalid, NativeKey, Part, Rules};
pub use date::DatePart;
pub(crate) use date::{replace as replace_date, shown as shown_date};
pub use error::Error;
pub use format::{Format, Id3Version, Location, TagKind, Use};
pub(crate) use items::{Content as ItemContent, Packer};
pub use items::{Items, Tags};
pub(crate) use kept::remark_on_edit;
pub use kept::{Kept, KeptChanges, KeptValue};
pub(crate) use keys::{barred, release_key};
use native::Native;
use plan::Step;
pub use plan::{Found, Plan, plan, refusal, replaces};
pub use preview::{LibraryValue, Preview, SaveChange};
pub use split::{Split, locate, names, split_of};
pub(crate) use text::r128_gain;
pub use values::{InFile, Stored};

use lofty::{
    ape::ApeFile,
    config::{ParseOptions, ParsingMode},
    file::{AudioFile, FileType},
    flac::FlacFile,
    iff::{aiff::AiffFile, wav::WavFile},
    mp4::Mp4File,
    mpeg::MpegFile,
    ogg::{OggPictureStorage, OpusFile, VorbisFile},
    probe::Probe,
    properties::FileProperties,
    wavpack::WavPackFile,
};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs::File,
    io::{BufRead, BufReader, Seek},
    os::unix::fs::MetadataExt,
    path::Path,
};

/// A tag in the library or in Tag Mapping.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Field {
    /// Track title.
    Title,
    /// Track performers.
    Artist,
    /// Release title.
    Album,
    /// Release performers.
    AlbumArtist,
    /// Position on the disc.
    TrackNumber,
    /// Tracks on the disc.
    TrackTotal,
    /// Disc position in the release.
    DiscNumber,
    /// Discs in the release.
    DiscTotal,
    /// Date of the recording or the release, whichever the tagger meant, retaining the supplied
    /// precision.
    Date,
    /// Musical genre.
    Genre,
    /// Composers.
    Composer,
    /// General comment.
    Comment,
    /// Sort key for the title.
    TitleSort,
    /// Sort key for the track artist.
    ArtistSort,
    /// Sort key for the album.
    AlbumSort,
    /// Sort key for the album artist.
    AlbumArtistSort,
    /// Sort key for the composer.
    ComposerSort,
    /// Performers of the original recording.
    OriginalArtist,
    /// Writers of the original lyrics.
    OriginalLyricist,
    /// Title of the original release.
    OriginalAlbum,
    /// Date of the original release.
    OriginalDate,
    /// Date of this release, where it is kept apart from the date.
    ReleaseDate,
    /// Date of the recording, where it is kept apart from the date.
    RecordingDate,
    /// Conductor.
    Conductor,
    /// Performers, each as the tagger wrote them, such as with an instrument.
    Performer,
    /// Orchestra, choir or other ensemble.
    Ensemble,
    /// Writers of the lyrics.
    Lyricist,
    /// Writers of the song, where the tagger does not say of what.
    Writer,
    /// Arrangers.
    Arranger,
    /// Remixers.
    Remixer,
    /// People who mixed the tracks of a release into each other.
    DjMixer,
    /// Mixing engineers.
    Mixer,
    /// Recording and other engineers.
    Engineer,
    /// Producers.
    Producer,
    /// Record label.
    Label,
    /// The label's number at a collecting society, such as LC 0193.
    LabelCode,
    /// The label's catalog number of the release.
    CatalogNumber,
    /// Barcode of the release.
    Barcode,
    /// What the music was released on, such as a CD.
    Medium,
    /// Kind of release, such as an album or a single.
    ReleaseType,
    /// Whether the release is official, a promotion or a bootleg.
    ReleaseStatus,
    /// Country of the release.
    ReleaseCountry,
    /// Whether the release has tracks of various artists, as 1 or 0.
    Compilation,
    /// International Standard Recording Code.
    Isrc,
    /// Beats per minute.
    Bpm,
    /// Musical key.
    Key,
    /// Mood.
    Mood,
    /// Language of the lyrics.
    Language,
    /// Content group.
    Grouping,
    /// The work that a movement is part of.
    Work,
    /// Title of the movement.
    MovementName,
    /// Position of the movement in the work.
    MovementNumber,
    /// Movements of the work.
    MovementTotal,
    /// Subtitle of the track.
    Subtitle,
    /// Which version of the track it is, such as a remix.
    Version,
    /// Title of the disc within the release.
    DiscSubtitle,
    /// Description of the track.
    Description,
    /// Keywords.
    Keywords,
    /// Where the track was recorded.
    RecordingLocation,
    /// Copyright notice.
    Copyright,
    /// Copyright notice of the recording, as after a ℗.
    RecordingCopyright,
    /// License, or its address on the web.
    License,
    /// Website of the artist.
    Website,
    /// How to reach the people behind the track.
    Contact,
    /// Person or organization that encoded the file.
    EncodedBy,
    /// Software that encoded the file, with its settings.
    Encoder,
    /// Name that the file had at first.
    OriginalFileName,
    /// Owner or licensee of the file.
    FileOwner,
    /// Radio station that the track was recorded from.
    RadioStation,
    /// The [`Split`] of the artist.
    ArtistSplit,
    /// The [`Split`] of the album artist.
    AlbumArtistSplit,
    /// The [`Split`] of the sort key for the track artist.
    ArtistSortSplit,
    /// The [`Split`] of the sort key for the album artist.
    AlbumArtistSortSplit,
    /// The names in the split of the artist, for other programs.
    ArtistNames,
    /// The names in the split of the album artist, for other programs.
    AlbumArtistNames,
    /// `ReplayGain` track gain.
    ReplayGainTrackGain,
    /// `ReplayGain` track peak.
    ReplayGainTrackPeak,
    /// `ReplayGain` track loudness range.
    ReplayGainTrackRange,
    /// `ReplayGain` album gain.
    ReplayGainAlbumGain,
    /// `ReplayGain` album peak.
    ReplayGainAlbumPeak,
    /// `ReplayGain` album loudness range.
    ReplayGainAlbumRange,
    /// `ReplayGain` reference loudness.
    ReplayGainReferenceLoudness,
    /// `MP3Gain` undo.
    Mp3GainUndo,
    /// `MP3Gain` track range.
    Mp3GainMinMax,
    /// `MP3Gain` album range.
    Mp3GainAlbumMinMax,
    /// iTunes Sound Check.
    SoundCheck,
    /// iTunes gapless data.
    Gapless,
    /// iTunes gapless album.
    GaplessAlbum,
    /// Relative volume.
    RelativeVolume,
    /// Pictures.
    Pictures,
    /// Private frames.
    PrivateFrames,
    /// Play count.
    PlayCount,
    /// Rating.
    Rating,
    /// Lyrics.
    Lyrics,
    /// Unique file identifiers.
    UniqueFileIds,
    /// CD identifier.
    CdIdentifier,
    /// CD table of contents.
    CdToc,
    /// Disc ID.
    DiscId,
    /// `AccurateRip` disc ID.
    AccurateRipDiscId,
    /// iTunes CDDB IDs.
    ItunesCddb,
    /// iTunes CDDB data.
    ItunesCddbData,
    /// iTunes content ID.
    ItunesContentId,
    /// iTunes artist ID.
    ItunesArtistId,
    /// iTunes album ID.
    ItunesAlbumId,
    /// iTunes composer ID.
    ItunesComposerId,
    /// iTunes genre ID.
    ItunesGenreId,
    /// iTunes storefront ID.
    ItunesStorefrontId,
    /// iTunes account ID.
    ItunesAccountId,
    /// `MusicBrainz` recording ID.
    MbRecordingId,
    /// `MusicBrainz` release track ID.
    MbReleaseTrackId,
    /// `MusicBrainz` release ID.
    MbReleaseId,
    /// `MusicBrainz` release group ID.
    MbReleaseGroupId,
    /// `MusicBrainz` artist ID.
    MbArtistId,
    /// `MusicBrainz` release artist ID.
    MbReleaseArtistId,
    /// `MusicBrainz` work ID.
    MbWorkId,
    /// `MusicBrainz` disc ID.
    MbDiscId,
    /// `MusicBrainz` composer ID.
    MbComposerId,
    /// `MusicBrainz` original artist ID.
    MbOriginalArtistId,
    /// `MusicBrainz` original release ID.
    MbOriginalReleaseId,
    /// An `AcoustID` identifier.
    AcoustId,
    /// An audio fingerprint for `AcoustID`.
    AcoustFingerprint,
    /// A tag the user defined.
    Custom(CustomId),
}

/// Independent tags that move together in settings.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TagGroup {
    /// Gain, peak, range and loudness.
    ReplayGain,
    /// Volume changes and undo data.
    Mp3Gain,
    /// Sound check and gapless playback.
    Playback,
    /// Disc identifiers and tables of contents.
    Cd,
    /// Store identifiers and accounts.
    Store,
    /// Identifiers from the music database.
    MusicBrainz,
    /// Audio fingerprints and identifiers.
    AcoustId,
}

impl TagGroup {
    /// The name on the row above the grouped tags.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::ReplayGain => "ReplayGain",
            Self::Mp3Gain => "MP3Gain",
            Self::Playback => "iTunes playback",
            Self::Cd => "CD identifiers",
            Self::Store => "iTunes Store IDs",
            Self::MusicBrainz => "MusicBrainz",
            Self::AcoustId => "AcoustID",
        }
    }
}

// Keep the order, stable settings keys and display names together. A missing entry is a
// non-exhaustive match, and custom tags keep their own identities across renames.
macro_rules! standard_fields {
    ($($field:ident, $key:literal, $title:literal $(, $group:ident, $short:literal)?;)+) => {
        impl Field {
            /// Every standard field. Custom tags come from their definitions.
            pub const ALL: [Self; [$(Self::$field),+].len()] = [$(Self::$field),+];

            /// The stable key used in column settings.
            #[must_use]
            pub fn key(self) -> Cow<'static, str> {
                match self {
                    $(Self::$field => Cow::Borrowed($key),)+
                    Self::Custom(CustomId(id)) => format!("custom-{id}").into(),
                }
            }

            /// Group and short name to show within it.
            #[must_use]
            pub const fn grouped(self) -> Option<(TagGroup, &'static str)> {
                match self {
                    $($(Self::$field => Some((TagGroup::$group, $short)),)?)+
                    _ => None,
                }
            }

            /// A standard tag's title, or a placeholder for a custom tag.
            #[must_use]
            pub const fn title(self) -> &'static str {
                match self {
                    $(Self::$field => $title,)+
                    Self::Custom(_) => "Custom tag",
                }
            }
        }
    };
}

standard_fields! {
    Title, "title", "Title";
    Artist, "artist", "Artist";
    Album, "album", "Album";
    AlbumArtist, "album-artist", "Album artist";
    TrackNumber, "track-number", "Track";
    TrackTotal, "track-total", "Total tracks";
    DiscNumber, "disc-number", "Disc";
    DiscTotal, "disc-total", "Total discs";
    Date, "date", "Date";
    Genre, "genre", "Genre";
    Composer, "composer", "Composer";
    Comment, "comment", "Comment";
    TitleSort, "title-sort", "Title sort";
    ArtistSort, "artist-sort", "Artist sort";
    AlbumSort, "album-sort", "Album sort";
    AlbumArtistSort, "album-artist-sort", "Album artist sort";
    ComposerSort, "composer-sort", "Composer sort";
    OriginalArtist, "original-artist", "Original artist";
    OriginalLyricist, "original-lyricist", "Original lyricist";
    OriginalAlbum, "original-album", "Original album";
    OriginalDate, "original-date", "Original date";
    ReleaseDate, "release-date", "Release date";
    RecordingDate, "recording-date", "Recording date";
    Conductor, "conductor", "Conductor";
    Performer, "performer", "Performer";
    Ensemble, "ensemble", "Ensemble";
    Lyricist, "lyricist", "Lyricist";
    Writer, "writer", "Writer";
    Arranger, "arranger", "Arranger";
    Remixer, "remixer", "Remixer";
    DjMixer, "dj-mixer", "DJ mixer";
    Mixer, "mixer", "Mixer";
    Engineer, "engineer", "Engineer";
    Producer, "producer", "Producer";
    Label, "label", "Label";
    LabelCode, "label-code", "Label code";
    CatalogNumber, "catalog-number", "Catalog number";
    Barcode, "barcode", "Barcode";
    Medium, "medium", "Medium";
    ReleaseType, "release-type", "Release type";
    ReleaseStatus, "release-status", "Release status";
    ReleaseCountry, "release-country", "Release country";
    Compilation, "compilation", "Compilation";
    Isrc, "isrc", "ISRC";
    Bpm, "bpm", "BPM";
    Key, "key", "Key";
    Mood, "mood", "Mood";
    Language, "language", "Language";
    Grouping, "grouping", "Grouping";
    Work, "work", "Work";
    MovementName, "movement-name", "Movement";
    MovementNumber, "movement-number", "Movement number";
    MovementTotal, "movement-total", "Total movements";
    Subtitle, "subtitle", "Subtitle";
    Version, "version", "Version";
    DiscSubtitle, "disc-subtitle", "Disc subtitle";
    Description, "description", "Description";
    Keywords, "keywords", "Keywords";
    RecordingLocation, "recording-location", "Recording location";
    Copyright, "copyright", "Copyright";
    RecordingCopyright, "recording-copyright", "Recording copyright";
    License, "license", "License";
    Website, "website", "Artist website";
    Contact, "contact", "Contact";
    EncodedBy, "encoded-by", "Encoded by";
    Encoder, "encoder", "Encoder";
    OriginalFileName, "original-file-name", "Original file name";
    FileOwner, "file-owner", "File owner";
    RadioStation, "radio-station", "Radio station";
    ArtistSplit, "artist-split", "Artist split";
    AlbumArtistSplit, "album-artist-split", "Album artist split";
    ArtistSortSplit, "artist-sort-split", "Artist sort split";
    AlbumArtistSortSplit, "album-artist-sort-split", "Album artist sort split";
    ArtistNames, "artist-names", "Artist names";
    AlbumArtistNames, "album-artist-names", "Album artist names";
    ReplayGainTrackGain, "replay-gain-track-gain", "ReplayGain track gain", ReplayGain, "Track gain";
    ReplayGainTrackPeak, "replay-gain-track-peak", "ReplayGain track peak", ReplayGain, "Track peak";
    ReplayGainTrackRange, "replay-gain-track-range", "ReplayGain track range", ReplayGain, "Track range";
    ReplayGainAlbumGain, "replay-gain-album-gain", "ReplayGain album gain", ReplayGain, "Album gain";
    ReplayGainAlbumPeak, "replay-gain-album-peak", "ReplayGain album peak", ReplayGain, "Album peak";
    ReplayGainAlbumRange, "replay-gain-album-range", "ReplayGain album range", ReplayGain, "Album range";
    ReplayGainReferenceLoudness, "replay-gain-reference-loudness", "ReplayGain reference loudness", ReplayGain, "Reference loudness";
    Mp3GainUndo, "mp3-gain-undo", "MP3Gain undo", Mp3Gain, "Undo";
    Mp3GainMinMax, "mp3-gain-min-max", "MP3Gain track range", Mp3Gain, "Track range";
    Mp3GainAlbumMinMax, "mp3-gain-album-min-max", "MP3Gain album range", Mp3Gain, "Album range";
    SoundCheck, "sound-check", "iTunes Sound Check", Playback, "Sound Check";
    Gapless, "gapless", "iTunes gapless data", Playback, "Gapless data";
    GaplessAlbum, "gapless-album", "iTunes gapless album", Playback, "Gapless album";
    RelativeVolume, "relative-volume", "Relative volume";
    Pictures, "pictures", "Pictures";
    PrivateFrames, "private-frames", "Private frames";
    PlayCount, "play-count", "Play count";
    Rating, "rating", "Rating";
    Lyrics, "lyrics", "Lyrics";
    UniqueFileIds, "unique-file-ids", "Unique file identifiers";
    CdIdentifier, "cd-identifier", "CD identifier", Cd, "Identifier";
    CdToc, "cd-toc", "CD table of contents", Cd, "Table of contents";
    DiscId, "disc-id", "Disc ID", Cd, "Disc ID";
    AccurateRipDiscId, "accurate-rip-disc-id", "AccurateRip disc ID", Cd, "AccurateRip disc ID";
    ItunesCddb, "itunes-cddb", "iTunes CDDB IDs", Cd, "iTunes CDDB IDs";
    ItunesCddbData, "itunes-cddb-data", "iTunes CDDB data", Cd, "iTunes CDDB data";
    ItunesContentId, "itunes-content-id", "iTunes content ID", Store, "Content ID";
    ItunesArtistId, "itunes-artist-id", "iTunes artist ID", Store, "Artist ID";
    ItunesAlbumId, "itunes-album-id", "iTunes album ID", Store, "Album ID";
    ItunesComposerId, "itunes-composer-id", "iTunes composer ID", Store, "Composer ID";
    ItunesGenreId, "itunes-genre-id", "iTunes genre ID", Store, "Genre ID";
    ItunesStorefrontId, "itunes-storefront-id", "iTunes storefront ID", Store, "Storefront ID";
    ItunesAccountId, "itunes-account-id", "iTunes account ID", Store, "Account ID";
    MbRecordingId, "mb-recording-id", "MusicBrainz recording ID", MusicBrainz, "Recording ID";
    MbReleaseTrackId, "mb-release-track-id", "MusicBrainz release track ID", MusicBrainz, "Release track ID";
    MbReleaseId, "mb-release-id", "MusicBrainz release ID", MusicBrainz, "Release ID";
    MbReleaseGroupId, "mb-release-group-id", "MusicBrainz release group ID", MusicBrainz, "Release group ID";
    MbArtistId, "mb-artist-id", "MusicBrainz artist ID", MusicBrainz, "Artist ID";
    MbReleaseArtistId, "mb-release-artist-id", "MusicBrainz release artist ID", MusicBrainz, "Release artist ID";
    MbWorkId, "mb-work-id", "MusicBrainz work ID", MusicBrainz, "Work ID";
    MbDiscId, "mb-disc-id", "MusicBrainz disc ID", MusicBrainz, "Disc ID";
    MbComposerId, "mb-composer-id", "MusicBrainz composer ID", MusicBrainz, "Composer ID";
    MbOriginalArtistId, "mb-original-artist-id", "MusicBrainz original artist ID", MusicBrainz, "Original artist ID";
    MbOriginalReleaseId, "mb-original-release-id", "MusicBrainz original release ID", MusicBrainz, "Original release ID";
    AcoustId, "acoust-id", "AcoustID", AcoustId, "ID";
    AcoustFingerprint, "acoust-fingerprint", "AcoustID fingerprint", AcoustId, "Fingerprint";
}

impl Field {
    /// The field with this stable key. A custom key is recognized whether or not its tag
    /// still exists.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        if let Some(id) = key.strip_prefix("custom-") {
            // Only the form `key` writes, so that each tag has one key.
            let parsed = id
                .parse()
                .ok()
                .filter(|parsed: &u32| parsed.to_string() == id);
            return parsed.map(|id| Self::Custom(CustomId(id)));
        }
        Self::ALL.into_iter().find(|field| field.key() == key)
    }

    /// The field with the [`Split`] of this one, if its text can be split.
    #[must_use]
    pub const fn split(self) -> Option<Self> {
        match self {
            Self::Artist => Some(Self::ArtistSplit),
            Self::AlbumArtist => Some(Self::AlbumArtistSplit),
            Self::ArtistSort => Some(Self::ArtistSortSplit),
            Self::AlbumArtistSort => Some(Self::AlbumArtistSortSplit),
            _ => None,
        }
    }

    /// The field that this one has the sort order of, if its texts can be split.
    #[must_use]
    pub const fn sort_order_of(self) -> Option<Self> {
        match self {
            Self::ArtistSort => Some(Self::Artist),
            Self::AlbumArtistSort => Some(Self::AlbumArtist),
            _ => None,
        }
    }

    /// The field that tells other programs the names in the [`Split`] of this one, if there is one.
    #[must_use]
    pub const fn names(self) -> Option<Self> {
        match self {
            Self::Artist => Some(Self::ArtistNames),
            Self::AlbumArtist => Some(Self::AlbumArtistNames),
            _ => None,
        }
    }

    /// The field with the number that this one has the total of, if it is one.
    #[must_use]
    pub fn number(self) -> Option<Self> {
        let pair = keys::pair(self).filter(|(_, total)| *total == self);
        pair.map(|(number, _)| number)
    }

    /// The field that this one goes along with, as its [split](Self::split) or the
    /// [names](Self::names) in that. Such a field has no column.
    #[must_use]
    pub const fn companion_of(self) -> Option<Self> {
        match self {
            Self::ArtistSplit | Self::ArtistNames => Some(Self::Artist),
            Self::AlbumArtistSplit | Self::AlbumArtistNames => Some(Self::AlbumArtist),
            Self::ArtistSortSplit => Some(Self::ArtistSort),
            Self::AlbumArtistSortSplit => Some(Self::AlbumArtistSort),
            _ => None,
        }
    }

    /// The parts of one tag, in the order of the panels in Edit Tag.
    pub fn panels(self) -> impl Iterator<Item = Self> {
        std::iter::once(self)
            .chain(self.names())
            .chain(self.split())
    }

    /// The group this tag moves with in settings.
    #[must_use]
    pub fn group(self) -> Option<TagGroup> {
        self.grouped().map(|(group, _)| group)
    }

    /// Whether the tag has a column. Splits and names accompany another tag, and binary data
    /// has no text to show or edit.
    #[must_use]
    pub fn has_column(self) -> bool {
        matches!(self, Self::Custom(_))
            || self.companion_of().is_none()
                && keys::built_in(self).iter().any(|key| !key.is_binary())
    }

    /// Whether the field has the [names](Self::names) in another one.
    #[must_use]
    pub const fn is_names(self) -> bool {
        matches!(self, Self::ArtistNames | Self::AlbumArtistNames)
    }

    /// Whether the field has a [`Split`].
    #[must_use]
    pub const fn is_split(self) -> bool {
        matches!(
            self,
            Self::ArtistSplit
                | Self::AlbumArtistSplit
                | Self::ArtistSortSplit
                | Self::AlbumArtistSortSplit
        )
    }

    /// Whether the field holds a date.
    #[must_use]
    pub const fn is_date(self) -> bool {
        matches!(
            self,
            Self::Date | Self::OriginalDate | Self::ReleaseDate | Self::RecordingDate
        )
    }

    /// The title of a part of the field's date.
    #[must_use]
    pub const fn part_title(self, part: DatePart) -> &'static str {
        use DatePart::{Day, Month, Year};
        match (self, part) {
            (Self::OriginalDate, Year) => "Original year",
            (Self::OriginalDate, Month) => "Original month",
            (Self::OriginalDate, Day) => "Original day",
            (Self::ReleaseDate, Year) => "Release year",
            (Self::ReleaseDate, Month) => "Release month",
            (Self::ReleaseDate, Day) => "Release day",
            (Self::RecordingDate, Year) => "Recording year",
            (Self::RecordingDate, Month) => "Recording month",
            (Self::RecordingDate, Day) => "Recording day",
            (_, Year) => "Year",
            (_, Month) => "Month",
            (_, Day) => "Day",
        }
    }

    /// Whether the field's column is shown until the user chooses otherwise. The fields added
    /// after the first releases start hidden, so that existing layouts keep their look.
    #[must_use]
    pub const fn shown_by_default(self) -> bool {
        matches!(
            self,
            Self::Title
                | Self::Artist
                | Self::Album
                | Self::AlbumArtist
                | Self::TrackNumber
                | Self::TrackTotal
                | Self::DiscNumber
                | Self::DiscTotal
                | Self::Date
                | Self::Genre
                | Self::Composer
                | Self::Comment
                | Self::TitleSort
                | Self::ArtistSort
                | Self::AlbumSort
                | Self::AlbumArtistSort
                | Self::ComposerSort
                | Self::Custom(_)
        )
    }
}

/// Separates several values where they are shown as one text.
pub const SEPARATOR: &str = "; ";

/// Ordered values per field. Missing keys mean absent on read and unchanged on write.
pub type Fields = BTreeMap<Field, Vec<String>>;

/// Metadata and properties from the same open file.
#[derive(Clone, Debug)]
pub struct Metadata {
    /// The format, as the content of the file shows it.
    pub format: Format,
    /// Duration, bitrate, sample rate and channel count where available.
    pub properties: FileProperties,
    /// Device and inode of the file.
    pub file_id: (u64, u64),
    /// File length in bytes, including metadata.
    pub size: u64,
    /// The values of the standard fields and of the custom tags in `custom`.
    pub fields: Fields,
    /// Every text item of the metadata, from which `fields` derive.
    pub tags: Tags,
    /// The definitions that `fields` derive with.
    pub custom: Custom,
}

impl Metadata {
    /// The metadata with the definitions that say what it means.
    #[must_use]
    pub fn in_file(&self) -> InFile<'_> {
        InFile {
            format: self.format,
            tags: &self.tags,
            custom: &self.custom,
        }
    }

    /// Find the values again with other definitions, without reading the file.
    pub fn set_custom(&mut self, custom: &Custom) {
        if self.custom != *custom {
            self.custom = custom.clone();
            self.fields = self.in_file().fields();
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

/// Inspect the file without writing it. `custom` has the tags to show values of.
///
/// # Errors
/// Returns an error for I/O failures, unsupported containers or invalid files.
pub fn read(path: &Path, custom: &Custom) -> Result<Metadata> {
    Ok(open(path, false)?.metadata(custom))
}

/// Inspect a sample for Edit Tag, including picture details when readable.
///
/// # Errors
/// Returns an error if the metadata cannot be read even with artwork skipped.
pub fn sample(path: &Path) -> Result<(Format, Tags)> {
    let opened = open(path, true).or_else(|_| open(path, false))?;
    Ok((opened.format, opened.tags()))
}

/// What a library keeps of a file.
pub(crate) struct Summary {
    pub(crate) format: Format,
    pub(crate) properties: FileProperties,
    pub(crate) size: u64,
    pub(crate) tags: Tags,
}

/// Read only what a library keeps of a file.
pub(crate) fn summary(path: &Path) -> Result<Summary> {
    let opened = open(path, false)?;
    Ok(Summary {
        format: opened.format,
        size: opened.stat.len(),
        tags: opened.tags(),
        properties: opened.properties,
    })
}

struct Opened {
    format: Format,
    properties: FileProperties,
    stat: std::fs::Metadata,
    natives: Vec<Native>,
}

impl Opened {
    fn tags(&self) -> Tags {
        let natives = self.natives.iter();
        natives.map(|tag| (tag.kind(), tag.items())).collect()
    }

    fn metadata(&self, custom: &Custom) -> Metadata {
        let mut metadata = Metadata {
            format: self.format,
            properties: self.properties.clone(),
            size: self.stat.len(),
            file_id: (self.stat.dev(), self.stat.ino()),
            fields: Fields::new(),
            tags: self.tags(),
            custom: custom.clone(),
        };
        metadata.fields = metadata.in_file().fields();
        metadata
    }

    /// Do what a plan says in the file that this was read from or in a copy of it.
    fn save(self, path: &Path, steps: &[Step]) -> Result<()> {
        let format = self.format.file_type();
        let mut natives = self.natives;
        for step in steps {
            let location = step.kind.location();
            let mut found = natives.iter();
            let found = found.position(|tag| tag.kind().location() == location);
            let native = found.map(|found| natives.swap_remove(found));
            let native = native.unwrap_or_else(|| Native::empty(step.kind));
            match &step.edits {
                Some(edits) => native.save(path, format, step.kind, edits)?,
                None => native.remove(path, format)?,
            }
        }
        Ok(())
    }
}

/// Save edits directly in the file, as if no library had it. The app saves through [`save::Change`]
/// instead, which changes a copy and checks it first. An empty list clears a field.
///
/// # Errors
/// Fails for values that the file cannot hold, parsing errors and write failures. An I/O failure
/// can leave a partial write.
pub fn write(path: &Path, edits: &Fields, custom: &Custom) -> Result<()> {
    let opened = open(path, true)?;
    let plan = plan(&opened.metadata(custom), edits, None)?;
    opened.save(path, &plan.steps)
}

/// How to read a file of this format.
fn options(format: FileType, read_art: bool) -> ParseOptions {
    // Show what is readable in an imperfect MPEG tag. Saving keeps the other frames, and
    // Strict would also reject a blank year in a secondary ID3v1 tag.
    let mode = if format == FileType::Mpeg {
        ParsingMode::Relaxed
    } else {
        ParsingMode::Strict
    };
    // Keep TYER and gnre upgrades, but never normalize Vorbis number strings.
    ParseOptions::new()
        .read_cover_art(read_art)
        .parsing_mode(mode)
        .implicit_conversions(!matches!(
            format,
            FileType::Flac | FileType::Vorbis | FileType::Opus
        ))
}

/// Name the content of an Ogg file that is neither Vorbis nor Opus by its first bytes. The probe
/// does not know it and takes it for MPEG audio when some later bytes look like a frame.
fn unsupported_ogg(start: &[u8]) -> Option<&'static str> {
    // The first packet follows the page header and its one segment size.
    let codec = start.starts_with(b"OggS").then_some(start)?.get(28..36)?;
    Some(if codec.starts_with(b"\x7fFLAC") {
        "FLAC in an Ogg file"
    } else {
        "This kind of Ogg file"
    })
}

/// Find the format of a file by its content and go back to its start.
fn probe(reader: &mut BufReader<File>) -> Result<FileType> {
    let format = Probe::new(&mut *reader).guess_file_type()?.file_type();
    reader.rewind()?;
    if !matches!(format, Some(FileType::Vorbis | FileType::Opus))
        && let Some(name) = unsupported_ogg(reader.fill_buf()?)
    {
        return Err(Error::UnsupportedFormat(name));
    }
    let format = match format {
        Some(format) => format,
        None if id3::precedes_audio(reader)? => FileType::Mpeg,
        None => return Err(Error::Unreadable(lofty::error::UnknownFormatError.into())),
    };
    reader.rewind()?;
    Ok(format)
}

fn open(path: &Path, read_art: bool) -> Result<Opened> {
    let file = File::open(path)?;
    let stat = file.metadata()?;
    let mut reader = BufReader::new(file);
    let file_type = probe(&mut reader)?;
    let unsupported = Error::UnsupportedFormat("This audio format");
    let format = Format::of(file_type).ok_or(unsupported)?;
    let options = options(file_type, read_art);
    let (properties, mut natives) = natives(&mut reader, format, options)?;
    // Programs add the older tags at the end of most files. WAV, AIFF and MP4 files have a size that
    // leaves no place for them.
    if !matches!(format, Format::Wav | Format::Aiff | Format::M4a)
        && let Some(legacy) = id3v1::Tag::read(&mut reader)?
    {
        natives.extend(lyrics3::read(&mut reader)?.map(Native::Lyrics3));
        natives.push(Native::Id3v1(legacy));
    }
    Ok(Opened {
        format,
        properties,
        stat,
        natives,
    })
}

/// Read the metadata that Lofty knows in files of this format.
fn natives(
    reader: &mut BufReader<File>,
    format: Format,
    options: ParseOptions,
) -> Result<(FileProperties, Vec<Native>)> {
    Ok(match format {
        Format::Mp3 => {
            let mut file = MpegFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let ape = file.remove_ape().map(Native::Ape);
            let natives = id3.into_iter().chain(ape).collect();
            ((*file.properties()).into(), natives)
        }
        Format::Flac => {
            let mut file = FlacFile::read_from(reader, options)?;
            let mut comments = file.remove_vorbis_comments();
            if file.skipped_pictures() > 0 {
                comments.get_or_insert_default().skipped_pictures += file.skipped_pictures();
            }
            // The comments writer replaces FLAC picture blocks too.
            for (picture, info) in file.pictures() {
                let comments = comments.get_or_insert_default();
                comments
                    .insert_picture(picture.clone(), Some(*info))
                    .map_err(|e| Error::Unreadable(e.into()))?;
            }
            let id3 = file.remove_id3v2().map(Native::Id3);
            let comments = comments.map(Native::Vorbis);
            let natives = id3.into_iter().chain(comments).collect();
            ((*file.properties()).into(), natives)
        }
        Format::OggVorbis => {
            let file = VorbisFile::read_from(reader, options)?;
            let comments = Native::Vorbis(file.vorbis_comments().clone());
            ((*file.properties()).into(), vec![comments])
        }
        Format::Opus => {
            let file = OpusFile::read_from(reader, options)?;
            let comments = Native::Vorbis(file.vorbis_comments().clone());
            ((*file.properties()).into(), vec![comments])
        }
        Format::M4a => {
            let mut file = Mp4File::read_from(reader, options)?;
            let items = file.remove_ilst().map(Native::Mp4);
            let natives = items.into_iter().collect();
            (file.properties().clone().into(), natives)
        }
        Format::WavPack => {
            let mut file = WavPackFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let ape = file.remove_ape().map(Native::Ape);
            let natives = id3.into_iter().chain(ape).collect();
            ((*file.properties()).into(), natives)
        }
        Format::MonkeysAudio => {
            let mut file = ApeFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let ape = file.remove_ape().map(Native::Ape);
            let natives = id3.into_iter().chain(ape).collect();
            (file.properties().clone().into(), natives)
        }
        Format::Wav => {
            let mut file = WavFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let riff = file.remove_riff_info().map(Native::Riff);
            let natives = id3.into_iter().chain(riff).collect();
            ((*file.properties()).into(), natives)
        }
        Format::Aiff => {
            let mut file = AiffFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let text = file.remove_text_chunks().map(Native::Aiff);
            let natives = id3.into_iter().chain(text).collect();
            (file.properties().clone().into(), natives)
        }
    })
}

#[cfg(test)]
mod tests;
