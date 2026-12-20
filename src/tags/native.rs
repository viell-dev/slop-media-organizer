use super::{
    Custom, Error,
    Field::{
        self, Album, AlbumArtist, AlbumArtistNames, AlbumArtistSort, AlbumArtistSortSplit,
        AlbumArtistSplit, AlbumSort, Arranger, Artist, ArtistNames, ArtistSort, ArtistSortSplit,
        ArtistSplit, Barcode, Bpm, CatalogNumber, Comment, Compilation, Composer, ComposerSort,
        Conductor, Contact, Copyright, Date, Description, DiscNumber, DiscSubtitle, DiscTotal,
        DjMixer, EncodedBy, Encoder, Engineer, Ensemble, FileOwner, Genre, Grouping, Isrc, Key,
        Keywords, Label, LabelCode, Language, License, Lyricist, Medium, Mixer, Mood, MovementName,
        MovementNumber, MovementTotal, OriginalAlbum, OriginalArtist, OriginalDate,
        OriginalFileName, OriginalLyricist, Performer, Producer, RadioStation, RecordingCopyright,
        RecordingDate, RecordingLocation, ReleaseCountry, ReleaseDate, ReleaseStatus, ReleaseType,
        Remixer, Subtitle, Title, TitleSort, TrackNumber, TrackTotal, Version, Website, Work,
        Writer,
    },
    Fields, Items, Location, Result, Split, Use, date, id3, id3v1,
};
use lofty::{
    TextEncoding,
    ape::{ApeItem, ApeTag},
    config::WriteOptions,
    file::FileType,
    id3::v1::GENRES,
    id3::v2::{
        CommentFrame, ExtendedTextFrame, Frame, FrameId, Id3v2Tag, Id3v2Version, KeyValueFrame,
        TextInformationFrame, TimestampFrame, UrlLinkFrame,
    },
    iff::{aiff::AiffTextChunks, wav::RiffInfoList},
    mp4::{Atom, AtomData, AtomIdent, DataType, Ilst},
    ogg::tag::VorbisComments,
    tag::{Accessor, ItemValue, TagExt, items::Timestamp},
};
use std::{borrow::Cow, fs::File, path::Path};

pub(super) enum Native {
    Id3(Id3v2Tag),
    Vorbis(VorbisComments),
    Mp4(Ilst),
    Ape(ApeTag),
    Riff(RiffInfoList),
    Aiff(AiffTextChunks),
    Id3v1(id3v1::Tag),
}

/// What stands for an item that holds no text, such as a picture.
pub(super) const DATA: &str = "(data)";

/// A new `ID3v2` tag with what an `ID3v1` tag has.
pub(super) fn from_legacy(legacy: Option<&id3v1::Tag>) -> Native {
    let custom = Custom::default();
    let mut tag = Native::empty(TagKind::Id3v24);
    if let Some(legacy) = legacy {
        for (field, values) in fields(TagKind::Id3v1, &legacy.items(), &custom) {
            // `ID3v2` has no place for a year such as `99`.
            let _ = tag.apply(&Fields::from([(field, values)]), &custom);
        }
    }
    tag
}

/// A kind of native tag. One in each file is selected for display and editing.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TagKind {
    /// ID3v2.2, upgraded to ID3v2.4 on write.
    Id3v22,
    /// ID3v2.3, retained on write.
    Id3v23,
    /// ID3v2.4, including new MPEG tags.
    Id3v24,
    /// Vorbis comments in FLAC, Vorbis or Opus.
    Vorbis,
    /// MP4 item list.
    Mp4,
    /// APE items.
    Ape,
    /// RIFF INFO.
    Riff,
    /// AIFF text chunks.
    Aiff,
    /// `ID3v1`, which is never the selected one.
    Id3v1,
}

impl TagKind {
    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Id3v22 => "id3v2.2",
            Self::Id3v23 => "id3v2.3",
            Self::Id3v24 => "id3v2.4",
            Self::Vorbis => "vorbis",
            Self::Mp4 => "mp4",
            Self::Ape => "ape",
            Self::Riff => "riff",
            Self::Aiff => "aiff",
            Self::Id3v1 => "id3v1",
        }
    }

    /// What the kind is called.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Id3v22 => "ID3v2.2",
            Self::Id3v23 => "ID3v2.3",
            Self::Id3v24 => "ID3v2.4",
            Self::Vorbis => "Vorbis comment",
            Self::Mp4 => "MP4",
            Self::Ape => "APE",
            Self::Riff => "RIFF INFO",
            Self::Aiff => "AIFF text",
            Self::Id3v1 => "ID3v1",
        }
    }

    /// The tag kind with this [`code`](Self::code).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        [
            Self::Id3v22,
            Self::Id3v23,
            Self::Id3v24,
            Self::Vorbis,
            Self::Mp4,
            Self::Ape,
            Self::Riff,
            Self::Aiff,
            Self::Id3v1,
        ]
        .into_iter()
        .find(|kind| kind.code() == code)
    }

    pub(super) const fn id3(self) -> bool {
        matches!(self, Self::Id3v22 | Self::Id3v23 | Self::Id3v24)
    }

    /// Where the keys of a tag of this kind are defined. Those of AIFF text chunks and `ID3v1` are
    /// fixed.
    #[must_use]
    pub const fn location(self) -> Option<Location> {
        match self {
            Self::Id3v22 | Self::Id3v23 | Self::Id3v24 => Some(Location::Id3),
            Self::Vorbis => Some(Location::Vorbis),
            Self::Mp4 => Some(Location::Mp4),
            Self::Ape => Some(Location::Ape),
            Self::Riff => Some(Location::Riff),
            Self::Aiff | Self::Id3v1 => None,
        }
    }

    /// The keys that a field is stored under, in the order they are tried.
    pub(super) fn keys(self, field: Field, custom: &Custom) -> impl Iterator<Item = (&str, Use)> {
        let fixed = match self {
            Self::Aiff => aiff_chunk(field),
            Self::Id3v1 => id3v1::key(field),
            _ => None,
        };
        fixed
            .map(|key| (key, Use::Write))
            .into_iter()
            .chain(keys(field, self.location(), custom))
    }

    pub(crate) fn multiple(self, field: Field, custom: &Custom) -> bool {
        let mut keys = self.keys(field, custom).map(|(key, _)| key);
        let paired = pair(self.location(), field).is_some();
        if field.is_split() {
            return false;
        }
        match self {
            Self::Id3v23 | Self::Riff | Self::Id3v1 => false,
            Self::Id3v22 | Self::Id3v24 => {
                !keys.any(|key| key == "COMM" || id3_timestamp(key) || id3_link(key)) && !paired
            }
            Self::Aiff => field == Comment,
            Self::Mp4 => !keys.any(|key| key == FLAG || mp4_integer(key)) && !paired,
            Self::Ape => !paired,
            Self::Vorbis => true,
        }
    }

    /// Why a value is a mistake in any tag of this kind.
    fn mistake(self, field: Field, value: &str, custom: &Custom) -> Option<&'static str> {
        if value.is_empty() {
            return Some("Text contains an empty value");
        }
        if value.contains('\0') {
            return Some("Text contains a NUL character");
        }
        let mut keys = self.keys(field, custom);
        if self.id3() && genre(value) != value && keys.any(|(key, _)| key == GENRE) {
            return Some("ID3 reads this as a genre number. Enter the name");
        }
        if field.is_date() {
            return date::error(value);
        }
        if field.is_split() && Split::new(value).is_none() {
            return Some("This is not a split of a text");
        }
        if field == Compilation && !["0", "1"].contains(&value) {
            return Some("Enter 1 for a compilation, or 0");
        }
        None
    }

    /// Check one component of an edit without opening the file. Other constraints,
    /// such as the number paired with a total, need the complete change set.
    pub(crate) fn refusal(self, field: Field, value: &str, custom: &Custom) -> Option<Refusal> {
        if let Some(mistake) = self.mistake(field, value, custom) {
            return Some(Refusal::Mistake(mistake));
        }
        if field.is_date() && date::has_unknown(value) {
            // Other programs would take the placeholder for the year.
            let reason = "No tag can store a date without its year or month";
            return Some(Refusal::NoRoom(reason));
        }
        if self == Self::Mp4 && pair(self.location(), field).is_some() {
            return mp4_number(value).err();
        }
        // An edit has to fit every key it is written to.
        let keys = self.keys(field, custom);
        let mut keys = keys.filter(|(_, usage)| *usage != Use::Read);
        keys.find_map(|(key, _)| match self {
            Self::Id3v22 | Self::Id3v23 | Self::Id3v24 if id3_link(key) => {
                let reason = "ID3 stores a web address only in ASCII characters";
                (!value.is_ascii()).then_some(Refusal::NoRoom(reason))
            }
            Self::Id3v22 | Self::Id3v23 | Self::Id3v24 => {
                let reason = id3_key_date(key, value, self == Self::Id3v23)?.err()?;
                Some(if date::error(value).is_none() {
                    Refusal::NoRoom(reason)
                } else {
                    Refusal::Mistake(reason)
                })
            }
            Self::Mp4 if key == FLAG => mp4_flag(value).err(),
            Self::Mp4 if mp4_integer(key) => mp4_short(value).err(),
            _ => None,
        })
    }

    /// What such a tag can hold of a value that it has no room for: the year of a date, or a tempo
    /// as a whole number.
    pub(super) fn fitting(self, field: Field, value: &str, custom: &Custom) -> Option<String> {
        let fits = |value: &str| self.refusal(field, value, custom).is_none();
        if field.is_date() {
            let date = date::shorter(value).find(|date| fits(date));
            return date.map(str::to_owned);
        }
        let tempo = (field == Bpm).then(|| value.parse::<f64>().ok())?;
        let tempo = tempo.map(|tempo| tempo.round().to_string());
        tempo.filter(|tempo| fits(tempo))
    }

    /// Whether such tags write a total after its number, so that they have none without it.
    pub(super) fn numbers_totals(self) -> bool {
        self.id3() || self == Self::Ape
    }

    /// Whether an edit can store a value for a field in a tag with these items. It cannot where
    /// the field has no key, where the app only reads its keys, or where it does not add them and
    /// the tag has none of them.
    pub(super) fn has_place(self, items: &Items, field: Field, custom: &Custom) -> bool {
        let any = [String::from("value")];
        !written(self, items, field, &any, custom).is_empty()
    }
}

/// Why a tag does not take a value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// The value is a mistake, or has to be written in another way.
    Mistake(&'static str),
    /// Nothing is wrong with the value, but this kind of tag cannot hold it.
    NoRoom(&'static str),
}

impl Refusal {
    /// The reason in plain language.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Mistake(reason) | Self::NoRoom(reason) => reason,
        }
    }
}

/// The ID3 frame of the genre, which can name one by its `ID3v1` number.
const GENRE: &str = "TCON";

/// The MP4 atom that marks the tracks of a compilation, which holds a flag.
const FLAG: &str = "cpil";

/// Whether an MP4 atom holds a whole number: the tempo, or the number or total of movements.
fn mp4_integer(key: &str) -> bool {
    ["tmpo", "©mvi", "©mvc"].contains(&key)
}

/// Whether an ID3 frame holds a web address, which has neither an encoding nor a description.
pub(super) fn id3_link(key: &str) -> bool {
    key.len() == 4 && key.starts_with('W')
}

/// What the key of an ID3 credit begins with. The role follows, such as `producer`.
pub(super) const CREDIT: &str = "TIPL:";

/// The roles that a standard field has. Some programs write them in another case.
const ROLES: [&str; 5] = ["arranger", "producer", "engineer", "mix", "DJ-mix"];

/// The usual spelling of the role in an ID3 credit.
pub(super) fn role(text: &str) -> &str {
    let mut known = ROLES.into_iter();
    known
        .find(|role| role.eq_ignore_ascii_case(text))
        .unwrap_or(text)
}

/// The native key of a standard field in each tag format. `None` leaves the field out of the
/// format. Combined pairs share a key and are processed together.
///
/// An ID3 key is a frame ID, `TXXX:` and the description of a user text frame, or [`CREDIT`] and
/// the role of the people in the list of credits. An MP4 key is a four-character atom, or `----:`
/// with the namespace and name of a freeform atom.
struct Keys {
    field: Field,
    /// By [`Location`] order.
    keys: [Option<&'static str>; 5],
}

const fn key(key: &'static str) -> Option<&'static str> {
    if key.is_empty() { None } else { Some(key) }
}

const fn row(
    field: Field,
    id3: &'static str,
    vorbis: &'static str,
    ape: &'static str,
    mp4: &'static str,
    riff: &'static str,
) -> Keys {
    Keys {
        field,
        keys: [key(id3), key(vorbis), key(ape), key(mp4), key(riff)],
    }
}

/// The key of an MP4 item that has a name in place of four characters.
macro_rules! freeform {
    ($name:literal) => {
        concat!("----:com.apple.iTunes:", $name)
    };
}

// The standard fields follow MusicBrainz Picard's tag mapping:
// https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html
//
// Where that table has no entry, the key is the one Picard's format code still writes: the
// upper-case internal name in Vorbis comments (ORIGINALARTIST, ORIGINALALBUM) and the
// title-case one in APE (Originalalbum, Originaldate). The release date and the recording date
// have the keys under which Picard keeps them when a script sets them.
//
// What Picard has no place for is where Yate or Mp3tag keeps it, such as the original artist in
// MP4, or else under the field's own name:
// https://2manyrobots.com/YateResources/InAppHelp/TagMappingTable.html
// https://docs.mp3tag.de/mapping-table/
//
// Picard stores who encoded an MP4 file in `©too`, where most programs name the software, so the
// person is in `©enc` here as in Mp3tag.
//
// ID3 differs between versions in two places. ID3v2.3 stores the original date as the year
// in TORY, and Picard leaves TMOO, TSST and TDRL out of ID3v2.3, which has none of them. The
// editor writes those three, like the sort frames, wherever its own writer saves the tag.
#[rustfmt::skip]
const KEYS: &[Keys] = &[
    row(Title,               "TIT2",             "TITLE",              "Title",           "©nam", "INAM"),
    row(Artist,              "TPE1",             "ARTIST",             "Artist",          "©ART", "IART"),
    row(Album,               "TALB",             "ALBUM",              "Album",           "©alb", "IPRD"),
    row(AlbumArtist,         "TPE2",             "ALBUMARTIST",        "Album Artist",    "aART", ""),
    row(TrackNumber,         "TRCK",             "TRACKNUMBER",        "Track",           "trkn", "ITRK"),
    row(TrackTotal,          "TRCK",             "TRACKTOTAL",         "Track",           "trkn", ""),
    row(DiscNumber,          "TPOS",             "DISCNUMBER",         "Disc",            "disk", ""),
    row(DiscTotal,           "TPOS",             "DISCTOTAL",          "Disc",            "disk", ""),
    row(Date,                "TDRC",             "DATE",               "Year",            "©day", "ICRD"),
    row(Genre,               "TCON",             "GENRE",              "Genre",           "©gen", "IGNR"),
    row(Composer,            "TCOM",             "COMPOSER",           "Composer",        "©wrt", "IMUS"),
    row(Comment,             "COMM",             "COMMENT",            "Comment",         "©cmt", "ICMT"),
    row(TitleSort,           "TSOT",             "TITLESORT",          "Titlesort",       "sonm", ""),
    row(ArtistSort,          "TSOP",             "ARTISTSORT",         "Artistsort",      "soar", ""),
    row(AlbumSort,           "TSOA",             "ALBUMSORT",          "Albumsort",       "soal", ""),
    row(AlbumArtistSort,     "TSO2",             "ALBUMARTISTSORT",    "Albumartistsort", "soaa", ""),
    row(ComposerSort,        "TSOC",             "COMPOSERSORT",       "Composersort",    "soco", ""),
    row(OriginalArtist,      "TOPE",             "ORIGINALARTIST",     "Original Artist", freeform!("ORIGINAL ARTIST"), ""),
    row(OriginalLyricist,    "TOLY",             "ORIGINAL LYRICIST",  "Original Lyricist", freeform!("ORIGINAL LYRICIST"), ""),
    row(OriginalAlbum,       "TOAL",             "ORIGINALALBUM",      "Originalalbum",   freeform!("ORIGINAL ALBUM"), ""),
    row(OriginalDate,        "TDOR",             "ORIGINALDATE",       "Originaldate",    freeform!("ORIGINALDATE"), ""),
    row(ReleaseDate,         "TDRL",             "RELEASEDATE",        "Releasedate",     freeform!("RELEASEDATE"), ""),
    row(RecordingDate,       "TXXX:RECORDINGDATE", "RECORDINGDATE",      "Recordingdate",   freeform!("RECORDINGDATE"), ""),
    row(Conductor,           "TPE3",             "CONDUCTOR",          "Conductor",       freeform!("CONDUCTOR"), ""),
    row(Performer,           "TXXX:PERFORMER",   "PERFORMER",          "Performer",       freeform!("PERFORMER"), ""),
    row(Ensemble,            "TXXX:ENSEMBLE",    "ENSEMBLE",           "Ensemble",        freeform!("ENSEMBLE"), ""),
    row(Lyricist,            "TEXT",             "LYRICIST",           "Lyricist",        freeform!("LYRICIST"), ""),
    row(Writer,              "TXXX:Writer",      "WRITER",             "Writer",          freeform!("WRITER"), "IWRI"),
    row(Arranger,            "TIPL:arranger",    "ARRANGER",           "Arranger",        freeform!("ARRANGER"), ""),
    row(Remixer,             "TPE4",             "REMIXER",            "MixArtist",       freeform!("REMIXER"), ""),
    row(DjMixer,             "TIPL:DJ-mix",      "DJMIXER",            "Djmixer",         freeform!("DJMIXER"), ""),
    row(Mixer,               "TIPL:mix",         "MIXER",              "Mixer",           freeform!("MIXER"), ""),
    row(Engineer,            "TIPL:engineer",    "ENGINEER",           "Engineer",        freeform!("ENGINEER"), "IENG"),
    row(Producer,            "TIPL:producer",    "PRODUCER",           "Producer",        freeform!("PRODUCER"), "IPRO"),
    row(Label,               "TPUB",             "LABEL",              "Label",           freeform!("LABEL"), ""),
    row(LabelCode,           "TXXX:LABELCODE",   "LABELCODE",          "LC",              freeform!("LABELCODE"), ""),
    row(CatalogNumber,       "TXXX:CATALOGNUMBER", "CATALOGNUMBER",      "CatalogNumber",   freeform!("CATALOGNUMBER"), ""),
    row(Barcode,             "TXXX:BARCODE",     "BARCODE",            "Barcode",         freeform!("BARCODE"), ""),
    row(Medium,              "TMED",             "MEDIA",              "Media",           freeform!("MEDIA"), "IMED"),
    row(ReleaseType,         "TXXX:MusicBrainz Album Type", "RELEASETYPE",        "MUSICBRAINZ_ALBUMTYPE", freeform!("MusicBrainz Album Type"), ""),
    row(ReleaseStatus,       "TXXX:MusicBrainz Album Status", "RELEASESTATUS",      "MUSICBRAINZ_ALBUMSTATUS", freeform!("MusicBrainz Album Status"), ""),
    row(ReleaseCountry,      "TXXX:MusicBrainz Album Release Country", "RELEASECOUNTRY",     "Releasecountry",  freeform!("MusicBrainz Album Release Country"), ""),
    row(Compilation,         "TCMP",             "COMPILATION",        "Compilation",     "cpil", ""),
    row(Isrc,                "TSRC",             "ISRC",               "ISRC",            freeform!("ISRC"), ""),
    row(Bpm,                 "TBPM",             "BPM",                "BPM",             "tmpo", ""),
    row(Key,                 "TKEY",             "KEY",                "Key",             freeform!("initialkey"), ""),
    row(Mood,                "TMOO",             "MOOD",               "Mood",            freeform!("MOOD"), ""),
    row(Language,            "TLAN",             "LANGUAGE",           "Language",        freeform!("LANGUAGE"), "ILNG"),
    row(Grouping,            "TIT1",             "GROUPING",           "Grouping",        "©grp", ""),
    row(Work,                "TXXX:WORK",        "WORK",               "Work",            "©wrk", ""),
    row(MovementName,        "MVNM",             "MOVEMENTNAME",       "MOVEMENTNAME",    "©mvn", ""),
    row(MovementNumber,      "MVIN",             "MOVEMENT",           "MOVEMENT",        "©mvi", ""),
    row(MovementTotal,       "MVIN",             "MOVEMENTTOTAL",      "MOVEMENTTOTAL",   "©mvc", ""),
    row(Subtitle,            "TIT3",             "SUBTITLE",           "Subtitle",        freeform!("SUBTITLE"), ""),
    row(Version,             "TXXX:VERSION",     "VERSION",            "Version",         freeform!("VERSION"), ""),
    row(DiscSubtitle,        "TSST",             "DISCSUBTITLE",       "DiscSubtitle",    freeform!("DISCSUBTITLE"), ""),
    row(Description,         "TXXX:DESCRIPTION", "DESCRIPTION",        "Description",     "desc", ""),
    row(Keywords,            "TXXX:KEYWORDS",    "KEYWORDS",           "Keywords",        freeform!("KEYWORDS"), "IKEY"),
    row(RecordingLocation,   "TXXX:RECORDINGLOCATION", "LOCATION",           "Record Location", freeform!("RECORDINGLOCATION"), ""),
    row(Copyright,           "TCOP",             "COPYRIGHT",          "Copyright",       "cprt", "ICOP"),
    row(RecordingCopyright,  "TPRO",             "PRODUCED_NOTICE",    "Publicationright", "©phg", ""),
    row(License,             "TXXX:LICENSE",     "LICENSE",            "License",         freeform!("LICENSE"), ""),
    row(Website,             "WOAR",             "WEBSITE",            "Weblink",         freeform!("URL_OFFICIAL_ARTIST_SITE"), ""),
    row(Contact,             "TXXX:CONTACT",     "CONTACT",            "Contact",         freeform!("CONTACT"), ""),
    row(EncodedBy,           "TENC",             "ENCODEDBY",          "EncodedBy",       "©enc", "IENC"),
    row(Encoder,             "TSSE",             "ENCODERSETTINGS",    "EncoderSettings", "©too", "ISFT"),
    row(OriginalFileName,    "TOFN",             "ORIGINALFILENAME",   "Originalfilename", freeform!("ORIGINAL FILENAME"), ""),
    row(FileOwner,           "TOWN",             "OWNER",              "Owner",           "ownr", ""),
    row(RadioStation,        "TRSN",             "RADIO_STATION",      "Radio Station",   freeform!("RADIO_STATION"), ""),
    row(ArtistSplit,         "TXXX:MO_ARTIST",   "MO_ARTIST",          "MO_ARTIST",       freeform!("MO_ARTIST"), ""),
    row(AlbumArtistSplit,    "TXXX:MO_ALBUMARTIST", "MO_ALBUMARTIST",     "MO_ALBUMARTIST",  freeform!("MO_ALBUMARTIST"), ""),
    row(ArtistSortSplit,     "TXXX:MO_ARTISTSORT", "MO_ARTISTSORT",      "MO_ARTISTSORT",   freeform!("MO_ARTISTSORT"), ""),
    row(AlbumArtistSortSplit, "TXXX:MO_ALBUMARTISTSORT", "MO_ALBUMARTISTSORT", "MO_ALBUMARTISTSORT", freeform!("MO_ALBUMARTISTSORT"), ""),
    row(ArtistNames,         "TXXX:ARTISTS",     "ARTISTS",            "Artists",         freeform!("ARTISTS"), ""),
    row(AlbumArtistNames,    "TXXX:ALBUMARTISTS", "ALBUMARTISTS",       "ALBUMARTISTS",    freeform!("ALBUMARTISTS"), ""),
];

/// The built-in key that edits of a field write in a format, which no other field reads. A custom
/// tag has none.
pub(super) fn own_key(field: Field, location: Location) -> Option<&'static str> {
    let row = KEYS.iter().find(|row| row.field == field)?;
    row.keys[location as usize]
}

/// The built-in keys of a field in a format: its own, then its [`other_keys`]. A custom tag has
/// none.
///
/// An edit changes another key only where it has the same value as the field. With a different one
/// it is about something else. The totals of tracks and discs always go under both of theirs in
/// Vorbis comments. One program's own layout of names is only read.
pub(super) fn built_in<'a>(
    field: Field,
    location: Location,
) -> impl Iterator<Item = (&'a str, Use)> {
    let own = own_key(field, location);
    let others = if location == Location::Vorbis && pair(Some(location), field).is_some() {
        Use::Write
    } else {
        Use::Update
    };
    let others = other_keys(location, field).iter().map(move |&key| {
        let usage = if FOREIGN.contains(&key) {
            Use::Read
        } else {
            others
        };
        (key, usage)
    });
    own.map(|own| (own, Use::Write)).into_iter().chain(others)
}

/// The keys of a field in a format, in the order they are tried: the ones the user chose, or
/// else the built-in ones. A tag that was given one of a field's [`other_keys`] has it to itself.
pub(super) fn keys(
    field: Field,
    location: Option<Location>,
    custom: &Custom,
) -> impl Iterator<Item = (&str, Use)> {
    let keys = location.map(|location| (location, custom.chosen(field, location)));
    let chosen = keys.and_then(|(_, chosen)| chosen).unwrap_or_default();
    let built_in = keys
        .filter(|(_, chosen)| chosen.is_none())
        .into_iter()
        .flat_map(move |(location, _)| {
            let own = own_key(field, location);
            let keys = built_in(field, location);
            keys.filter(move |(key, _)| Some(*key) == own || !custom.claimed(location, key))
        });
    built_in.chain(chosen.iter().map(|key| (&*key.name, key.usage)))
}

/// Why the keys of a field cannot be chosen in a format, if so: it stores a number and its total
/// as one item.
#[must_use]
pub fn combined(field: Field, location: Location) -> Option<&'static str> {
    let combined = matches!(location, Location::Id3 | Location::Ape | Location::Mp4);
    (combined && pair(Some(location), field).is_some())
        .then_some("This format stores a number and its total together, always in the same field.")
}

/// Whether two native keys name the same item of a tag.
pub(super) fn same_key(location: Location, a: &str, b: &str) -> bool {
    match location {
        // User text and freeform items can differ in case alone.
        Location::Id3 | Location::Mp4 => a == b,
        Location::Vorbis | Location::Ape | Location::Riff => a.eq_ignore_ascii_case(b),
    }
}

/// The AIFF text chunk that stores a field.
fn aiff_chunk(field: Field) -> Option<&'static str> {
    match field {
        Title => Some("NAME"),
        Artist => Some("AUTH"),
        Comment => Some("ANNO"),
        Copyright => Some("(c) "),
        _ => None,
    }
}

/// The [`other_keys`] where a program keeps names with the text between them in a layout of its own.
const FOREIGN: [&str; 5] = [
    "TXXX:#Helium Multiple Artists",
    "H2_MULTIPLE_ARTISTS",
    "H2_MultipleArtists",
    "muar",
    "MART",
];

/// Keys under which other programs store a field, the preferred ones first. A field without a
/// value under its own key shows the first of these that has one.
///
/// The Vorbis comment specification names `ORGANIZATION` for the record label. The other ones in
/// ID3 are user text for which the own key is a frame that the program did not use, such as a
/// release date in ID3v2.3. Most of the rest are from Mp3tag, Yate, Kid3 and Helium Music Manager.
#[rustfmt::skip]
const fn other_keys(location: Location, field: Field) -> &'static [&'static str] {
    match location {
        Location::Id3 => other_id3_keys(field),
        Location::Vorbis => other_vorbis_keys(field),
        Location::Ape => match field {
            AlbumArtist => &["ALBUMARTIST", "ALBUM_ARTIST"],
            OriginalArtist => &["OriginalArtist"],
            OriginalLyricist => &["OriginalLyricist"],
            OriginalAlbum => &["Original Album"],
            OriginalDate => &["OriginalYear"],
            ReleaseDate => &["ReleaseYear"],
            RecordingDate => &["Record Date"],
            Remixer => &["Remixer"],
            DjMixer => &["DJ Mixer"],
            Label => &["Publisher"],
            LabelCode => &["LABELCODE"],
            CatalogNumber => &["Catalog"],
            Barcode => &["EAN/UPC"],
            ReleaseType => &["ReleaseType"],
            ReleaseStatus => &["ReleaseStatus"],
            Key => &["InitialKey"],
            RecordingLocation => &["RecordingLocation"],
            OriginalFileName => &["Original Filename"],
            ArtistNames => &["H2_MULTIPLE_ARTISTS", "H2_MultipleArtists"],
            AlbumArtistNames => &["ALBUM_ARTISTS", "ALBUM ARTISTS"],
            _ => &[],
        },
        Location::Mp4 => match field {
            OriginalArtist => &[freeform!("ORIGINALARTIST"), "©ope"],
            OriginalLyricist => &[freeform!("ORIGINALLYRICIST")],
            OriginalAlbum => &[freeform!("ORIGINALALBUM")],
            OriginalDate => &[freeform!("ORIGINAL YEAR"), freeform!("ORIGINALYEAR")],
            Conductor => &["©con"],
            Performer => &["©prf"],
            Arranger => &["©arg"],
            Engineer => &["©sne"],
            Producer => &["©prd"],
            Key => &[freeform!("KEY")],
            Work => &[freeform!("WORK")],
            Website => &[freeform!("WEBSITE")],
            ArtistNames => &["muar"],
            AlbumArtistNames => &[freeform!("ALBUM_ARTISTS"), freeform!("ALBUM ARTISTS")],
            _ => &[],
        },
        Location::Riff => match field {
            AlbumArtist => &["IAAR"],
            TrackNumber => &["IPRT"],
            ArtistNames => &["MART"],
            _ => &[],
        },
    }
}

#[rustfmt::skip]
const fn other_id3_keys(field: Field) -> &'static [&'static str] {
    match field {
        AlbumArtist => &["TXXX:ALBUM ARTIST", "TXXX:ALBUMARTIST", "TXXX:AlbumArtist"],
        AlbumArtistSort => &["TXXX:ALBUMARTISTSORT", "TXXX:#Helium Album Artist Sort Order"],
        ComposerSort => &["TXXX:COMPOSERSORT"],
        ReleaseDate => &["TXXX:RELEASEDATE", "TXXX:RELEASEYEAR"],
        Performer => &["TXXX:Performer"],
        Writer => &["TXXX:WRITER"],
        Arranger => &["TXXX:ARRANGER"],
        DjMixer => &["TXXX:DJMIXER"],
        Mixer => &["TXXX:MIXER"],
        Engineer => &["TXXX:ENGINEER"],
        Producer => &["TXXX:PRODUCER"],
        ReleaseType => &["TXXX:RELEASETYPE"],
        ReleaseStatus => &["TXXX:RELEASESTATUS"],
        ReleaseCountry => &["TXXX:RELEASECOUNTRY"],
        Mood => &["TXXX:MOOD", "TXXX:mood"],
        Grouping => &["GRP1"],
        Work => &["TXXX:Work"],
        ArtistNames => &["TXXX:Artists", "TXXX:#Helium Multiple Artists"],
        AlbumArtistNames => &["TXXX:ALBUM_ARTISTS", "TXXX:ALBUM ARTISTS"],
        _ => &[],
    }
}

#[rustfmt::skip]
const fn other_vorbis_keys(field: Field) -> &'static [&'static str] {
    match field {
        AlbumArtist => &["ALBUM ARTIST", "ALBUM_ARTIST"],
        TrackTotal => &["TOTALTRACKS"],
        DiscTotal => &["TOTALDISCS"],
        Date => &["YEAR"],
        TitleSort => &["TITLESORTORDER"],
        ArtistSort => &["ARTISTSORTORDER"],
        AlbumSort => &["ALBUMSORTORDER"],
        AlbumArtistSort => &["ALBUMARTISTSORTORDER"],
        ComposerSort => &["COMPOSERSORTORDER"],
        OriginalArtist => &["ORIGINAL ARTIST"],
        OriginalLyricist => &["ORIGINALLYRICIST"],
        OriginalAlbum => &["ORIGINAL ALBUM"],
        OriginalDate => &["ORIGINALYEAR"],
        ReleaseDate => &["RELEASEYEAR"],
        Remixer => &["MIXARTIST"],
        Label => &["PUBLISHER", "ORGANIZATION"],
        LabelCode => &["LABEL_CODE"],
        CatalogNumber => &["LABELNO", "CATALOG NUMBER"],
        Barcode => &["UPC"],
        ReleaseType => &["MUSICBRAINZ_ALBUMTYPE"],
        ReleaseStatus => &["MUSICBRAINZ_ALBUMSTATUS"],
        Key => &["INITIALKEY"],
        DiscSubtitle => &["SETSUBTITLE"],
        RecordingLocation => &["RECORDINGLOCATION"],
        EncodedBy => &["ENCODED-BY", "ENCODED_BY", "ENCODED BY"],
        Encoder => &["ENCODER"],
        OriginalFileName => &["ORIGINAL FILENAME"],
        ArtistNames => &["H2_MULTIPLE_ARTISTS"],
        AlbumArtistNames => &["ALBUM_ARTISTS", "ALBUM ARTISTS"],
        _ => &[],
    }
}

fn single(field: Field, values: &[String]) -> Result<Option<&str>> {
    match values {
        [] => Ok(None),
        [value] => Ok(Some(value)),
        _ => Err(Error::invalid(field, "Expected at most one value")),
    }
}

/// The numbers with their totals, which some formats keep in one item.
const PAIRS: &[(Field, Field)] = &[
    (TrackNumber, TrackTotal),
    (DiscNumber, DiscTotal),
    (MovementNumber, MovementTotal),
];

/// The numbers with their totals that belong together in a format. Only ID3 has a frame for both
/// numbers of a movement, and the other formats have a field for each.
pub(super) fn pairs(location: Option<Location>) -> &'static [(Field, Field)] {
    match location {
        Some(Location::Id3) => PAIRS,
        _ => &PAIRS[..2],
    }
}

/// The number and the total of which a field is one, if they belong together in a format.
pub(super) fn pair(location: Option<Location>, field: Field) -> Option<(Field, Field)> {
    let mut pairs = pairs(location).iter().copied();
    pairs.find(|(number, total)| [*number, *total].contains(&field))
}

/// A key that an edit writes, with all it gets. No values remove it.
#[derive(Debug)]
pub(super) struct Write {
    pub(super) field: Field,
    pub(super) key: String,
    pub(super) values: Vec<String>,
}

/// Everything that an edit writes to a tag with these items. An edit of a number or a total can
/// write the other one too, where an item has both.
pub(super) fn writes(
    tag: TagKind,
    items: &Items,
    changes: &Fields,
    custom: &Custom,
) -> Result<Vec<Write>> {
    let mut edits = changes.clone();
    let mut writes = Vec::new();
    for &(number, total) in pairs(tag.location()) {
        if !changes.contains_key(&number) && !changes.contains_key(&total) {
            continue;
        }
        if tag.id3() || tag == TagKind::Ape {
            edits.insert(
                number,
                combine(tag, items, changes, (number, total), custom)?,
            );
            edits.remove(&total);
        } else if tag == TagKind::Vorbis {
            writes.extend(other_half(items, &mut edits, (number, total), custom));
        }
    }
    for (field, values) in edits {
        // A cleared number can leave a text with its total, which is no reason to keep another one.
        let asked = changes.get(&field).unwrap_or(&values);
        let keys = written(tag, items, field, asked, custom);
        if keys.is_empty() {
            // The tag has no place for it, or it is a custom tag that no longer exists.
            return Err(Error::UnsupportedField(field));
        }
        writes.extend(keys.into_iter().map(|key| Write {
            field,
            key: key.to_owned(),
            values: values.clone(),
        }));
    }
    Ok(writes)
}

/// A number with its total as the text of one item, after the changes to either.
fn combine(
    tag: TagKind,
    items: &Items,
    changes: &Fields,
    (number, total): (Field, Field),
    custom: &Custom,
) -> Result<Vec<String>> {
    let get = |field| {
        let current = || owned(&field_values(tag, items, field, custom));
        let values = changes.get(&field).cloned().unwrap_or_else(current);
        single(field, &values).map(|value| value.map(str::to_owned))
    };
    match (get(number)?, get(total)?) {
        (None, None) => Ok(Vec::new()),
        (Some(n), t) if !n.contains('/') && !t.as_ref().is_some_and(|t| t.contains('/')) => {
            Ok(vec![t.map_or_else(|| n.clone(), |t| format!("{n}/{t}"))])
        }
        _ => Err(Error::invalid(
            if changes.contains_key(&number) {
                number
            } else {
                total
            },
            "Supply a number with a total and omit slashes",
        )),
    }
}

/// What an edit of only a number or only its total writes for the other one in Vorbis comments,
/// where a number's field can have both, such as `3/12`. Fields with one of them stay.
fn other_half(
    items: &Items,
    edits: &mut Fields,
    (number, total): (Field, Field),
    custom: &Custom,
) -> Vec<Write> {
    let tag = TagKind::Vorbis;
    let totals = owned(&field_values(tag, items, total, custom));
    if !edits.contains_key(&total) {
        // The total goes with the number's old text, unless it has a field of its own.
        if totals.is_empty() || !first_stored(tag, items, total, custom).is_empty() {
            return Vec::new();
        }
        let keys = written(tag, items, total, &totals, custom);
        if keys.is_empty()
            && let Some(numbers) = edits.get_mut(&number)
        {
            // There is no other place for it.
            *numbers = whole(numbers, &totals);
        }
        return keys
            .into_iter()
            .map(|key| Write {
                field: total,
                key: key.to_owned(),
                values: totals.clone(),
            })
            .collect();
    }
    if edits.contains_key(&number) {
        return Vec::new();
    }
    // Each number stays without the previous total.
    let cleared = edits[&total].is_empty();
    let numbers = by_key(tag, items, number, custom).filter(|(_, usage, values)| {
        let same = || halves(values, true) == totals;
        let stale = *usage == Use::Write || *usage == Use::Update && (cleared || same());
        stale && values.iter().any(|text| text.contains('/'))
    });
    numbers
        .map(|(key, _, values)| Write {
            field: number,
            key: key.to_owned(),
            values: owned(&halves(&values, false)),
        })
        .collect()
}

/// The numbers in texts such as `3/12`, or the totals. Empty ones are left out.
pub(super) fn halves<'a>(values: &[&'a str], total: bool) -> Vec<&'a str> {
    let half = |text: &&'a str| {
        let (number, rest) = text.split_once('/').unwrap_or((text, ""));
        if total { rest } else { number }
    };
    let halves = values.iter().map(half);
    halves.filter(|half| !half.is_empty()).collect()
}

/// Numbers with their totals as texts such as `3/12`. Either can be missing.
fn whole(numbers: &[String], totals: &[String]) -> Vec<String> {
    let mut texts = numbers.to_vec();
    texts.resize(numbers.len().max(totals.len()), String::new());
    for (text, total) in texts.iter_mut().zip(totals) {
        text.push('/');
        text.push_str(total);
    }
    texts
}

impl Native {
    pub(super) fn kind(&self) -> TagKind {
        match self {
            Self::Id3(tag) => match tag.original_version() {
                Id3v2Version::V2 => TagKind::Id3v22,
                Id3v2Version::V3 => TagKind::Id3v23,
                Id3v2Version::V4 => TagKind::Id3v24,
            },
            Self::Riff(_) => TagKind::Riff,
            Self::Aiff(_) => TagKind::Aiff,
            Self::Vorbis(_) => TagKind::Vorbis,
            Self::Ape(_) => TagKind::Ape,
            Self::Mp4(_) => TagKind::Mp4,
            Self::Id3v1(_) => TagKind::Id3v1,
        }
    }

    /// An empty tag of a kind that a file can have beside the selected one.
    pub(super) fn empty(kind: TagKind) -> Self {
        match kind {
            TagKind::Id3v22 | TagKind::Id3v23 | TagKind::Id3v24 => Self::Id3(Id3v2Tag::default()),
            TagKind::Vorbis => Self::Vorbis(VorbisComments::default()),
            TagKind::Mp4 => Self::Mp4(Ilst::default()),
            TagKind::Ape => Self::Ape(ApeTag::default()),
            TagKind::Riff => Self::Riff(RiffInfoList::default()),
            TagKind::Aiff => Self::Aiff(AiffTextChunks::default()),
            TagKind::Id3v1 => Self::Id3v1(id3v1::Tag::new()),
        }
    }

    pub(super) fn save(&self, path: &Path, format: FileType) -> Result<()> {
        let options = WriteOptions::new()
            .implicit_truncation(false)
            .lossy_text_encoding(false);
        match self {
            Self::Id3(_) => {
                let items = self.items();
                let edits = items
                    .iter()
                    .map(|(key, values)| (key.to_owned(), values.join("\0")))
                    .collect();
                id3::save(path, format, &edits, self.id3_version())?;
            }
            Self::Vorbis(tag) => tag.save_to_path(path, options)?,
            Self::Mp4(tag) => tag.save_to_path(path, options)?,
            Self::Ape(tag) => {
                let mut file = File::options().read(true).write(true).open(path)?;
                tag.save_to_format(&mut file, format, options)?;
            }
            Self::Riff(tag) => tag.save_to_path(path, options)?,
            Self::Aiff(tag) => tag.save_to_path(path, options)?,
            Self::Id3v1(tag) => tag.save(path)?,
        }
        Ok(())
    }

    pub(super) fn id3_version(&self) -> id3::Version {
        if self.kind() == TagKind::Id3v23 {
            id3::Version::V3
        } else {
            id3::Version::V4
        }
    }

    /// The text now under each of the `replaced` keys of an `ID3v2` tag.
    pub(super) fn id3_edits(&self, replaced: Vec<String>) -> Option<id3::Edits> {
        self.kind().id3().then(|| {
            let items = self.items();
            replaced
                .into_iter()
                .map(|id| {
                    // Only the first plain comment is the field. An edit leaves no other.
                    let mut values = items.get(&id);
                    if id == "COMM" {
                        values.truncate(1);
                    }
                    let text = values.join("\0");
                    (id, text)
                })
                .collect()
        })
    }

    /// Every text item of the tag by its native key.
    pub(super) fn items(&self) -> Items {
        match self {
            Self::Id3(tag) => id3_items(tag),
            Self::Vorbis(tag) => tag
                .items()
                .map(|(key, value)| (key.to_ascii_uppercase(), value))
                .collect(),
            Self::Ape(tag) => {
                let values = tag.into_iter().flat_map(|item| {
                    let values = item.text_values().into_iter().flatten();
                    values.map(|value| (item.key(), value))
                });
                values.collect()
            }
            Self::Mp4(tag) => {
                let mut items = Vec::new();
                let number = |n: Option<u32>| n.filter(|n| *n != 0).map(|n| n.to_string());
                for (key, n, total) in [
                    ("trkn", tag.track(), tag.track_total()),
                    ("disk", tag.disk(), tag.disk_total()),
                ] {
                    let (n, total) = (number(n), number(total));
                    if n.is_some() || total.is_some() {
                        let (n, total) = (n.unwrap_or_default(), total.unwrap_or_default());
                        items.push((key.to_owned(), format!("{n}/{total}")));
                    }
                }
                for atom in tag {
                    let key = mp4_key(atom.ident());
                    let texts = atom.data().filter_map(|data| mp4_text(&key, data));
                    items.extend(texts.map(|text| (key.clone(), text)));
                }
                items.into_iter().collect()
            }
            Self::Riff(tag) => tag.into_iter().map(|(key, value)| (key, value)).collect(),
            Self::Aiff(tag) => {
                let single = [
                    ("NAME", &tag.name),
                    ("AUTH", &tag.author),
                    ("(c) ", &tag.copyright),
                ];
                let single = single.into_iter();
                let notes = tag.annotations.iter().flatten();
                let comments = tag.comments.iter().flatten();
                single
                    .filter_map(|(key, value)| Some((key, value.as_ref()?)))
                    .chain(notes.map(|text| ("ANNO", text)))
                    .chain(comments.map(|comment| ("COMT", &comment.text)))
                    .collect()
            }
            Self::Id3v1(tag) => tag.items(),
        }
    }

    /// Every item of the tag by its native key, with [`DATA`] in place of what is not text. That is
    /// also there when the pictures were not read.
    pub(super) fn all_items(&self) -> Items {
        let Self::Ape(tag) = self else {
            return self.items();
        };
        let items = tag.into_iter().flat_map(|item| {
            let texts = item.text_values().into_iter().flatten();
            let data = matches!(item.value(), ItemValue::Binary(_)).then_some(DATA);
            texts.chain(data).map(|value| (item.key(), value))
        });
        let skipped = tag.skipped_pictures.iter();
        items
            .chain(skipped.map(|key| (key.as_str(), DATA)))
            .collect()
    }

    /// Take the tag out of a file, unless something would be lost that the user does not know of.
    pub(super) fn remove(&self, path: &Path, format: FileType) -> Result<()> {
        match self {
            Self::Ape(tag) if tag.read_only || tag.into_iter().any(|item| item.read_only) => {
                Err(Error::NotRemoved(TagKind::Ape, "it is marked as read-only"))
            }
            Self::Id3(_) => id3::remove(path, format),
            Self::Id3v1(_) => id3v1::Tag::remove(path),
            // Writing it without any items removes it, after the same checks as any other save.
            _ => Self::empty(self.kind()).save(path, format),
        }
    }

    /// Replace the values of the changed fields and return the native keys that were written.
    pub(super) fn apply(&mut self, changes: &Fields, custom: &Custom) -> Result<Vec<String>> {
        for (&field, values) in changes {
            for value in values {
                if let Some(refusal) = self.kind().refusal(field, value, custom) {
                    return Err(Error::invalid(field, refusal.reason()));
                }
            }
        }
        let writes = writes(self.kind(), &self.items(), changes, custom)?;
        self.write(&writes)?;
        Ok(writes.into_iter().map(|write| write.key).collect())
    }

    pub(super) fn write(&mut self, writes: &[Write]) -> Result<()> {
        for Write { field, key, values } in writes {
            self.replace(*field, key, values)?;
        }
        Ok(())
    }

    fn replace(&mut self, field: Field, key: &str, values: &[String]) -> Result<()> {
        match self {
            Self::Id3(tag) => replace_id3(tag, field, key, values)?,
            Self::Vorbis(tag) => {
                // Removal matches exact spelling, unlike lookup.
                let spellings: std::collections::BTreeSet<_> = tag
                    .items()
                    .filter(|(stored, _)| stored.eq_ignore_ascii_case(key))
                    .map(|(stored, _)| stored.to_owned())
                    .collect();
                for spelling in spellings {
                    drop(tag.remove(&spelling));
                }
                for value in values {
                    tag.push(key.into(), value.clone());
                }
            }
            Self::Ape(tag) => {
                if tag.read_only || tag.get(key).is_some_and(|item| item.read_only) {
                    return Err(Error::invalid(field, "Read-only APE metadata"));
                }
                // A text value must not replace a picture or other data under the same key.
                if tag
                    .get(key)
                    .is_some_and(|item| !matches!(item.value(), ItemValue::Text(_)))
                {
                    return Err(Error::invalid(field, "This APE item does not hold text"));
                }
                tag.remove(key);
                if !values.is_empty() {
                    tag.insert(
                        ApeItem::new(key.into(), ItemValue::Text(values.join("\0")))
                            .map_err(|_| Error::invalid(field, "Invalid APE item"))?,
                    );
                }
            }
            Self::Mp4(tag) => replace_mp4(tag, field, key, values)?,
            Self::Riff(tag) => {
                let value = single(field, values)?;
                // The field shows one spelling of the key. Lofty replaces any spelling, so
                // an edit would remove values of another that the field does not show.
                let mut spellings = (&*tag)
                    .into_iter()
                    .map(|(stored, _)| stored)
                    .filter(|stored| stored.eq_ignore_ascii_case(key));
                if let Some(first) = spellings.next()
                    && spellings.any(|other| other != first)
                {
                    return Err(Error::invalid(
                        field,
                        "This RIFF INFO list has the key in several spellings",
                    ));
                }
                // Each call removes one item.
                while tag.remove(key).is_some() {}
                if let Some(value) = value {
                    tag.insert(key.into(), value.into());
                }
            }
            Self::Aiff(tag) => match field {
                Title => tag.name = single(field, values)?.map(String::from),
                Artist => tag.author = single(field, values)?.map(String::from),
                Copyright => tag.copyright = single(field, values)?.map(String::from),
                Comment => tag.annotations = (!values.is_empty()).then(|| values.to_vec()),
                _ => return Err(Error::UnsupportedField(field)),
            },
            Self::Id3v1(tag) => tag.set(key, single(field, values)?.unwrap_or_default()),
        }
        Ok(())
    }
}

/// The values of every standard field and custom tag that has any, derived from a tag's items.
#[must_use]
pub fn fields(tag: TagKind, items: &Items, custom: &Custom) -> Fields {
    let values = custom.fields();
    let values = values.map(|field| (field, owned(&field_values(tag, items, field, custom))));
    values.filter(|(_, values)| !values.is_empty()).collect()
}

/// The values of one field, derived from a tag's items: those of the first of its keys that has
/// any. A field the tag kind does not store, or a custom tag that is not defined, has none.
#[must_use]
pub fn field_values<'a>(
    tag: TagKind,
    items: &'a Items,
    field: Field,
    custom: &Custom,
) -> Vec<&'a str> {
    values_where(tag, items, field, custom, |_| true)
}

/// The values that a field still has once an edit has cleared it: those under a key that the app
/// only reads.
pub(super) fn left_in<'a>(
    tag: TagKind,
    items: &'a Items,
    field: Field,
    custom: &Custom,
) -> Vec<&'a str> {
    values_where(tag, items, field, custom, |usage| usage == Use::Read)
}

/// Whether a tag has a value for a field that an edit can take out.
pub(super) fn can_clear(tag: TagKind, items: &Items, field: Field, custom: &Custom) -> bool {
    !values_where(tag, items, field, custom, |usage| usage != Use::Read).is_empty()
}

/// The values of a field, as if it had only the keys with some uses.
fn values_where<'a>(
    tag: TagKind,
    items: &'a Items,
    field: Field,
    custom: &Custom,
    counts: fn(Use) -> bool,
) -> Vec<&'a str> {
    let first = |field, part: fn(Vec<&'a str>) -> Vec<&'a str>| {
        let stored = by_key(tag, items, field, custom);
        let stored = stored.filter(|(_, usage, _)| counts(*usage));
        let mut values = stored.map(|(_, _, values)| part(values));
        values.find(|values| !values.is_empty()).unwrap_or_default()
    };
    match pair(tag.location(), field) {
        Some((number, _)) if field == number && tag == TagKind::Vorbis => {
            first(number, |values| halves(&values, false))
        }
        Some((number, total)) if tag == TagKind::Vorbis => {
            let own = first(total, |values| values);
            if own.is_empty() {
                // A total in the number's field counts when the total's own field has none.
                return first(number, |values| halves(&values, true));
            }
            own
        }
        // One item holds both halves.
        Some((_, total))
            if tag
                .location()
                .is_some_and(|location| combined(field, location).is_some()) =>
        {
            let values = first(field, |values| values);
            halves(&values[..values.len().min(1)], field == total)
        }
        // Any other text under the key of a split says nothing.
        _ if field.is_split() => first(field, |values| match values[..] {
            [stored] if Split::new(stored).is_some() => values,
            _ => Vec::new(),
        }),
        _ => first(field, |values| values),
    }
}

/// What a tag holds under the first key of a field that has a value.
fn first_stored<'a>(tag: TagKind, items: &'a Items, field: Field, custom: &Custom) -> Vec<&'a str> {
    let mut found = by_key(tag, items, field, custom).map(|(_, _, values)| values);
    found.find(|values| !values.is_empty()).unwrap_or_default()
}

/// The keys of a field in the order they are tried, with the values a tag holds under each.
fn by_key<'a, 'c>(
    tag: TagKind,
    items: &'a Items,
    field: Field,
    custom: &'c Custom,
) -> impl Iterator<Item = (&'c str, Use, Vec<&'a str>)> {
    let keys = tag.keys(field, custom);
    keys.map(move |(key, usage)| (key, usage, stored_values(tag, items, field, key)))
}

/// What a tag holds under one of the keys of a field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Stored {
    /// The native key.
    pub key: String,
    /// Its values, without empty ones.
    pub values: Vec<String>,
}

/// What a tag holds under each of the keys of a field, in the order they are tried.
#[must_use]
pub fn stored(tag: TagKind, items: &Items, field: Field, custom: &Custom) -> Vec<Stored> {
    let keys = by_key(tag, items, field, custom).map(|(key, _, values)| Stored {
        key: key.to_owned(),
        values: owned(&values),
    });
    keys.collect()
}

/// Whether a new value for a field would replace values that differ from each other. That happens
/// where the field has several keys that every edit writes. A key with another use keeps a value
/// that is not the field's.
#[must_use]
pub fn conflict(tag: TagKind, items: &Items, field: Field, custom: &Custom) -> bool {
    if tag == TagKind::Vorbis
        && let Some(pair) = pair(tag.location(), field)
    {
        return pair_conflict(items, field, pair, custom);
    }
    let shown = first_stored(tag, items, field, custom);
    let mut stored = replaced(tag, items, field, custom);
    stored.any(|values| !values.is_empty() && values != shown)
}

/// The values under the keys of a field that every edit writes.
fn replaced<'a>(
    tag: TagKind,
    items: &'a Items,
    field: Field,
    custom: &Custom,
) -> impl Iterator<Item = Vec<&'a str>> {
    let stored = by_key(tag, items, field, custom);
    let stored = stored.filter(|(_, usage, _)| *usage == Use::Write);
    stored.map(|(_, _, values)| values)
}

/// The same for a number or its total in Vorbis comments. An edit of either also replaces the
/// totals that are in the number's fields, if only by leaving them out.
fn pair_conflict(
    items: &Items,
    field: Field,
    (number, total): (Field, Field),
    custom: &Custom,
) -> bool {
    let tag = TagKind::Vorbis;
    let stored = |field| replaced(tag, items, field, custom);
    let differs = |values: &[&str], half| {
        !values.is_empty() && values != field_values(tag, items, half, custom)
    };
    let halves_differ = |half| {
        let mut halves = stored(number).map(|values| halves(&values, half == total));
        halves.any(|values| differs(&values, half))
    };
    halves_differ(total)
        || if field == number {
            halves_differ(number)
        } else {
            stored(total).any(|values| differs(&values, total))
        }
}

/// Whether an item with this key belongs to a field.
fn belongs(tag: TagKind, field: Field, key: &str, custom: &Custom) -> bool {
    let same = |own: &str| match tag.location() {
        Some(location) => same_key(location, own, key),
        None => own == key,
    };
    let mut keys = tag.keys(field, custom);
    keys.any(|(own, _)| same(own) || tag.id3() && year_frame(own) == Some(key))
}

/// The fields that an item with this key belongs to. A number and its total can share one.
pub(super) fn owners(tag: TagKind, key: &str, custom: &Custom) -> impl Iterator<Item = Field> {
    let fields = custom.fields();
    fields.filter(move |&field| belongs(tag, field, key, custom))
}

/// The items of a tag that a field has no part in.
pub fn unrelated<'a>(
    tag: TagKind,
    items: &'a Items,
    field: Field,
    custom: &'a Custom,
) -> impl Iterator<Item = (&'a str, Vec<&'a str>)> {
    let items = items.iter();
    items.filter(move |(key, _)| !belongs(tag, field, key, custom))
}

/// The keys an edit of a field to `values` writes.
///
/// One to [update](Use::Update) is among them if it held the same value, which would otherwise
/// contradict the new one. With another value it is about something else and stays, unless the
/// field is cleared, as the field would show it next.
#[must_use]
pub fn written<'a>(
    tag: TagKind,
    items: &Items,
    field: Field,
    values: &[String],
    custom: &'a Custom,
) -> Vec<&'a str> {
    let shown = field_values(tag, items, field, custom);
    let pair = pair(tag.location(), field);
    let number = tag == TagKind::Vorbis && pair.is_some_and(|(number, _)| field == number);
    let same = |key| {
        let stored = stored_values(tag, items, field, key);
        values.is_empty() || stored == shown || number && halves(&stored, false) == shown
    };
    let keys = tag.keys(field, custom).filter(|(key, usage)| match usage {
        Use::Write => true,
        Use::Update => !under(tag, items, key).is_empty() && same(key),
        Use::Read => false,
    });
    keys.map(|(key, _)| key).collect()
}

/// What a tag holds under a native key, as it is stored.
fn under<'a>(tag: TagKind, items: &'a Items, key: &str) -> Vec<&'a str> {
    match tag {
        // Other programs also write RIFF INFO IDs in lower case, and an edit replaces any case.
        TagKind::Ape | TagKind::Riff => items.get_ignoring_case(key),
        _ => items.get(key),
    }
}

/// The values a tag holds under a key of a field, without the empty ones that some taggers write
/// for a blank field.
pub(super) fn stored_values<'a>(
    tag: TagKind,
    items: &'a Items,
    field: Field,
    key: &str,
) -> Vec<&'a str> {
    let mut values = under(tag, items, key);
    match tag {
        TagKind::Id3v22 | TagKind::Id3v23 | TagKind::Id3v24 => match key {
            "TDRC" | "TDOR" => {
                // Some ID3v2.4 tags still have the year frames from ID3v2.3.
                if values.is_empty()
                    && let Some(year) = year_frame(key)
                {
                    values = items.get(year);
                }
                values.truncate(1);
            }
            // Comments in further languages are not shown.
            "COMM" => values.truncate(1),
            GENRE => values.iter_mut().for_each(|text| *text = genre(text)),
            _ => {}
        },
        TagKind::Aiff if field != Comment => values.truncate(1),
        _ => {}
    }
    values.retain(|value| !value.is_empty());
    values
}

/// Copies of values.
pub(super) fn owned(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

/// The ID3v2.3 frame with the year of an ID3v2.4 date.
fn year_frame(key: &str) -> Option<&'static str> {
    match key {
        "TDRC" => Some("TYER"),
        "TDOR" => Some("TORY"),
        _ => None,
    }
}

/// Name a genre stored as an `ID3v1` number, such as `(17)` or `17`.
fn genre(text: &str) -> &str {
    let number = text
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix(')'))
        .unwrap_or(text);
    number
        .parse()
        .ok()
        .and_then(|id: usize| GENRES.get(id).copied())
        .unwrap_or(text)
}

fn id3_date(value: &str, v3: bool) -> std::result::Result<Timestamp, &'static str> {
    let reason = if v3 {
        "ID3v2.3 stores a date as YYYY or YYYY-MM-DD"
    } else {
        "ID3 stores a date as YYYY, YYYY-MM or YYYY-MM-DD"
    };
    let timestamp: Timestamp = value.parse().map_err(|_| reason)?;
    if !matches!(value.len(), 4 | 7 | 10)
        || timestamp.to_string() != value
        || timestamp.month.is_some_and(|m| !(1..=12).contains(&m))
        || timestamp.day.is_some_and(|d| !(1..=31).contains(&d))
        || (v3 && value.len() == 7)
    {
        return Err(reason);
    }
    Ok(timestamp)
}

/// The text frames of an ID3 tag. A comment, lyrics or link frame with a description has it in
/// its key, and a user text frame always does.
fn id3_items(tag: &Id3v2Tag) -> Items {
    let described = |id: &str, description: &str| {
        if description.is_empty() {
            id.to_owned()
        } else {
            format!("{id}:{description}")
        }
    };
    let mut items = Vec::<(String, Cow<'_, str>)>::new();
    for frame in tag {
        let id = frame.id_str();
        match frame {
            Frame::Text(text) => {
                let values = text.value.split('\0');
                items.extend(values.map(|value| (id.to_owned(), value.into())));
            }
            Frame::UserText(text) => {
                // A description is part of the key even when it is empty.
                let key = format!("{id}:{}", text.description);
                let values = text.content.split('\0');
                items.extend(values.map(|value| (key.clone(), value.into())));
            }
            // The musicians of `TMCL` are a list by instrument, which no field has.
            Frame::KeyValue(list) if id == "TIPL" => {
                let credits = list.key_value_pairs.iter();
                items.extend(credits.map(|(text, name)| {
                    let key = format!("{CREDIT}{}", role(text));
                    (key, (&**name).into())
                }));
            }
            Frame::Timestamp(time) => {
                items.push((id.to_owned(), time.timestamp.to_string().into()));
            }
            Frame::Comment(comment) => {
                let key = described(id, &comment.description);
                items.push((key, (&*comment.content).into()));
            }
            Frame::UnsynchronizedText(lyrics) => {
                let key = described(id, &lyrics.description);
                items.push((key, (&*lyrics.content).into()));
            }
            Frame::Url(link) => items.push((id.to_owned(), link.url().into())),
            Frame::UserUrl(link) => {
                let key = format!("{id}:{}", link.description);
                items.push((key, (&*link.content).into()));
            }
            _ => {}
        }
    }
    items.into_iter().collect()
}

/// Whether an ID3 frame holds a timestamp that the editor shows.
fn id3_timestamp(key: &str) -> bool {
    matches!(key, "TDRC" | "TDOR" | "TDRL")
}

/// Read a value as the timestamp of an ID3 frame, or return `None` for a frame with other
/// content.
fn id3_key_date(
    key: &str,
    value: &str,
    v3: bool,
) -> Option<std::result::Result<Timestamp, &'static str>> {
    match key {
        "TDRC" => Some(id3_date(value, v3)),
        "TDOR" => Some(original_date(value, v3)),
        // ID3v2.3 has no release date, so the frame keeps its ID3v2.4 form there.
        "TDRL" => Some(id3_date(value, false)),
        _ => None,
    }
}

/// `ID3v2.3` stores only the year of the original date.
fn original_date(value: &str, v3: bool) -> std::result::Result<Timestamp, &'static str> {
    let timestamp = id3_date(value, false)?;
    if v3 && value.len() != 4 {
        return Err("ID3v2.3 stores only the year of the original date");
    }
    Ok(timestamp)
}

fn replace_id3(tag: &mut Id3v2Tag, field: Field, key: &str, values: &[String]) -> Result<()> {
    let v3 = tag.original_version() == Id3v2Version::V3;
    if v3 && values.len() > 1 {
        return Err(Error::invalid(
            field,
            "Multiple values are ambiguous in ID3v2.3",
        ));
    }
    let description = key.strip_prefix("TXXX:");
    let credited = key.strip_prefix(CREDIT);
    let stores = |frame: &Frame<'_>| match (description, frame) {
        (Some(description), Frame::UserText(text)) => text.description == description,
        (Some(_), _) => false,
        (None, _) if credited.is_some() => frame.id_str() == "TIPL",
        (None, _) => frame.id_str() == key,
    };
    if (&*tag)
        .into_iter()
        .any(|frame| stores(frame) && frame.flags().read_only)
    {
        return Err(Error::invalid(field, "Read-only ID3 frame"));
    }
    let encoding = if v3 {
        TextEncoding::UTF16
    } else {
        TextEncoding::UTF8
    };
    if key == "COMM" {
        if tag.comments().count() > 1 {
            return Err(Error::invalid(
                field,
                "Ambiguous ID3 comments in multiple languages",
            ));
        }
        let language = tag
            .comments()
            .next()
            .map_or(*b"XXX", |frame| frame.language);
        tag.remove_comment();
        if let Some(value) = single(field, values)? {
            tag.insert(Frame::Comment(CommentFrame::new(
                encoding,
                language,
                "",
                value.to_owned(),
            )));
        }
        return Ok(());
    }
    if let Some(description) = description {
        while tag.remove_user_text(description).is_some() {}
        if !values.is_empty() {
            tag.insert(Frame::UserText(ExtendedTextFrame::new(
                encoding,
                description.to_owned(),
                values.join("\0"),
            )));
        }
        return Ok(());
    }
    if let Some(credited) = credited {
        credit(tag, credited, values, encoding);
        return Ok(());
    }
    let id = FrameId::Valid(key.to_owned().into());
    drop(tag.remove(&id));
    // The year frames of ID3v2.3 also turn up in ID3v2.4 tags.
    if let Some(year) = year_frame(key) {
        drop(tag.remove(&FrameId::Valid(year.into())));
    }
    if values.is_empty() {
        return Ok(());
    }
    let frame = if id3_timestamp(key) {
        let [value] = values else {
            return Err(Error::invalid(field, "Supply one date"));
        };
        let timestamp = id3_key_date(key, value, v3).expect("the frame holds a timestamp");
        let timestamp = timestamp.map_err(|reason| Error::invalid(field, reason))?;
        Frame::Timestamp(TimestampFrame::new(id, encoding, timestamp))
    } else if id3_link(key) {
        let link = single(field, values)?.unwrap_or_default();
        Frame::Url(UrlLinkFrame::new(id, link.to_owned()))
    } else {
        Frame::Text(TextInformationFrame::new(id, encoding, values.join("\0")))
    };
    tag.insert(frame);
    Ok(())
}

/// Credit only these people with a role, and leave those with another.
fn credit(tag: &mut Id3v2Tag, credited: &str, names: &[String], encoding: TextEncoding) {
    let id = FrameId::Valid("TIPL".into());
    let mut credits = Vec::new();
    for frame in tag.remove(&id) {
        if let Frame::KeyValue(list) = frame {
            credits.extend(list.key_value_pairs.into_owned());
        }
    }
    credits.retain(|(text, _)| role(text) != credited);
    let new = names.iter().map(|name| (credited.to_owned(), name.clone()));
    credits.extend(new.map(|(role, name)| (role.into(), name.into())));
    if !credits.is_empty() {
        tag.insert(Frame::KeyValue(KeyValueFrame::new(id, encoding, credits)));
    }
}

/// The key of an atom: its four characters, with bytes above ASCII as Latin-1 so that `0xA9`
/// reads as `©`, or `----:mean:name`.
fn mp4_key(ident: &AtomIdent<'_>) -> String {
    match ident {
        AtomIdent::Fourcc(bytes) => bytes.iter().map(|&byte| char::from(byte)).collect(),
        AtomIdent::Freeform { mean, name } => format!("----:{mean}:{name}"),
    }
}

fn mp4_ident(key: &str) -> Option<AtomIdent<'static>> {
    if let Some(rest) = key.strip_prefix("----:") {
        let (mean, name) = rest.split_once(':')?;
        return Some(AtomIdent::Freeform {
            mean: mean.to_owned().into(),
            name: name.to_owned().into(),
        });
    }
    let bytes: Vec<u8> = key
        .chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect::<Option<_>>()?;
    Some(AtomIdent::Fourcc(bytes.try_into().ok()?))
}

/// The text of a sort order stored without a type, as some taggers do. These atoms hold
/// nothing but text. In others the missing type can stand for binary data.
fn untyped_text<'a>(key: &str, data: &'a AtomData) -> Option<&'a str> {
    match data {
        AtomData::Unknown {
            code: DataType::Reserved,
            data,
        } if ["sonm", "soar", "soal", "soaa", "soco"].contains(&key) => {
            std::str::from_utf8(data).ok()
        }
        _ => None,
    }
}

/// The text the editor shows for one value of an atom. Pictures, flags and data of other
/// types have none.
fn mp4_text(key: &str, data: &AtomData) -> Option<String> {
    match data {
        AtomData::UTF8(text) | AtomData::UTF16(text) => Some(text.clone()),
        AtomData::SignedInteger(n) => Some(n.to_string()),
        AtomData::UnsignedInteger(n) => Some(n.to_string()),
        AtomData::Bool(set) if key == FLAG => Some(u8::from(*set).to_string()),
        _ => untyped_text(key, data).map(str::to_owned),
    }
}

/// Whether an edit may replace this value. Text fields replace only text, so a
/// number stored under the same key keeps its type, except where the atom is for numbers.
fn mp4_replaceable(key: &str, data: &AtomData) -> bool {
    match data {
        AtomData::UTF8(_) | AtomData::UTF16(_) => true,
        AtomData::SignedInteger(_) | AtomData::UnsignedInteger(_) => mp4_integer(key),
        AtomData::Bool(_) => key == FLAG,
        _ => untyped_text(key, data).is_some(),
    }
}

fn mp4_number(value: &str) -> std::result::Result<u32, Refusal> {
    let number = value.parse::<std::num::NonZeroU16>();
    match number.map(|number| u32::from(number.get())) {
        Ok(number) if number.to_string() == value => Ok(number),
        Ok(_) => Err(Refusal::Mistake(
            "M4A stores numbers without leading zeros or signs",
        )),
        Err(_) => Err(Refusal::NoRoom("M4A stores only numbers from 1 to 65535")),
    }
}

/// A 16-bit integer, as the atoms of [`mp4_integer`] hold it.
fn mp4_short(value: &str) -> std::result::Result<i16, Refusal> {
    let reason = "M4A stores this as a whole number from 1 to 32767";
    match value.parse::<i16>() {
        // The file must read back as typed, so no other spelling of the number will do.
        Ok(number) if number > 0 && number.to_string() == value => Ok(number),
        Ok(_) => Err(Refusal::Mistake(reason)),
        Err(_) => Err(Refusal::NoRoom(reason)),
    }
}

fn mp4_flag(value: &str) -> std::result::Result<bool, Refusal> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(Refusal::NoRoom("M4A stores this only as 0 or 1")),
    }
}

fn replace_mp4(tag: &mut Ilst, field: Field, key: &str, values: &[String]) -> Result<()> {
    let id = mp4_ident(key).ok_or(Error::UnsupportedField(field))?;
    if pair(Some(Location::Mp4), field).is_some() {
        let value = single(field, values)?;
        let n = value
            .map_or(Ok(0), mp4_number)
            .map_err(|refusal| Error::invalid(field, refusal.reason()))?;
        match field {
            TrackNumber => tag.set_track(n),
            TrackTotal => tag.set_track_total(n),
            DiscNumber => tag.set_disk(n),
            DiscTotal => tag.set_disk_total(n),
            _ => return Err(Error::invalid(field, "Invalid pair")),
        }
        if n == 0
            && match field {
                TrackNumber | TrackTotal => {
                    tag.track().unwrap_or_default() == 0
                        && tag.track_total().unwrap_or_default() == 0
                }
                _ => {
                    tag.disk().unwrap_or_default() == 0 && tag.disk_total().unwrap_or_default() == 0
                }
            }
        {
            drop(tag.remove(&id));
        }
        return Ok(());
    }
    let invalid = |refusal: Refusal| Error::invalid(field, refusal.reason());
    let data = if key == FLAG {
        let flag = single(field, values)?.map(mp4_flag);
        let flag = flag.transpose().map_err(invalid)?;
        flag.map(AtomData::Bool).into_iter().collect()
    } else if mp4_integer(key) {
        let number = single(field, values)?.map(mp4_short);
        let number = number.transpose().map_err(invalid)?;
        // Two bytes, as other taggers write the atoms. Lofty's own integer type would use one
        // for a small value.
        let number = number.map(|number| AtomData::Unknown {
            code: DataType::BeSignedInteger,
            data: number.to_be_bytes().to_vec(),
        });
        number.into_iter().collect()
    } else {
        values.iter().cloned().map(AtomData::UTF8).collect()
    };
    // An edit must not replace data of another type under the same key, even beside text it
    // does show. Every atom of the key goes, so every one is checked.
    if (&*tag)
        .into_iter()
        .filter(|atom| *atom.ident() == id)
        .any(|atom| atom.data().any(|data| !mp4_replaceable(key, data)))
    {
        return Err(Error::invalid(
            field,
            "This MP4 atom holds data that is not text",
        ));
    }
    drop(tag.remove(&id));
    if let Some(atom) = Atom::from_collection(id, data) {
        tag.insert(atom);
    }
    Ok(())
}
