//! Standard tags, their stable keys and column properties.

use std::borrow::Cow;

use super::{CustomId, DatePart, keys};
use crate::{tr_in, tr_mark_in, translation};

/// Independent tags that move together in settings.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TagGroup {
    /// Web pages and the series of a release.
    LinksAndSeries,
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
    pub fn display_name(self) -> &'static str {
        match self {
            Self::LinksAndSeries => tr_in!("tag group", "Links & series"),
            Self::ReplayGain => tr_in!("tag group", "ReplayGain"),
            Self::Mp3Gain => tr_in!("tag group", "MP3Gain"),
            Self::Playback => tr_in!("tag group", "iTunes playback"),
            Self::Cd => tr_in!("tag group", "CD identifiers"),
            Self::Store => tr_in!("tag group", "iTunes Store IDs"),
            Self::MusicBrainz => tr_in!("tag group", "MusicBrainz"),
            Self::AcoustId => tr_in!("tag group", "AcoustID"),
        }
    }
}

const CUSTOM: &str = tr_mark_in!("tag", "Custom tag");

// Declaration order is also the order of Field::ALL and the derived Ord implementation.
macro_rules! standard_fields {
    ($($(#[$doc:meta])+ $field:ident, $key:literal, $title:expr $(, $group:ident $(, $short:expr)?)?;)+) => {
        /// A tag in the library or in Tag Mapping.
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum Field {
            $($(#[$doc])+ $field,)+
            /// A tag the user defined.
            Custom(CustomId),
        }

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

            /// The group this tag moves with in settings.
            #[must_use]
            pub const fn group(self) -> Option<TagGroup> {
                match self {
                    $($(Self::$field => Some(TagGroup::$group),)?)+
                    _ => None,
                }
            }

            /// A shorter label when the group heading already names the system.
            #[must_use]
            pub fn display_short_name(self) -> Option<&'static str> {
                match self {
                    $($($(Self::$field => Some($short),)?)?)+
                    _ => None,
                }
            }

            /// The English name for placeholders and comparisons. Use [`Self::display_name`]
            /// for labels and [`super::Custom::english_name`] for a user's own tag.
            #[must_use]
            pub const fn english_name(self) -> &'static str {
                match self {
                    $(Self::$field => $title,)+
                    Self::Custom(_) => CUSTOM,
                }
            }

            /// The label to show. Use [`Self::english_name`] for placeholders and comparisons
            /// and [`super::Custom::display_name`] to include the user's own tags.
            #[must_use]
            pub fn display_name(self) -> &'static str {
                translation::find_in("tag", self.english_name())
            }
        }
    };
}

standard_fields! {
    /// Track title.
    Title, "title", tr_mark_in!("tag", "Title");
    /// Track performers.
    Artist, "artist", tr_mark_in!("tag", "Artist");
    /// Release title.
    Album, "album", tr_mark_in!("tag", "Album");
    /// Release performers.
    AlbumArtist, "album-artist", tr_mark_in!("tag", "Album artist");
    /// Position on the disc.
    TrackNumber, "track-number", tr_mark_in!("tag", "Track");
    /// Tracks on the disc.
    TrackTotal, "track-total", tr_mark_in!("tag", "Total tracks");
    /// Disc position in the release.
    DiscNumber, "disc-number", tr_mark_in!("tag", "Disc");
    /// Discs in the release.
    DiscTotal, "disc-total", tr_mark_in!("tag", "Total discs");
    /// Date of this release, retaining the supplied precision.
    ReleaseDate, "release-date", tr_mark_in!("tag", "Release date");
    /// Musical genre.
    Genre, "genre", tr_mark_in!("tag", "Genre");
    /// Composers.
    Composer, "composer", tr_mark_in!("tag", "Composer");
    /// General comment.
    Comment, "comment", tr_mark_in!("tag", "Comment");
    /// Sort key for the title.
    TitleSort, "title-sort", tr_mark_in!("tag", "Title sort");
    /// Sort key for the track artist.
    ArtistSort, "artist-sort", tr_mark_in!("tag", "Artist sort");
    /// Sort key for the album.
    AlbumSort, "album-sort", tr_mark_in!("tag", "Album sort");
    /// Sort key for the album artist.
    AlbumArtistSort, "album-artist-sort", tr_mark_in!("tag", "Album artist sort");
    /// Sort key for the composer.
    ComposerSort, "composer-sort", tr_mark_in!("tag", "Composer sort");
    /// Performers of the original recording.
    OriginalArtist, "original-artist", tr_mark_in!("tag", "Original artist");
    /// Writers of the original lyrics.
    OriginalLyricist, "original-lyricist", tr_mark_in!("tag", "Original lyricist");
    /// Title of the original release.
    OriginalAlbum, "original-album", tr_mark_in!("tag", "Original album");
    /// Date of the original release.
    OriginalDate, "original-date", tr_mark_in!("tag", "Original date");
    /// Date of the recording.
    RecordingDate, "recording-date", tr_mark_in!("tag", "Recording date");
    /// Conductor.
    Conductor, "conductor", tr_mark_in!("tag", "Conductor");
    /// Performers, each as the tagger wrote them, such as with an instrument.
    Performer, "performer", tr_mark_in!("tag", "Performer");
    /// Orchestra, choir or other ensemble.
    Ensemble, "ensemble", tr_mark_in!("tag", "Ensemble");
    /// Writers of the lyrics.
    Lyricist, "lyricist", tr_mark_in!("tag", "Lyricist");
    /// Writers of the song, where the tagger does not say of what.
    Writer, "writer", tr_mark_in!("tag", "Writer");
    /// Arrangers.
    Arranger, "arranger", tr_mark_in!("tag", "Arranger");
    /// Remixers.
    Remixer, "remixer", tr_mark_in!("tag", "Remixer");
    /// People who mixed the tracks of a release into each other.
    DjMixer, "dj-mixer", tr_mark_in!("tag", "DJ mixer");
    /// Mixing engineers.
    Mixer, "mixer", tr_mark_in!("tag", "Mixer");
    /// Recording and other engineers.
    Engineer, "engineer", tr_mark_in!("tag", "Engineer");
    /// Producers.
    Producer, "producer", tr_mark_in!("tag", "Producer");
    /// Record label.
    Label, "label", tr_mark_in!("tag", "Label");
    /// The label's number at a collecting society, such as LC 0193.
    LabelCode, "label-code", tr_mark_in!("tag", "Label code");
    /// The label's catalog number of the release.
    CatalogNumber, "catalog-number", tr_mark_in!("tag", "Catalog number");
    /// Barcode of the release.
    Barcode, "barcode", tr_mark_in!("tag", "Barcode");
    /// What the music was released on, such as a CD.
    Medium, "medium", tr_mark_in!("tag", "Medium");
    /// Kind of release, such as an album or a single.
    ReleaseType, "release-type", tr_mark_in!("tag", "Release type");
    /// Whether the release is official, a promotion or a bootleg.
    ReleaseStatus, "release-status", tr_mark_in!("tag", "Release status");
    /// Country of the release.
    ReleaseCountry, "release-country", tr_mark_in!("tag", "Release country");
    /// Whether the release has tracks of various artists, as 1 or 0.
    Compilation, "compilation", tr_mark_in!("tag", "Compilation");
    /// International Standard Recording Code.
    Isrc, "isrc", tr_mark_in!("tag", "ISRC");
    /// Beats per minute.
    Bpm, "bpm", tr_mark_in!("tag", "BPM");
    /// Musical key.
    Key, "key", tr_mark_in!("tag", "Key");
    /// Mood.
    Mood, "mood", tr_mark_in!("tag", "Mood");
    /// Language of the lyrics.
    Language, "language", tr_mark_in!("tag", "Language");
    /// Content group.
    Grouping, "grouping", tr_mark_in!("tag", "Grouping");
    /// The work that a movement is part of.
    Work, "work", tr_mark_in!("tag", "Work");
    /// Title of the movement.
    MovementName, "movement-name", tr_mark_in!("tag", "Movement");
    /// Position of the movement in the work.
    MovementNumber, "movement-number", tr_mark_in!("tag", "Movement number");
    /// Movements of the work.
    MovementTotal, "movement-total", tr_mark_in!("tag", "Total movements");
    /// Subtitle of the track.
    Subtitle, "subtitle", tr_mark_in!("tag", "Subtitle");
    /// Which version of the track it is, such as a remix.
    Version, "version", tr_mark_in!("tag", "Version");
    /// Subtitle of the release.
    AlbumSubtitle, "album-subtitle", tr_mark_in!("tag", "Album subtitle");
    /// Which version of the release it is, such as an anniversary edition.
    AlbumVersion, "album-version", tr_mark_in!("tag", "Album version");
    /// Title of the disc within the release.
    DiscSubtitle, "disc-subtitle", tr_mark_in!("tag", "Disc subtitle");
    /// Description of the track.
    Description, "description", tr_mark_in!("tag", "Description");
    /// Keywords.
    Keywords, "keywords", tr_mark_in!("tag", "Keywords");
    /// Where the track was recorded.
    RecordingLocation, "recording-location", tr_mark_in!("tag", "Recording location");
    /// Copyright notice.
    Copyright, "copyright", tr_mark_in!("tag", "Copyright");
    /// Copyright notice of the recording, as after a ℗.
    RecordingCopyright, "recording-copyright", tr_mark_in!("tag", "Recording copyright");
    /// License, or its address on the web.
    License, "license", tr_mark_in!("tag", "License");
    /// Website of the artist.
    Website, "website", tr_mark_in!("tag", "Artist website");
    /// How to reach the people behind the track.
    Contact, "contact", tr_mark_in!("tag", "Contact");
    /// Person or organization that encoded the file.
    EncodedBy, "encoded-by", tr_mark_in!("tag", "Encoded by");
    /// Software that encoded the file, with its settings.
    Encoder, "encoder", tr_mark_in!("tag", "Encoder");
    /// Name that the file had at first.
    OriginalFileName, "original-file-name", tr_mark_in!("tag", "Original file name");
    /// Owner or licensee of the file.
    FileOwner, "file-owner", tr_mark_in!("tag", "File owner");
    /// Radio station that the track was recorded from.
    RadioStation, "radio-station", tr_mark_in!("tag", "Radio station");
    /// The [`Split`](super::Split) of the artist.
    ArtistSplit, "artist-split", tr_mark_in!("tag", "Artist split");
    /// The [`Split`](super::Split) of the album artist.
    AlbumArtistSplit, "album-artist-split", tr_mark_in!("tag", "Album artist split");
    /// The [`Split`](super::Split) of the sort key for the track artist.
    ArtistSortSplit, "artist-sort-split", tr_mark_in!("tag", "Artist sort split");
    /// The [`Split`](super::Split) of the sort key for the album artist.
    AlbumArtistSortSplit, "album-artist-sort-split", tr_mark_in!("tag", "Album artist sort split");
    /// The names in the split of the artist, for other programs.
    ArtistNames, "artist-names", tr_mark_in!("tag", "Artist names");
    /// The names in the split of the album artist, for other programs.
    AlbumArtistNames, "album-artist-names", tr_mark_in!("tag", "Album artist names");
    /// Official page of the recording.
    RecordingWebsite, "recording-website", tr_mark_in!("tag", "Recording website"), LinksAndSeries;
    /// Official page of the source of the recording.
    SourceWebsite, "source-website", tr_mark_in!("tag", "Source website"), LinksAndSeries;
    /// Official page of the label or publisher.
    LabelWebsite, "label-website", tr_mark_in!("tag", "Label website"), LinksAndSeries;
    /// Official page of the radio station.
    RadioWebsite, "radio-station-website",
        tr_mark_in!("tag", "Radio station website"), LinksAndSeries;
    /// Where to find offers for the recording.
    PurchaseInfo, "purchase-information",
        tr_mark_in!("tag", "Purchase information"), LinksAndSeries;
    /// Where to pay for the recording.
    PaymentWebsite, "payment-website", tr_mark_in!("tag", "Payment website"), LinksAndSeries;
    /// A named series of releases.
    ReleaseSeries, "release-series", tr_mark_in!("tag", "Release series"), LinksAndSeries;
    /// `ReplayGain` track gain.
    ReplayGainTrackGain, "replay-gain-track-gain", tr_mark_in!("tag", "Track gain"), ReplayGain;
    /// `ReplayGain` track peak.
    ReplayGainTrackPeak, "replay-gain-track-peak", tr_mark_in!("tag", "Track peak"), ReplayGain;
    /// `ReplayGain` track loudness range.
    ReplayGainTrackRange, "replay-gain-track-range", tr_mark_in!("tag", "Track range"), ReplayGain;
    /// `ReplayGain` album gain.
    ReplayGainAlbumGain, "replay-gain-album-gain", tr_mark_in!("tag", "Album gain"), ReplayGain;
    /// `ReplayGain` album peak.
    ReplayGainAlbumPeak, "replay-gain-album-peak", tr_mark_in!("tag", "Album peak"), ReplayGain;
    /// `ReplayGain` album loudness range.
    ReplayGainAlbumRange, "replay-gain-album-range", tr_mark_in!("tag", "Album range"), ReplayGain;
    /// `ReplayGain` reference loudness.
    ReplayGainReferenceLoudness, "replay-gain-reference-loudness",
        tr_mark_in!("tag", "Reference loudness"), ReplayGain;
    /// `MP3Gain` undo.
    Mp3GainUndo, "mp3-gain-undo", tr_mark_in!("tag", "MP3Gain undo"), Mp3Gain,
        tr_in!("short tag name", "Undo");
    /// `MP3Gain` track range.
    Mp3GainMinMax, "mp3-gain-min-max", tr_mark_in!("tag", "MP3Gain track range"), Mp3Gain,
        tr_in!("short tag name", "Track range");
    /// `MP3Gain` album range.
    Mp3GainAlbumMinMax, "mp3-gain-album-min-max",
        tr_mark_in!("tag", "MP3Gain album range"), Mp3Gain,
        tr_in!("short tag name", "Album range");
    /// iTunes Sound Check.
    SoundCheck, "sound-check", tr_mark_in!("tag", "iTunes Sound Check"), Playback,
        tr_in!("short tag name", "Sound Check");
    /// iTunes gapless data.
    Gapless, "gapless", tr_mark_in!("tag", "iTunes gapless data"), Playback,
        tr_in!("short tag name", "Gapless data");
    /// iTunes gapless album.
    GaplessAlbum, "gapless-album", tr_mark_in!("tag", "iTunes gapless album"), Playback,
        tr_in!("short tag name", "Gapless album");
    /// Relative volume.
    RelativeVolume, "relative-volume", tr_mark_in!("tag", "Relative volume");
    /// Pictures.
    Pictures, "pictures", tr_mark_in!("tag", "Pictures");
    /// Private frames.
    PrivateFrames, "private-frames", tr_mark_in!("tag", "Private frames");
    /// Play count.
    PlayCount, "play-count", tr_mark_in!("tag", "Play count");
    /// Whether the user likes the song best, as 1.
    Favorite, "favorite", tr_mark_in!("tag", "Favorite");
    /// Up to 5 stars.
    Rating, "rating", tr_mark_in!("tag", "Rating");
    /// Lyrics.
    Lyrics, "lyrics", tr_mark_in!("tag", "Lyrics");
    /// Lists of the songs within a recording.
    Subtracks, "subtracks", tr_mark_in!("tag", "Subtracks");
    /// Unique file identifiers.
    UniqueFileIds, "unique-file-ids", tr_mark_in!("tag", "Unique file identifiers");
    /// CD identifier.
    CdIdentifier, "cd-identifier", tr_mark_in!("tag", "CD identifier"), Cd,
        tr_in!("short tag name", "Identifier");
    /// CD table of contents.
    CdToc, "cd-toc", tr_mark_in!("tag", "CD table of contents"), Cd,
        tr_in!("short tag name", "Table of contents");
    /// Disc ID.
    DiscId, "disc-id", tr_mark_in!("tag", "Disc ID"), Cd;
    /// `AccurateRip` disc ID.
    AccurateRipDiscId, "accurate-rip-disc-id", tr_mark_in!("tag", "AccurateRip disc ID"), Cd;
    /// iTunes CDDB IDs.
    ItunesCddb, "itunes-cddb", tr_mark_in!("tag", "iTunes CDDB IDs"), Cd;
    /// iTunes CDDB data.
    ItunesCddbData, "itunes-cddb-data", tr_mark_in!("tag", "iTunes CDDB data"), Cd;
    /// iTunes content ID.
    ItunesContentId, "itunes-content-id", tr_mark_in!("tag", "iTunes content ID"), Store,
        tr_in!("short tag name", "Content ID");
    /// iTunes artist ID.
    ItunesArtistId, "itunes-artist-id", tr_mark_in!("tag", "iTunes artist ID"), Store,
        tr_in!("short tag name", "Artist ID");
    /// iTunes album ID.
    ItunesAlbumId, "itunes-album-id", tr_mark_in!("tag", "iTunes album ID"), Store,
        tr_in!("short tag name", "Album ID");
    /// iTunes composer ID.
    ItunesComposerId, "itunes-composer-id", tr_mark_in!("tag", "iTunes composer ID"), Store,
        tr_in!("short tag name", "Composer ID");
    /// iTunes genre ID.
    ItunesGenreId, "itunes-genre-id", tr_mark_in!("tag", "iTunes genre ID"), Store,
        tr_in!("short tag name", "Genre ID");
    /// iTunes storefront ID.
    ItunesStorefrontId, "itunes-storefront-id", tr_mark_in!("tag", "iTunes storefront ID"), Store,
        tr_in!("short tag name", "Storefront ID");
    /// iTunes account ID.
    ItunesAccountId, "itunes-account-id", tr_mark_in!("tag", "iTunes account ID"), Store,
        tr_in!("short tag name", "Account ID");
    /// `MusicBrainz` recording ID.
    MbRecordingId, "mb-recording-id", tr_mark_in!("tag", "MusicBrainz recording ID"), MusicBrainz,
        tr_in!("short tag name", "Recording ID");
    /// `MusicBrainz` release track ID.
    MbReleaseTrackId, "mb-release-track-id",
        tr_mark_in!("tag", "MusicBrainz release track ID"), MusicBrainz,
        tr_in!("short tag name", "Release track ID");
    /// `MusicBrainz` release ID.
    MbReleaseId, "mb-release-id", tr_mark_in!("tag", "MusicBrainz release ID"), MusicBrainz,
        tr_in!("short tag name", "Release ID");
    /// `MusicBrainz` release group ID.
    MbReleaseGroupId, "mb-release-group-id",
        tr_mark_in!("tag", "MusicBrainz release group ID"), MusicBrainz,
        tr_in!("short tag name", "Release group ID");
    /// `MusicBrainz` artist ID.
    MbArtistId, "mb-artist-id", tr_mark_in!("tag", "MusicBrainz artist ID"), MusicBrainz,
        tr_in!("short tag name", "Artist ID");
    /// `MusicBrainz` release artist ID.
    MbReleaseArtistId, "mb-release-artist-id",
        tr_mark_in!("tag", "MusicBrainz release artist ID"), MusicBrainz,
        tr_in!("short tag name", "Release artist ID");
    /// `MusicBrainz` work ID.
    MbWorkId, "mb-work-id", tr_mark_in!("tag", "MusicBrainz work ID"), MusicBrainz,
        tr_in!("short tag name", "Work ID");
    /// `MusicBrainz` disc ID.
    MbDiscId, "mb-disc-id", tr_mark_in!("tag", "MusicBrainz disc ID"), MusicBrainz,
        tr_in!("short tag name", "Disc ID");
    /// `MusicBrainz` composer ID.
    MbComposerId, "mb-composer-id", tr_mark_in!("tag", "MusicBrainz composer ID"), MusicBrainz,
        tr_in!("short tag name", "Composer ID");
    /// `MusicBrainz` original artist ID.
    MbOriginalArtistId, "mb-original-artist-id",
        tr_mark_in!("tag", "MusicBrainz original artist ID"), MusicBrainz,
        tr_in!("short tag name", "Original artist ID");
    /// `MusicBrainz` original release ID.
    MbOriginalReleaseId, "mb-original-release-id",
        tr_mark_in!("tag", "MusicBrainz original release ID"), MusicBrainz,
        tr_in!("short tag name", "Original release ID");
    /// An `AcoustID` identifier.
    AcoustId, "acoust-id", tr_mark_in!("tag", "AcoustID"), AcoustId,
        tr_in!("short tag name", "ID");
    /// An audio fingerprint for `AcoustID`.
    AcoustFingerprint, "acoust-fingerprint", tr_mark_in!("tag", "AcoustID fingerprint"), AcoustId,
        tr_in!("short tag name", "Fingerprint");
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

    /// The field with the [`Split`](super::Split) of this one, if its text can be split.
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

    /// The field that tells other programs the names in this [`Split`](super::Split), if any.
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

    /// Whether the tag is hidden until the user chooses otherwise, as few people need it.
    #[must_use]
    pub fn starts_hidden(self) -> bool {
        self.group()
            .is_some_and(|group| !matches!(group, TagGroup::ReplayGain | TagGroup::MusicBrainz))
    }

    /// Pictures link to a viewer. The other columns hold text.
    #[must_use]
    pub fn has_column(self) -> bool {
        self == Self::Pictures || self.has_text_column()
    }

    /// Splits and names accompany another tag, and binary data has no text to edit. Subtracks have
    /// rows of their own.
    #[must_use]
    pub fn has_text_column(self) -> bool {
        matches!(self, Self::Custom(_))
            || self.companion_of().is_none()
                && self != Self::Subtracks
                && keys::built_in(self).iter().any(|key| !key.is_binary())
    }

    /// Whether the field has the [names](Self::names) in another one.
    #[must_use]
    pub const fn is_names(self) -> bool {
        matches!(self, Self::ArtistNames | Self::AlbumArtistNames)
    }

    /// Whether the field has a [`Split`](super::Split).
    #[must_use]
    pub const fn is_split(self) -> bool {
        self.companion_of().is_some() && !self.is_names()
    }

    /// Whether the field holds a date.
    #[must_use]
    pub const fn is_date(self) -> bool {
        matches!(
            self,
            Self::ReleaseDate | Self::OriginalDate | Self::RecordingDate
        )
    }

    /// The label to show for a date part. Settings use the field key and the part.
    #[must_use]
    pub fn display_part_name(self, part: DatePart) -> &'static str {
        translation::find_in("tag", self.english_part_name(part))
    }

    /// The English name for searching by either name. Show [`Self::display_part_name`].
    #[must_use]
    pub const fn english_part_name(self, part: DatePart) -> &'static str {
        use DatePart::{Day, Month, Year};
        match (self, part) {
            (Self::OriginalDate, Year) => tr_mark_in!("tag", "Original year"),
            (Self::OriginalDate, Month) => tr_mark_in!("tag", "Original month"),
            (Self::OriginalDate, Day) => tr_mark_in!("tag", "Original day"),
            (Self::ReleaseDate, Year) => tr_mark_in!("tag", "Release year"),
            (Self::ReleaseDate, Month) => tr_mark_in!("tag", "Release month"),
            (Self::ReleaseDate, Day) => tr_mark_in!("tag", "Release day"),
            (Self::RecordingDate, Year) => tr_mark_in!("tag", "Recording year"),
            (Self::RecordingDate, Month) => tr_mark_in!("tag", "Recording month"),
            (Self::RecordingDate, Day) => tr_mark_in!("tag", "Recording day"),
            (_, Year) => tr_mark_in!("tag", "Year"),
            (_, Month) => tr_mark_in!("tag", "Month"),
            (_, Day) => tr_mark_in!("tag", "Day"),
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
                | Self::ReleaseDate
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
