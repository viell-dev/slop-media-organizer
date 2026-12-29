//! Standard tags, their stable keys and column properties.

use std::borrow::Cow;

use super::{CustomId, DatePart, keys};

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
    pub const fn title(self) -> &'static str {
        match self {
            Self::LinksAndSeries => "Links & series",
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

// Declaration order is also the order of Field::ALL and the derived Ord implementation.
macro_rules! standard_fields {
    ($($(#[$doc:meta])+ $field:ident, $key:literal, $title:literal $(, $group:ident, $short:literal)?;)+) => {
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
    /// Track title.
    Title, "title", "Title";
    /// Track performers.
    Artist, "artist", "Artist";
    /// Release title.
    Album, "album", "Album";
    /// Release performers.
    AlbumArtist, "album-artist", "Album artist";
    /// Position on the disc.
    TrackNumber, "track-number", "Track";
    /// Tracks on the disc.
    TrackTotal, "track-total", "Total tracks";
    /// Disc position in the release.
    DiscNumber, "disc-number", "Disc";
    /// Discs in the release.
    DiscTotal, "disc-total", "Total discs";
    /// Date of this release, retaining the supplied precision.
    ReleaseDate, "release-date", "Release date";
    /// Musical genre.
    Genre, "genre", "Genre";
    /// Composers.
    Composer, "composer", "Composer";
    /// General comment.
    Comment, "comment", "Comment";
    /// Sort key for the title.
    TitleSort, "title-sort", "Title sort";
    /// Sort key for the track artist.
    ArtistSort, "artist-sort", "Artist sort";
    /// Sort key for the album.
    AlbumSort, "album-sort", "Album sort";
    /// Sort key for the album artist.
    AlbumArtistSort, "album-artist-sort", "Album artist sort";
    /// Sort key for the composer.
    ComposerSort, "composer-sort", "Composer sort";
    /// Performers of the original recording.
    OriginalArtist, "original-artist", "Original artist";
    /// Writers of the original lyrics.
    OriginalLyricist, "original-lyricist", "Original lyricist";
    /// Title of the original release.
    OriginalAlbum, "original-album", "Original album";
    /// Date of the original release.
    OriginalDate, "original-date", "Original date";
    /// Date of the recording.
    RecordingDate, "recording-date", "Recording date";
    /// Conductor.
    Conductor, "conductor", "Conductor";
    /// Performers, each as the tagger wrote them, such as with an instrument.
    Performer, "performer", "Performer";
    /// Orchestra, choir or other ensemble.
    Ensemble, "ensemble", "Ensemble";
    /// Writers of the lyrics.
    Lyricist, "lyricist", "Lyricist";
    /// Writers of the song, where the tagger does not say of what.
    Writer, "writer", "Writer";
    /// Arrangers.
    Arranger, "arranger", "Arranger";
    /// Remixers.
    Remixer, "remixer", "Remixer";
    /// People who mixed the tracks of a release into each other.
    DjMixer, "dj-mixer", "DJ mixer";
    /// Mixing engineers.
    Mixer, "mixer", "Mixer";
    /// Recording and other engineers.
    Engineer, "engineer", "Engineer";
    /// Producers.
    Producer, "producer", "Producer";
    /// Record label.
    Label, "label", "Label";
    /// The label's number at a collecting society, such as LC 0193.
    LabelCode, "label-code", "Label code";
    /// The label's catalog number of the release.
    CatalogNumber, "catalog-number", "Catalog number";
    /// Barcode of the release.
    Barcode, "barcode", "Barcode";
    /// What the music was released on, such as a CD.
    Medium, "medium", "Medium";
    /// Kind of release, such as an album or a single.
    ReleaseType, "release-type", "Release type";
    /// Whether the release is official, a promotion or a bootleg.
    ReleaseStatus, "release-status", "Release status";
    /// Country of the release.
    ReleaseCountry, "release-country", "Release country";
    /// Whether the release has tracks of various artists, as 1 or 0.
    Compilation, "compilation", "Compilation";
    /// International Standard Recording Code.
    Isrc, "isrc", "ISRC";
    /// Beats per minute.
    Bpm, "bpm", "BPM";
    /// Musical key.
    Key, "key", "Key";
    /// Mood.
    Mood, "mood", "Mood";
    /// Language of the lyrics.
    Language, "language", "Language";
    /// Content group.
    Grouping, "grouping", "Grouping";
    /// The work that a movement is part of.
    Work, "work", "Work";
    /// Title of the movement.
    MovementName, "movement-name", "Movement";
    /// Position of the movement in the work.
    MovementNumber, "movement-number", "Movement number";
    /// Movements of the work.
    MovementTotal, "movement-total", "Total movements";
    /// Subtitle of the track.
    Subtitle, "subtitle", "Subtitle";
    /// Which version of the track it is, such as a remix.
    Version, "version", "Version";
    /// Subtitle of the release.
    AlbumSubtitle, "album-subtitle", "Album subtitle";
    /// Which version of the release it is, such as an anniversary edition.
    AlbumVersion, "album-version", "Album version";
    /// Title of the disc within the release.
    DiscSubtitle, "disc-subtitle", "Disc subtitle";
    /// Description of the track.
    Description, "description", "Description";
    /// Keywords.
    Keywords, "keywords", "Keywords";
    /// Where the track was recorded.
    RecordingLocation, "recording-location", "Recording location";
    /// Copyright notice.
    Copyright, "copyright", "Copyright";
    /// Copyright notice of the recording, as after a ℗.
    RecordingCopyright, "recording-copyright", "Recording copyright";
    /// License, or its address on the web.
    License, "license", "License";
    /// Website of the artist.
    Website, "website", "Artist website";
    /// How to reach the people behind the track.
    Contact, "contact", "Contact";
    /// Person or organization that encoded the file.
    EncodedBy, "encoded-by", "Encoded by";
    /// Software that encoded the file, with its settings.
    Encoder, "encoder", "Encoder";
    /// Name that the file had at first.
    OriginalFileName, "original-file-name", "Original file name";
    /// Owner or licensee of the file.
    FileOwner, "file-owner", "File owner";
    /// Radio station that the track was recorded from.
    RadioStation, "radio-station", "Radio station";
    /// The [`Split`](super::Split) of the artist.
    ArtistSplit, "artist-split", "Artist split";
    /// The [`Split`](super::Split) of the album artist.
    AlbumArtistSplit, "album-artist-split", "Album artist split";
    /// The [`Split`](super::Split) of the sort key for the track artist.
    ArtistSortSplit, "artist-sort-split", "Artist sort split";
    /// The [`Split`](super::Split) of the sort key for the album artist.
    AlbumArtistSortSplit, "album-artist-sort-split", "Album artist sort split";
    /// The names in the split of the artist, for other programs.
    ArtistNames, "artist-names", "Artist names";
    /// The names in the split of the album artist, for other programs.
    AlbumArtistNames, "album-artist-names", "Album artist names";
    /// Official page of the recording.
    RecordingWebsite, "recording-website", "Recording website", LinksAndSeries, "Recording website";
    /// Official page of the source of the recording.
    SourceWebsite, "source-website", "Source website", LinksAndSeries, "Source website";
    /// Official page of the label or publisher.
    LabelWebsite, "label-website", "Label website", LinksAndSeries, "Label website";
    /// Official page of the radio station.
    RadioWebsite, "radio-station-website", "Radio station website", LinksAndSeries, "Radio station website";
    /// Where to find offers for the recording.
    PurchaseInfo, "purchase-information", "Purchase information", LinksAndSeries, "Purchase information";
    /// Where to pay for the recording.
    PaymentWebsite, "payment-website", "Payment website", LinksAndSeries, "Payment website";
    /// A named series of releases.
    ReleaseSeries, "release-series", "Release series", LinksAndSeries, "Release series";
    /// `ReplayGain` track gain.
    ReplayGainTrackGain, "replay-gain-track-gain", "Track gain", ReplayGain, "Track gain";
    /// `ReplayGain` track peak.
    ReplayGainTrackPeak, "replay-gain-track-peak", "Track peak", ReplayGain, "Track peak";
    /// `ReplayGain` track loudness range.
    ReplayGainTrackRange, "replay-gain-track-range", "Track range", ReplayGain, "Track range";
    /// `ReplayGain` album gain.
    ReplayGainAlbumGain, "replay-gain-album-gain", "Album gain", ReplayGain, "Album gain";
    /// `ReplayGain` album peak.
    ReplayGainAlbumPeak, "replay-gain-album-peak", "Album peak", ReplayGain, "Album peak";
    /// `ReplayGain` album loudness range.
    ReplayGainAlbumRange, "replay-gain-album-range", "Album range", ReplayGain, "Album range";
    /// `ReplayGain` reference loudness.
    ReplayGainReferenceLoudness, "replay-gain-reference-loudness", "Reference loudness", ReplayGain, "Reference loudness";
    /// `MP3Gain` undo.
    Mp3GainUndo, "mp3-gain-undo", "MP3Gain undo", Mp3Gain, "Undo";
    /// `MP3Gain` track range.
    Mp3GainMinMax, "mp3-gain-min-max", "MP3Gain track range", Mp3Gain, "Track range";
    /// `MP3Gain` album range.
    Mp3GainAlbumMinMax, "mp3-gain-album-min-max", "MP3Gain album range", Mp3Gain, "Album range";
    /// iTunes Sound Check.
    SoundCheck, "sound-check", "iTunes Sound Check", Playback, "Sound Check";
    /// iTunes gapless data.
    Gapless, "gapless", "iTunes gapless data", Playback, "Gapless data";
    /// iTunes gapless album.
    GaplessAlbum, "gapless-album", "iTunes gapless album", Playback, "Gapless album";
    /// Relative volume.
    RelativeVolume, "relative-volume", "Relative volume";
    /// Pictures.
    Pictures, "pictures", "Pictures";
    /// Private frames.
    PrivateFrames, "private-frames", "Private frames";
    /// Play count.
    PlayCount, "play-count", "Play count";
    /// Whether the user likes the song best, as 1.
    Favorite, "favorite", "Favorite";
    /// Stars from 0 to 5.
    Rating, "rating", "Rating";
    /// Lyrics.
    Lyrics, "lyrics", "Lyrics";
    /// Unique file identifiers.
    UniqueFileIds, "unique-file-ids", "Unique file identifiers";
    /// CD identifier.
    CdIdentifier, "cd-identifier", "CD identifier", Cd, "Identifier";
    /// CD table of contents.
    CdToc, "cd-toc", "CD table of contents", Cd, "Table of contents";
    /// Disc ID.
    DiscId, "disc-id", "Disc ID", Cd, "Disc ID";
    /// `AccurateRip` disc ID.
    AccurateRipDiscId, "accurate-rip-disc-id", "AccurateRip disc ID", Cd, "AccurateRip disc ID";
    /// iTunes CDDB IDs.
    ItunesCddb, "itunes-cddb", "iTunes CDDB IDs", Cd, "iTunes CDDB IDs";
    /// iTunes CDDB data.
    ItunesCddbData, "itunes-cddb-data", "iTunes CDDB data", Cd, "iTunes CDDB data";
    /// iTunes content ID.
    ItunesContentId, "itunes-content-id", "iTunes content ID", Store, "Content ID";
    /// iTunes artist ID.
    ItunesArtistId, "itunes-artist-id", "iTunes artist ID", Store, "Artist ID";
    /// iTunes album ID.
    ItunesAlbumId, "itunes-album-id", "iTunes album ID", Store, "Album ID";
    /// iTunes composer ID.
    ItunesComposerId, "itunes-composer-id", "iTunes composer ID", Store, "Composer ID";
    /// iTunes genre ID.
    ItunesGenreId, "itunes-genre-id", "iTunes genre ID", Store, "Genre ID";
    /// iTunes storefront ID.
    ItunesStorefrontId, "itunes-storefront-id", "iTunes storefront ID", Store, "Storefront ID";
    /// iTunes account ID.
    ItunesAccountId, "itunes-account-id", "iTunes account ID", Store, "Account ID";
    /// `MusicBrainz` recording ID.
    MbRecordingId, "mb-recording-id", "MusicBrainz recording ID", MusicBrainz, "Recording ID";
    /// `MusicBrainz` release track ID.
    MbReleaseTrackId, "mb-release-track-id", "MusicBrainz release track ID", MusicBrainz, "Release track ID";
    /// `MusicBrainz` release ID.
    MbReleaseId, "mb-release-id", "MusicBrainz release ID", MusicBrainz, "Release ID";
    /// `MusicBrainz` release group ID.
    MbReleaseGroupId, "mb-release-group-id", "MusicBrainz release group ID", MusicBrainz, "Release group ID";
    /// `MusicBrainz` artist ID.
    MbArtistId, "mb-artist-id", "MusicBrainz artist ID", MusicBrainz, "Artist ID";
    /// `MusicBrainz` release artist ID.
    MbReleaseArtistId, "mb-release-artist-id", "MusicBrainz release artist ID", MusicBrainz, "Release artist ID";
    /// `MusicBrainz` work ID.
    MbWorkId, "mb-work-id", "MusicBrainz work ID", MusicBrainz, "Work ID";
    /// `MusicBrainz` disc ID.
    MbDiscId, "mb-disc-id", "MusicBrainz disc ID", MusicBrainz, "Disc ID";
    /// `MusicBrainz` composer ID.
    MbComposerId, "mb-composer-id", "MusicBrainz composer ID", MusicBrainz, "Composer ID";
    /// `MusicBrainz` original artist ID.
    MbOriginalArtistId, "mb-original-artist-id", "MusicBrainz original artist ID", MusicBrainz, "Original artist ID";
    /// `MusicBrainz` original release ID.
    MbOriginalReleaseId, "mb-original-release-id", "MusicBrainz original release ID", MusicBrainz, "Original release ID";
    /// An `AcoustID` identifier.
    AcoustId, "acoust-id", "AcoustID", AcoustId, "ID";
    /// An audio fingerprint for `AcoustID`.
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

    /// The group this tag moves with in settings.
    #[must_use]
    pub fn group(self) -> Option<TagGroup> {
        self.grouped().map(|(group, _)| group)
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

    /// Splits and names accompany another tag, and binary data has no text to edit.
    #[must_use]
    pub fn has_text_column(self) -> bool {
        matches!(self, Self::Custom(_))
            || self.companion_of().is_none()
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
