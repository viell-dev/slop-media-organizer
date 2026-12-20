//! The fields in which files store the tags: the app's own for each kind of metadata, and the ones
//! that other programs use.

use std::{collections::BTreeMap, sync::LazyLock};

use super::{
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
    Location, NativeKey, Use, id3v1,
};

/// The own key of a standard field in the kinds of metadata that have one for most fields. `None`
/// leaves the field out of it. A number and its total can share a key.
///
/// An ID3 key is a frame ID, `TXXX:` and the description of a user text frame, or
/// [`CREDIT`](super::text::CREDIT) and the role of the people in the list of credits. An MP4 key is
/// a four-character atom, or `----:` with the namespace and name of a freeform atom.
struct Keys {
    field: Field,
    id3: &'static str,
    vorbis: &'static str,
    ape: &'static str,
    mp4: &'static str,
    riff: &'static str,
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
        id3,
        vorbis,
        ape,
        mp4,
        riff,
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

/// The [`other_keys`] of one program alone. Most keep names with the text between them in a layout of
/// their own. iTunes has `GRP1` for the grouping and the work in the frame that others have the
/// grouping in.
const FOREIGN: [&str; 6] = [
    "TXXX:#Helium Multiple Artists",
    "H2_MULTIPLE_ARTISTS",
    "H2_MultipleArtists",
    "muar",
    "MART",
    "GRP1",
];

/// The [`other_keys`] that can also have something else than the own key: a publisher that is not the
/// label.
const SIMILAR: [&str; 3] = ["PUBLISHER", "ORGANIZATION", "Publisher"];

/// Keys under which other programs store a field, the preferred ones first. A field without a
/// value under its own key shows the first of these that has one.
///
/// The Vorbis comment specification names `ORGANIZATION` for the record label. The other ones in
/// ID3 are user text for which the own key is a frame that the program did not use, such as a
/// release date in ID3v2.3. Most of the rest are from Mp3tag, Yate, Kid3 and Helium Music Manager.
#[rustfmt::skip]
const fn other_keys(location: Location, field: Field) -> &'static [&'static str] {
    match location {
        Location::Aiff | Location::Lyrics3 | Location::Id3v1 => &[],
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
            ReleaseType => &["ReleaseType", "RELEASE_TYPE"],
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
            ReleaseType => &[freeform!("RELEASE_TYPE")],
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
        ReleaseType => &["TXXX:RELEASETYPE", "TXXX:RELEASE_TYPE", "TXXX:ReleaseType"],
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
        ReleaseType => &["MUSICBRAINZ_ALBUMTYPE", "RELEASE_TYPE"],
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

/// The AIFF text chunk that stores a field.
const fn aiff_chunk(field: Field) -> Option<&'static str> {
    match field {
        Title => Some("NAME"),
        Artist => Some("AUTH"),
        Comment => Some("ANNO"),
        Copyright => Some("(c) "),
        _ => None,
    }
}

/// The field of a Lyrics3 tag that has a text. Those of the title, the artist and the album have
/// more room than `ID3v1`.
const fn lyrics3(field: Field) -> Option<&'static str> {
    match field {
        Title => Some("ETT"),
        Artist => Some("EAR"),
        Album => Some("EAL"),
        Lyricist => Some("AUT"),
        _ => None,
    }
}

/// The key of a field in a kind of metadata that edits write, which no other field reads, apart
/// from the number and the total that share one. A custom tag has none.
pub(super) fn own_key(field: Field, location: Location) -> Option<&'static str> {
    let row = KEYS.iter().find(|row| row.field == field)?;
    let key = match location {
        Location::Id3 => row.id3,
        Location::Vorbis => row.vorbis,
        Location::Mp4 => row.mp4,
        Location::Ape => row.ape,
        Location::Riff => row.riff,
        Location::Aiff => return aiff_chunk(field),
        Location::Lyrics3 => return lyrics3(field),
        Location::Id3v1 => return id3v1::key(field),
    };
    (!key.is_empty()).then_some(key)
}

/// The numbers with their totals, which many files have in one item, such as `3/12`.
const PAIRS: [(Field, Field); 3] = [
    (TrackNumber, TrackTotal),
    (DiscNumber, DiscTotal),
    (MovementNumber, MovementTotal),
];

/// The number and the total of which a field is one.
pub(super) fn pair(field: Field) -> Option<(Field, Field)> {
    let mut pairs = PAIRS.into_iter();
    pairs.find(|(number, total)| [*number, *total].contains(&field))
}

/// What the app does with one of the [`other_keys`] until the user chooses otherwise.
fn other_use(key: &str) -> Use {
    // Reading these aliases would start copying them into the main field on an unedited save.
    if matches!(
        key,
        "RELEASE_TYPE" | "TXXX:RELEASE_TYPE" | "TXXX:ReleaseType" | freeform!("RELEASE_TYPE")
    ) {
        Use::Ignore
    } else if FOREIGN.contains(&key) || SIMILAR.contains(&key) {
        Use::Read
    } else {
        Use::Update
    }
}

/// Fields that start as read only. Their values can be specific to a scanner, store or player.
/// ID3 descriptions and MP4 freeform names are case-sensitive.
#[rustfmt::skip]
fn read_only(field: Field, location: Location) -> &'static [&'static str] {
    use Location::{Ape, Id3, Lyrics3, Mp4, Vorbis};
    match (field, location) {
        (Field::ReplayGainTrackGain, Id3) => &["TXXX:REPLAYGAIN_TRACK_GAIN", "TXXX:replaygain_track_gain"],
        (Field::ReplayGainTrackGain, Vorbis | Ape) => &["REPLAYGAIN_TRACK_GAIN"],
        (Field::ReplayGainTrackGain, Mp4) => &[freeform!("replaygain_track_gain"), freeform!("REPLAYGAIN_TRACK_GAIN")],
        (Field::ReplayGainTrackPeak, Id3) => &["TXXX:REPLAYGAIN_TRACK_PEAK", "TXXX:replaygain_track_peak"],
        (Field::ReplayGainTrackPeak, Vorbis | Ape) => &["REPLAYGAIN_TRACK_PEAK"],
        (Field::ReplayGainTrackPeak, Mp4) => &[freeform!("replaygain_track_peak"), freeform!("REPLAYGAIN_TRACK_PEAK")],
        (Field::ReplayGainTrackRange, Id3) => &["TXXX:REPLAYGAIN_TRACK_RANGE", "TXXX:replaygain_track_range"],
        (Field::ReplayGainTrackRange, Vorbis | Ape) => &["REPLAYGAIN_TRACK_RANGE"],
        (Field::ReplayGainTrackRange, Mp4) => &[freeform!("replaygain_track_range"), freeform!("REPLAYGAIN_TRACK_RANGE")],
        (Field::ReplayGainAlbumGain, Id3) => &["TXXX:REPLAYGAIN_ALBUM_GAIN", "TXXX:replaygain_album_gain"],
        (Field::ReplayGainAlbumGain, Vorbis | Ape) => &["REPLAYGAIN_ALBUM_GAIN"],
        (Field::ReplayGainAlbumGain, Mp4) => &[freeform!("replaygain_album_gain"), freeform!("REPLAYGAIN_ALBUM_GAIN")],
        (Field::ReplayGainAlbumPeak, Id3) => &["TXXX:REPLAYGAIN_ALBUM_PEAK", "TXXX:replaygain_album_peak"],
        (Field::ReplayGainAlbumPeak, Vorbis | Ape) => &["REPLAYGAIN_ALBUM_PEAK"],
        (Field::ReplayGainAlbumPeak, Mp4) => &[freeform!("replaygain_album_peak"), freeform!("REPLAYGAIN_ALBUM_PEAK")],
        (Field::ReplayGainAlbumRange, Id3) => &["TXXX:REPLAYGAIN_ALBUM_RANGE", "TXXX:replaygain_album_range"],
        (Field::ReplayGainAlbumRange, Vorbis | Ape) => &["REPLAYGAIN_ALBUM_RANGE"],
        (Field::ReplayGainAlbumRange, Mp4) => &[freeform!("replaygain_album_range"), freeform!("REPLAYGAIN_ALBUM_RANGE")],
        (Field::ReplayGainReferenceLoudness, Id3) => &["TXXX:REPLAYGAIN_REFERENCE_LOUDNESS", "TXXX:replaygain_reference_loudness"],
        (Field::ReplayGainReferenceLoudness, Vorbis | Ape) => &["REPLAYGAIN_REFERENCE_LOUDNESS"],
        (Field::ReplayGainReferenceLoudness, Mp4) => &[freeform!("replaygain_reference_loudness"), freeform!("REPLAYGAIN_REFERENCE_LOUDNESS")],
        (Field::R128TrackGain, Vorbis) => &["R128_TRACK_GAIN"],
        (Field::R128AlbumGain, Vorbis) => &["R128_ALBUM_GAIN"],
        (Field::Mp3GainUndo, Id3) => &["TXXX:MP3GAIN_UNDO"],
        (Field::Mp3GainUndo, Vorbis | Ape) => &["MP3GAIN_UNDO"],
        (Field::Mp3GainMinMax, Id3) => &["TXXX:MP3GAIN_MINMAX"],
        (Field::Mp3GainMinMax, Vorbis | Ape) => &["MP3GAIN_MINMAX"],
        (Field::Mp3GainAlbumMinMax, Id3) => &["TXXX:MP3GAIN_ALBUM_MINMAX"],
        (Field::Mp3GainAlbumMinMax, Vorbis | Ape) => &["MP3GAIN_ALBUM_MINMAX"],
        (Field::SoundCheck, Id3) => &["COMM:iTunNORM"],
        (Field::SoundCheck, Mp4) => &[freeform!("iTunNORM")],
        (Field::Gapless, Id3) => &["COMM:iTunSMPB"],
        (Field::Gapless, Mp4) => &[freeform!("iTunSMPB")],
        (Field::GaplessAlbum, Id3) => &["COMM:iTunPGAP"],
        (Field::GaplessAlbum, Mp4) => &["pgap"],
        (Field::RelativeVolume, Id3) => &["RVA2", "RVAD"],
        (Field::Pictures, Id3) => &["APIC"],
        (Field::Pictures, Vorbis) => &["METADATA_BLOCK_PICTURE", "COVERARTMIME"],
        (Field::Pictures, Ape) => &lofty::picture::APE_PICTURE_TYPES,
        (Field::Pictures, Mp4) => &["covr"],
        (Field::PrivateFrames, Id3) => &["PRIV"],
        (Field::PlayCount, Id3) => &["PCNT"],
        (Field::PlayCount, Vorbis) => &["PLAYCOUNT"],
        (Field::PlayCount, Ape) => &["PlayCount"],
        (Field::Rating, Id3) => &["POPM", "TXXX:RATING", "TXXX:Rating", "TXXX:FMPS_RATING"],
        (Field::Rating, Vorbis) => &["RATING", "FMPS_RATING"],
        (Field::Rating, Ape) => &["Rating", "FMPS_RATING"],
        (Field::Rating, Mp4) => &["rate", freeform!("RATING"), freeform!("Rating"), freeform!("FMPS_RATING")],
        (Field::Lyrics, Id3) => &["USLT", "USLT:Unsynchronized Lyrics", "SYLT"],
        (Field::Lyrics, Vorbis) => &["LYRICS", "UNSYNCEDLYRICS"],
        (Field::Lyrics, Ape) => &["Lyrics", "UnsyncedLyrics"],
        (Field::Lyrics, Mp4) => &["©lyr"],
        (Field::UniqueFileIds, Id3) => &["UFID"],
        (Field::CdIdentifier, Id3) => &["MCDI"],
        (Field::CdToc, Id3) => &["TXXX:CDTOC"],
        (Field::CdToc, Vorbis | Ape) => &["CDTOC"],
        (Field::CdToc, Mp4) => &[freeform!("CDTOC")],
        (Field::DiscId, Id3) => &["TXXX:DISCID", "COMM:CDDB Disc ID"],
        (Field::DiscId, Vorbis) => &["DISCID", "CDDB DISC ID"],
        (Field::DiscId, Ape) => &["DiscID"],
        (Field::DiscId, Mp4) => &[freeform!("DISCID")],
        (Field::AccurateRipDiscId, Id3) => &["TXXX:ACCURATERIPDISCID"],
        (Field::AccurateRipDiscId, Vorbis | Ape) => &["ACCURATERIPDISCID"],
        (Field::AccurateRipDiscId, Mp4) => &[freeform!("ACCURATERIPDISCID")],
        (Field::ItunesCddb, Id3) => &["COMM:iTunes_CDDB_IDs"],
        (Field::ItunesCddb, Vorbis) => &["ITUNES_CDDB_IDS"],
        (Field::ItunesCddb, Mp4) => &[freeform!("iTunes_CDDB_IDs")],
        (Field::ItunesCddbData, Id3) => &["COMM:iTunes_CDDB_1"],
        (Field::ItunesCddbData, Vorbis) => &["ITUNES_CDDB_1"],
        (Field::ItunesCddbData, Mp4) => &[freeform!("iTunes_CDDB_1")],
        (Field::ItunesContentId, Mp4) => &["cnID"],
        (Field::ItunesArtistId, Mp4) => &["atID"],
        (Field::ItunesAlbumId, Mp4) => &["plID"],
        (Field::ItunesComposerId, Mp4) => &["cmID"],
        (Field::ItunesGenreId, Mp4) => &["geID"],
        (Field::ItunesStorefrontId, Mp4) => &["sfID"],
        (Field::ItunesAccountId, Mp4) => &["apID"],
        (Field::Lyrics, Lyrics3) => &["LYR"],
        _ => musicbrainz(field, location),
    }
}

/// Picard uses Track Id for the recording, and Release Track Id for the track on that release.
/// Binary UFIDs can belong to any provider and have a tag of their own.
#[rustfmt::skip]
const fn musicbrainz(field: Field, location: Location) -> &'static [&'static str] {
    use Location::{Ape, Id3, Mp4, Vorbis};
    match (field, location) {
        (Field::MbRecordingId, Id3) => &["TXXX:MusicBrainz Track Id"],
        (Field::MbRecordingId, Vorbis | Ape) => &["MUSICBRAINZ_TRACKID"],
        (Field::MbRecordingId, Mp4) => &[freeform!("MusicBrainz Track Id")],
        (Field::MbReleaseTrackId, Id3) => &["TXXX:MusicBrainz Release Track Id"],
        (Field::MbReleaseTrackId, Vorbis | Ape) => &["MUSICBRAINZ_RELEASETRACKID"],
        (Field::MbReleaseTrackId, Mp4) => &[freeform!("MusicBrainz Release Track Id")],
        (Field::MbReleaseId, Id3) => &["TXXX:MusicBrainz Album Id"],
        (Field::MbReleaseId, Vorbis | Ape) => &["MUSICBRAINZ_ALBUMID"],
        (Field::MbReleaseId, Mp4) => &[freeform!("MusicBrainz Album Id")],
        (Field::MbReleaseGroupId, Id3) => &["TXXX:MusicBrainz Release Group Id"],
        (Field::MbReleaseGroupId, Vorbis | Ape) => &["MUSICBRAINZ_RELEASEGROUPID"],
        (Field::MbReleaseGroupId, Mp4) => &[freeform!("MusicBrainz Release Group Id")],
        (Field::MbArtistId, Id3) => &["TXXX:MusicBrainz Artist Id"],
        (Field::MbArtistId, Vorbis | Ape) => &["MUSICBRAINZ_ARTISTID"],
        (Field::MbArtistId, Mp4) => &[freeform!("MusicBrainz Artist Id")],
        (Field::MbReleaseArtistId, Id3) => &["TXXX:MusicBrainz Album Artist Id"],
        (Field::MbReleaseArtistId, Vorbis | Ape) => &["MUSICBRAINZ_ALBUMARTISTID"],
        (Field::MbReleaseArtistId, Mp4) => &[freeform!("MusicBrainz Album Artist Id")],
        (Field::MbWorkId, Id3) => &["TXXX:MusicBrainz Work Id"],
        (Field::MbWorkId, Vorbis | Ape) => &["MUSICBRAINZ_WORKID"],
        (Field::MbWorkId, Mp4) => &[freeform!("MusicBrainz Work Id")],
        (Field::MbDiscId, Id3) => &["TXXX:MusicBrainz Disc Id"],
        (Field::MbDiscId, Vorbis | Ape) => &["MUSICBRAINZ_DISCID"],
        (Field::MbDiscId, Mp4) => &[freeform!("MusicBrainz Disc Id")],
        (Field::MbComposerId, Id3) => &["TXXX:MusicBrainz Composer Id"],
        (Field::MbComposerId, Vorbis | Ape) => &["MUSICBRAINZ_COMPOSERID"],
        (Field::MbComposerId, Mp4) => &[freeform!("MusicBrainz Composer Id")],
        (Field::MbOriginalArtistId, Id3) => &["TXXX:MusicBrainz Original Artist Id"],
        (Field::MbOriginalArtistId, Vorbis | Ape) => &["MUSICBRAINZ_ORIGINALARTISTID"],
        (Field::MbOriginalArtistId, Mp4) => &[freeform!("MusicBrainz Original Artist Id")],
        (Field::MbOriginalReleaseId, Id3) => &["TXXX:MusicBrainz Original Album Id"],
        (Field::MbOriginalReleaseId, Vorbis | Ape) => &["MUSICBRAINZ_ORIGINALALBUMID"],
        (Field::MbOriginalReleaseId, Mp4) => &[freeform!("MusicBrainz Original Album Id")],
        _ => &[],
    }
}

/// The keys of a standard field in one kind of metadata.
fn listed(field: Field, location: Location) -> Vec<(&'static str, Use)> {
    let own = own_key(field, location);
    let own_use = if location == Location::Lyrics3 {
        Use::Read
    } else {
        Use::Write
    };
    let others = other_keys(location, field).iter();
    let others = others.map(|key| (*key, other_use(key)));
    let keys = own.map(|own| (own, own_use)).into_iter().chain(others);
    let read = read_only(field, location)
        .iter()
        .map(|&name| (name, Use::Read));
    keys.chain(read).collect()
}

fn list(field: Field) -> Vec<NativeKey> {
    let mut list = Vec::new();
    for location in Location::ALL {
        let mut keys = listed(field, location);
        // The place of a number can have the total too. Where both always share it, it is the
        // total's own.
        if let Some((number, total)) = pair(field)
            && field == total
            && !matches!(location, Location::Mp4 | Location::Id3v1)
        {
            let shared = listed(number, location);
            let known = |key: &str| keys.iter().any(|(own, _)| *own == key);
            let shared: Vec<_> = shared.into_iter().filter(|(key, _)| !known(key)).collect();
            keys.extend(shared.into_iter().map(|(key, _)| (key, Use::Update)));
        }
        list.extend(keys.into_iter().map(|(name, usage)| NativeKey {
            location,
            name: name.to_owned(),
            usage,
        }));
    }
    list.sort_by_key(|key| key.usage == Use::Read);
    list
}

/// The keys of a field until the user chooses others, in the order they are tried. A custom tag has
/// none.
pub(super) fn built_in(field: Field) -> &'static [NativeKey] {
    static LISTS: LazyLock<BTreeMap<Field, Vec<NativeKey>>> =
        LazyLock::new(|| Field::ALL.map(|field| (field, list(field))).into());
    LISTS.get(&field).map_or(&[], Vec::as_slice)
}

/// Whether two keys name the same item in a kind of metadata.
pub(super) fn same_key(location: Location, a: &str, b: &str) -> bool {
    match location {
        // User text and freeform items can differ in case alone.
        Location::Id3 | Location::Mp4 => a == b,
        _ => a.eq_ignore_ascii_case(b),
    }
}
