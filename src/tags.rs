//! Read audio properties and edit the tags of a file without a display.
//!
//! One native tag per file is the one that is shown. MPEG, WAV and AIFF prefer an existing
//! `ID3v2` tag. Otherwise MPEG uses an existing APE tag or seeds a new `ID3v2.4` tag from any
//! `ID3v1` data.
//! Edits to `ID3v2.3` and `ID3v2.4` tags keep all other frames as stored.
//! Existing `ID3v2.2` tags are written as `ID3v2.4`. WAV and AIFF without ID3 use native text.
//! Other containers use their native tag. The values of other tags in a file are never merged in,
//! and a save leaves those tags alone unless [`Writing`] asks for more.
//!
//! A read gives every text item of the selected tag by its native key ([`Items`]). The
//! values of a [`Field`] derive from the items through one mapping per tag format, which
//! follows [MusicBrainz Picard's](https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html)
//! for the standard fields. A custom tag ([`CustomTag`]) is a field whose keys the user
//! chose, read and written through the same mapping. As the items outlive the read,
//! [`fields`] can derive the values again for other custom tags without the file.

mod custom;
mod date;
mod error;
mod items;
mod kept;
pub mod save;
pub use custom::{Custom, CustomId, CustomTag, Invalid, Location, NativeKey, Part, Use};
pub use date::DatePart;
pub(crate) use date::{replace as replace_date, shown as shown_date};
pub use error::Error;
pub use items::Items;
pub(crate) use items::Packer;
pub use kept::{Divided, Kept, KeptChanges, KeptValue, divide};
pub(crate) use kept::{number_before, remark_on_edit, uncleared};
mod id3;
mod id3v1;
mod native;
mod split;
mod writing;
use native::Native;
pub use native::{
    Refusal, Stored, TagKind, combined, conflict, field_values, fields, stored, unrelated, written,
};
pub use split::{Split, locate, names, split_of};
use writing::Other;
pub use writing::{Lost, Mode, Writing};

use lofty::{
    ape::ApeFile,
    config::{ParseOptions, ParsingMode},
    file::{AudioFile, FileType},
    flac::FlacFile,
    id3::v2::{Id3v2Tag, Id3v2Version},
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

/// An editable metadata field.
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
    /// A tag the user defined.
    Custom(CustomId),
}

impl Field {
    /// Every standard field. Custom tags come from their definitions.
    pub const ALL: [Self; 75] = [
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::AlbumArtist,
        Self::TrackNumber,
        Self::TrackTotal,
        Self::DiscNumber,
        Self::DiscTotal,
        Self::Date,
        Self::Genre,
        Self::Composer,
        Self::Comment,
        Self::TitleSort,
        Self::ArtistSort,
        Self::AlbumSort,
        Self::AlbumArtistSort,
        Self::ComposerSort,
        Self::OriginalArtist,
        Self::OriginalLyricist,
        Self::OriginalAlbum,
        Self::OriginalDate,
        Self::ReleaseDate,
        Self::RecordingDate,
        Self::Conductor,
        Self::Performer,
        Self::Ensemble,
        Self::Lyricist,
        Self::Writer,
        Self::Arranger,
        Self::Remixer,
        Self::DjMixer,
        Self::Mixer,
        Self::Engineer,
        Self::Producer,
        Self::Label,
        Self::LabelCode,
        Self::CatalogNumber,
        Self::Barcode,
        Self::Medium,
        Self::ReleaseType,
        Self::ReleaseStatus,
        Self::ReleaseCountry,
        Self::Compilation,
        Self::Isrc,
        Self::Bpm,
        Self::Key,
        Self::Mood,
        Self::Language,
        Self::Grouping,
        Self::Work,
        Self::MovementName,
        Self::MovementNumber,
        Self::MovementTotal,
        Self::Subtitle,
        Self::Version,
        Self::DiscSubtitle,
        Self::Description,
        Self::Keywords,
        Self::RecordingLocation,
        Self::Copyright,
        Self::RecordingCopyright,
        Self::License,
        Self::Website,
        Self::Contact,
        Self::EncodedBy,
        Self::Encoder,
        Self::OriginalFileName,
        Self::FileOwner,
        Self::RadioStation,
        Self::ArtistSplit,
        Self::AlbumArtistSplit,
        Self::ArtistSortSplit,
        Self::AlbumArtistSortSplit,
        Self::ArtistNames,
        Self::AlbumArtistNames,
    ];

    /// The stable key used in column settings. A custom tag's key holds its identity, so it
    /// does not change when the tag is renamed.
    #[must_use]
    pub fn key(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Album => "album",
            Self::AlbumArtist => "album-artist",
            Self::TrackNumber => "track-number",
            Self::TrackTotal => "track-total",
            Self::DiscNumber => "disc-number",
            Self::DiscTotal => "disc-total",
            Self::Date => "date",
            Self::Genre => "genre",
            Self::Composer => "composer",
            Self::Comment => "comment",
            Self::TitleSort => "title-sort",
            Self::ArtistSort => "artist-sort",
            Self::AlbumSort => "album-sort",
            Self::AlbumArtistSort => "album-artist-sort",
            Self::ComposerSort => "composer-sort",
            Self::OriginalArtist => "original-artist",
            Self::OriginalLyricist => "original-lyricist",
            Self::OriginalAlbum => "original-album",
            Self::OriginalDate => "original-date",
            Self::ReleaseDate => "release-date",
            Self::RecordingDate => "recording-date",
            Self::Conductor => "conductor",
            Self::Performer => "performer",
            Self::Ensemble => "ensemble",
            Self::Lyricist => "lyricist",
            Self::Writer => "writer",
            Self::Arranger => "arranger",
            Self::Remixer => "remixer",
            Self::DjMixer => "dj-mixer",
            Self::Mixer => "mixer",
            Self::Engineer => "engineer",
            Self::Producer => "producer",
            Self::Label => "label",
            Self::LabelCode => "label-code",
            Self::CatalogNumber => "catalog-number",
            Self::Barcode => "barcode",
            Self::Medium => "medium",
            Self::ReleaseType => "release-type",
            Self::ReleaseStatus => "release-status",
            Self::ReleaseCountry => "release-country",
            Self::Compilation => "compilation",
            Self::Isrc => "isrc",
            Self::Bpm => "bpm",
            Self::Key => "key",
            Self::Mood => "mood",
            Self::Language => "language",
            Self::Grouping => "grouping",
            Self::Work => "work",
            Self::MovementName => "movement-name",
            Self::MovementNumber => "movement-number",
            Self::MovementTotal => "movement-total",
            Self::Subtitle => "subtitle",
            Self::Version => "version",
            Self::DiscSubtitle => "disc-subtitle",
            Self::Description => "description",
            Self::Keywords => "keywords",
            Self::RecordingLocation => "recording-location",
            Self::Copyright => "copyright",
            Self::RecordingCopyright => "recording-copyright",
            Self::License => "license",
            Self::Website => "website",
            Self::Contact => "contact",
            Self::EncodedBy => "encoded-by",
            Self::Encoder => "encoder",
            Self::OriginalFileName => "original-file-name",
            Self::FileOwner => "file-owner",
            Self::RadioStation => "radio-station",
            Self::ArtistSplit => "artist-split",
            Self::AlbumArtistSplit => "album-artist-split",
            Self::ArtistSortSplit => "artist-sort-split",
            Self::AlbumArtistSortSplit => "album-artist-sort-split",
            Self::ArtistNames => "artist-names",
            Self::AlbumArtistNames => "album-artist-names",
            Self::Custom(CustomId(id)) => return format!("custom-{id}").into(),
        })
    }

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

    /// The column title of a standard field. A custom tag's title is its name, which its
    /// definition holds, so it has a placeholder here.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::AlbumArtist => "Album artist",
            Self::TrackNumber => "Track",
            Self::TrackTotal => "Total tracks",
            Self::DiscNumber => "Disc",
            Self::DiscTotal => "Total discs",
            Self::Date => "Date",
            Self::Genre => "Genre",
            Self::Composer => "Composer",
            Self::Comment => "Comment",
            Self::TitleSort => "Title sort",
            Self::ArtistSort => "Artist sort",
            Self::AlbumSort => "Album sort",
            Self::AlbumArtistSort => "Album artist sort",
            Self::ComposerSort => "Composer sort",
            Self::OriginalArtist => "Original artist",
            Self::OriginalLyricist => "Original lyricist",
            Self::OriginalAlbum => "Original album",
            Self::OriginalDate => "Original date",
            Self::ReleaseDate => "Release date",
            Self::RecordingDate => "Recording date",
            Self::Conductor => "Conductor",
            Self::Performer => "Performer",
            Self::Ensemble => "Ensemble",
            Self::Lyricist => "Lyricist",
            Self::Writer => "Writer",
            Self::Arranger => "Arranger",
            Self::Remixer => "Remixer",
            Self::DjMixer => "DJ mixer",
            Self::Mixer => "Mixer",
            Self::Engineer => "Engineer",
            Self::Producer => "Producer",
            Self::Label => "Label",
            Self::LabelCode => "Label code",
            Self::CatalogNumber => "Catalog number",
            Self::Barcode => "Barcode",
            Self::Medium => "Medium",
            Self::ReleaseType => "Release type",
            Self::ReleaseStatus => "Release status",
            Self::ReleaseCountry => "Release country",
            Self::Compilation => "Compilation",
            Self::Isrc => "ISRC",
            Self::Bpm => "BPM",
            Self::Key => "Key",
            Self::Mood => "Mood",
            Self::Language => "Language",
            Self::Grouping => "Grouping",
            Self::Work => "Work",
            Self::MovementName => "Movement",
            Self::MovementNumber => "Movement number",
            Self::MovementTotal => "Total movements",
            Self::Subtitle => "Subtitle",
            Self::Version => "Version",
            Self::DiscSubtitle => "Disc subtitle",
            Self::Description => "Description",
            Self::Keywords => "Keywords",
            Self::RecordingLocation => "Recording location",
            Self::Copyright => "Copyright",
            Self::RecordingCopyright => "Recording copyright",
            Self::License => "License",
            Self::Website => "Artist website",
            Self::Contact => "Contact",
            Self::EncodedBy => "Encoded by",
            Self::Encoder => "Encoder",
            Self::OriginalFileName => "Original file name",
            Self::FileOwner => "File owner",
            Self::RadioStation => "Radio station",
            Self::ArtistSplit => "Artist split",
            Self::AlbumArtistSplit => "Album artist split",
            Self::ArtistSortSplit => "Artist sort split",
            Self::AlbumArtistSortSplit => "Album artist sort split",
            Self::ArtistNames => "Artist names",
            Self::AlbumArtistNames => "Album artist names",
            Self::Custom(_) => "Custom tag",
        }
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
#[derive(Debug)]
pub struct Metadata {
    /// Audio container identified by probing the stream.
    pub format: FileType,
    /// Duration, bitrate, sample rate and channel count where available.
    pub properties: FileProperties,
    /// Device and inode of the file that supplied the displayed tag.
    pub file_id: (u64, u64),
    /// File length in bytes, including metadata.
    pub size: u64,
    /// Values of the standard fields and of the custom tags in `custom`, from the selected tag.
    pub fields: Fields,
    /// Every text item of the selected tag, from which `fields` derive.
    pub items: Items,
    /// The custom tags `fields` was derived with.
    pub custom: Custom,
    /// Selected native tag, including the version before any edit.
    pub tag: TagKind,
    /// Whether the file does not have that tag yet, so that a save would add it.
    pub untagged: bool,
    /// The items of the tags that the file has besides the selected one, if a save can also write
    /// those. A picture or other data without text has `(data)` for its value.
    pub others: BTreeMap<TagKind, Items>,
}

impl Metadata {
    /// Whether the selected tag can store this field. Individual values, read-only
    /// flags and conflicts with existing frames are checked at write time.
    #[must_use]
    pub fn supports(&self, field: Field) -> bool {
        self.tag.has_place(&self.items, field, &self.custom)
    }

    /// Choose which version of `ID3v2` a save adds to an MP3 file without a tag.
    pub fn set_new_id3v23(&mut self, v3: bool) {
        if self.untagged {
            self.tag = if v3 { TagKind::Id3v23 } else { TagKind::Id3v24 };
        }
    }

    /// Derive the field values again for another set of custom tags, without reading the file.
    pub fn set_custom(&mut self, custom: &Custom) {
        if self.custom != *custom {
            self.custom = custom.clone();
            self.fields = fields(self.tag, &self.items, custom);
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

/// Inspect the file without writing it. `custom` are the custom tags to show values of.
///
/// # Errors
/// Returns an error for I/O failures, unsupported containers or invalid files.
pub fn read(path: &Path, custom: &Custom) -> Result<Metadata> {
    Ok(open(path, false)?.metadata(custom))
}

/// What a library keeps of a file.
pub(crate) struct Summary {
    pub(crate) format: FileType,
    pub(crate) properties: FileProperties,
    pub(crate) size: u64,
    pub(crate) tag: TagKind,
    pub(crate) items: Items,
}

/// Read only what a library keeps of a file.
pub(crate) fn summary(path: &Path) -> Result<Summary> {
    let opened = open(path, false)?;
    Ok(Summary {
        format: opened.format,
        size: opened.stat.len(),
        tag: opened.tag.kind(),
        items: opened.tag.items(),
        properties: opened.properties,
    })
}

struct Opened {
    format: FileType,
    properties: FileProperties,
    stat: std::fs::Metadata,
    tag: Native,
    /// Whether the file lacks the tag.
    untagged: bool,
    /// The other tags that a save can write.
    others: Vec<Native>,
}

impl Opened {
    fn metadata(&self, custom: &Custom) -> Metadata {
        let (tag, items) = (self.tag.kind(), self.tag.items());
        Metadata {
            format: self.format,
            properties: self.properties.clone(),
            size: self.stat.len(),
            file_id: (self.stat.dev(), self.stat.ino()),
            fields: fields(tag, &items, custom),
            items,
            custom: custom.clone(),
            tag,
            untagged: self.untagged,
            others: self
                .others
                .iter()
                .map(|tag| (tag.kind(), tag.all_items()))
                .collect(),
        }
    }

    /// Add a missing `ID3v2` tag in the version of `kind`.
    fn add_as(&mut self, kind: TagKind) {
        if self.untagged
            && kind == TagKind::Id3v23
            && let Native::Id3(tag) = &mut self.tag
        {
            tag.set_original_version(Id3v2Version::V3);
        }
    }

    /// Write the edits to the file this was read from or to a copy of it.
    fn save(&mut self, path: &Path, changes: &Fields, custom: &Custom) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut written = self.tag.apply(changes, custom)?;
        if self.untagged {
            // A new tag also gets what an `ID3v1` tag has.
            written.extend(self.tag.items().iter().map(|(key, _)| key.to_owned()));
        }
        if let Some(edits) = self.tag.id3_edits(written) {
            return id3::save(path, self.format, &edits, self.tag.id3_version());
        }
        self.tag.save(path, self.format)
    }

    /// Write or remove the other tags of the file after [`save`](Self::save).
    fn save_others(self, path: &Path, others: &[Other]) -> Result<()> {
        let mut tags: BTreeMap<_, _> = self
            .others
            .into_iter()
            .map(|tag| (tag.kind(), tag))
            .collect();
        for other in others {
            let tag = tags.remove(&other.kind);
            let mut tag = tag.unwrap_or_else(|| Native::empty(other.kind));
            match other.writes() {
                Some(writes) => {
                    tag.write(writes)?;
                    tag.save(path, self.format)?;
                }
                None => tag.remove(path, self.format)?,
            }
        }
        Ok(())
    }
}

/// Replace only the supplied fields, directly in the file. The app saves through [`save::Change`]
/// instead, which changes a copy and checks it first. Use an empty list to delete a field.
/// Only ID3 validates date syntax (YYYY, YYYY-MM or YYYY-MM-DD).
/// Other tags store dates as text. `ID3v2.3` requires a year or full date, and a year alone
/// for the original date. Combined text pairs require a number when setting a total.
/// `custom` defines the custom tags among the fields.
///
/// # Errors
/// Fails for unsupported fields or values, parsing errors and write failures.
/// Writes directly to the given path. An I/O failure can leave a partial write.
pub fn write(path: &Path, changes: &Fields, custom: &Custom) -> Result<()> {
    open(path, true)?.save(path, changes, custom)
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
    let format = probe(&mut reader)?;
    let options = options(format, read_art);
    let mut others = Vec::new();
    let mut untagged = false;
    let (properties, tag) = match format {
        FileType::Mpeg => {
            let mut file = MpegFile::read_from(&mut reader, options)?;
            let tag = match (file.remove_id3v2(), file.remove_ape()) {
                (Some(tag), ape) => {
                    others.extend(ape.map(Native::Ape));
                    Some(Native::Id3(tag))
                }
                (None, ape) => ape.map(Native::Ape),
            };
            untagged = tag.is_none();
            let mut legacy = id3v1::Tag::read(&mut reader)?;
            if let Some(legacy) = &mut legacy {
                legacy.note_lyrics(&file);
            }
            let tag = tag.unwrap_or_else(|| native::from_legacy(legacy.as_ref()));
            others.extend(legacy.map(Native::Id3v1));
            ((*file.properties()).into(), tag)
        }
        FileType::Flac => {
            let mut file = FlacFile::read_from(&mut reader, options)?;
            let mut tag = file.remove_vorbis_comments().unwrap_or_default();
            // The comments writer replaces FLAC picture blocks too.
            for (picture, info) in file.pictures() {
                tag.insert_picture(picture.clone(), Some(*info))
                    .map_err(|e| Error::Unreadable(e.into()))?;
            }
            ((*file.properties()).into(), Native::Vorbis(tag))
        }
        FileType::Vorbis => {
            let file = VorbisFile::read_from(&mut reader, options)?;
            (
                (*file.properties()).into(),
                Native::Vorbis(file.vorbis_comments().clone()),
            )
        }
        FileType::Opus => {
            let file = OpusFile::read_from(&mut reader, options)?;
            (
                (*file.properties()).into(),
                Native::Vorbis(file.vorbis_comments().clone()),
            )
        }
        FileType::Mp4 => {
            let mut file = Mp4File::read_from(&mut reader, options)?;
            (
                file.properties().clone().into(),
                Native::Mp4(file.remove_ilst().unwrap_or_default()),
            )
        }
        FileType::WavPack => {
            let mut file = WavPackFile::read_from(&mut reader, options)?;
            (
                (*file.properties()).into(),
                Native::Ape(file.remove_ape().unwrap_or_default()),
            )
        }
        FileType::Ape => {
            let mut file = ApeFile::read_from(&mut reader, options)?;
            (
                file.properties().clone().into(),
                Native::Ape(file.remove_ape().unwrap_or_default()),
            )
        }
        FileType::Wav => {
            let mut file = WavFile::read_from(&mut reader, options)?;
            let riff = file.remove_riff_info().map(Native::Riff);
            let tag = beside_id3(file.remove_id3v2(), riff, TagKind::Riff, &mut others);
            ((*file.properties()).into(), tag)
        }
        FileType::Aiff => {
            let mut file = AiffFile::read_from(&mut reader, options)?;
            let text = file.remove_text_chunks().map(Native::Aiff);
            let tag = beside_id3(file.remove_id3v2(), text, TagKind::Aiff, &mut others);
            (file.properties().clone().into(), tag)
        }
        _ => return Err(Error::UnsupportedFormat("This audio format")),
    };
    Ok(Opened {
        format,
        properties,
        stat,
        tag,
        untagged,
        others,
    })
}

/// Select the ID3 tag of a WAV or AIFF file if it has one, and else its native text, which is the
/// other tag otherwise.
fn beside_id3(
    id3: Option<Id3v2Tag>,
    native: Option<Native>,
    kind: TagKind,
    others: &mut Vec<Native>,
) -> Native {
    let Some(id3) = id3 else {
        return native.unwrap_or_else(|| Native::empty(kind));
    };
    others.extend(native);
    Native::Id3(id3)
}

#[cfg(test)]
mod tests;
