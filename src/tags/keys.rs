//! The fields in which files store the tags: the app's own for each kind of metadata, and the ones
//! that other programs use.

use std::{collections::BTreeMap, sync::LazyLock};

use super::{
    Field::{
        self, Album, AlbumArtist, AlbumArtistNames, AlbumArtistSort, AlbumArtistSortSplit,
        AlbumArtistSplit, AlbumSort, AlbumSubtitle, AlbumVersion, Arranger, Artist, ArtistNames,
        ArtistSort, ArtistSortSplit, ArtistSplit, Barcode, Bpm, CatalogNumber, Comment,
        Compilation, Composer, ComposerSort, Conductor, Contact, Copyright, Description,
        DiscNumber, DiscSubtitle, DiscTotal, DjMixer, EncodedBy, Encoder, Engineer, Ensemble,
        FileOwner, Genre, Grouping, Isrc, Key, Keywords, Label, LabelCode, Language, License,
        Lyricist, Medium, Mixer, Mood, MovementName, MovementNumber, MovementTotal, OriginalAlbum,
        OriginalArtist, OriginalDate, OriginalFileName, OriginalLyricist, Performer, Producer,
        RadioStation, RecordingCopyright, RecordingDate, RecordingLocation, ReleaseCountry,
        ReleaseDate, ReleaseStatus, ReleaseType, Remixer, ReplayGainAlbumGain, ReplayGainAlbumPeak,
        ReplayGainAlbumRange, ReplayGainReferenceLoudness, ReplayGainTrackGain,
        ReplayGainTrackPeak, ReplayGainTrackRange, Subtitle, Title, TitleSort, TrackNumber,
        TrackTotal, Version, Website, Work, Writer,
    },
    Location, NativeKey, Use, dsd, id3v1,
    rating::Scale,
};

mod asf;
mod matroska;

pub(super) const R128_TRACK_GAIN: &str = "R128_TRACK_GAIN";
pub(super) const R128_ALBUM_GAIN: &str = "R128_ALBUM_GAIN";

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
// title-case one in APE (Originalalbum, Originaldate). The recording date has the keys under which
// Picard keeps it when a script sets it.
//
// The release date has the keys of Picard's plain date, which is where nearly every program has it.
// Those of Picard's separate release date, which it leaves empty, are among the other ones.
//
// What Picard has no place for is where Yate or Mp3tag keeps it, such as the original artist in
// MP4, or else under the field's own name:
// https://2manyrobots.com/YateResources/InAppHelp/TagMappingTable.html
// https://docs.mp3tag.de/mapping/
//
// The web addresses have Mp3tag's names. MusicBee also uses WWWRADIO, and an Mp3tag Discogs
// script can write SERIES separately from the label.
// https://getmusicbee.com/forum/index.php?topic=39759.0
// https://community.mp3tag.de/t/ws-discogs-pone-mod/9226?page=15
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
    row(ReleaseDate,         "TDRC",             "DATE",               "Year",            "©day", "ICRD"),
    row(Genre,               "TCON",             "GENRE",              "Genre",           "©gen", "IGNR"),
    row(Composer,            "TCOM",             "COMPOSER",           "Composer",        "©wrt", "IMUS"),
    row(Comment,             "COMM",             "COMMENT",            "Comment",         "©cmt", "ICMT"),
    row(Field::Lyrics,       "USLT",             "LYRICS",             "Lyrics",          "©lyr", ""),
    row(TitleSort,           "TSOT",             "TITLESORT",          "Titlesort",       "sonm", ""),
    row(ArtistSort,          "TSOP",             "ARTISTSORT",         "Artistsort",      "soar", ""),
    row(AlbumSort,           "TSOA",             "ALBUMSORT",          "Albumsort",       "soal", ""),
    row(AlbumArtistSort,     "TSO2",             "ALBUMARTISTSORT",    "Albumartistsort", "soaa", ""),
    row(ComposerSort,        "TSOC",             "COMPOSERSORT",       "Composersort",    "soco", ""),
    row(OriginalArtist,      "TOPE",             "ORIGINALARTIST",     "Original Artist", freeform!("ORIGINAL ARTIST"), ""),
    row(OriginalLyricist,    "TOLY",             "ORIGINAL LYRICIST",  "Original Lyricist", freeform!("ORIGINAL LYRICIST"), ""),
    row(OriginalAlbum,       "TOAL",             "ORIGINALALBUM",      "Originalalbum",   freeform!("ORIGINAL ALBUM"), ""),
    row(OriginalDate,        "TDOR",             "ORIGINALDATE",       "Originaldate",    freeform!("ORIGINALDATE"), ""),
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
    row(AlbumSubtitle,       "TXXX:ALBUMSUBTITLE", "ALBUMSUBTITLE",      "AlbumSubtitle",   freeform!("ALBUMSUBTITLE"), ""),
    row(AlbumVersion,        "TXXX:ALBUMVERSION", "ALBUMVERSION",       "AlbumVersion",    freeform!("ALBUMVERSION"), ""),
    row(DiscSubtitle,        "TSST",             "DISCSUBTITLE",       "DiscSubtitle",    freeform!("DISCSUBTITLE"), ""),
    row(Description,         "TXXX:DESCRIPTION", "DESCRIPTION",        "Description",     "desc", ""),
    row(Keywords,            "TXXX:KEYWORDS",    "KEYWORDS",           "Keywords",        freeform!("KEYWORDS"), "IKEY"),
    row(RecordingLocation,   "TXXX:RECORDINGLOCATION", "LOCATION",           "Record Location", freeform!("RECORDINGLOCATION"), ""),
    row(Copyright,           "TCOP",             "COPYRIGHT",          "Copyright",       "cprt", "ICOP"),
    row(RecordingCopyright,  "TPRO",             "PRODUCED_NOTICE",    "Publicationright", "©phg", ""),
    row(License,             "TXXX:LICENSE",     "LICENSE",            "License",         freeform!("LICENSE"), ""),
    row(Website,             "WOAR",             "WEBSITE",            "Weblink",         freeform!("URL_OFFICIAL_ARTIST_SITE"), ""),
    row(Field::RecordingWebsite, "WOAF",         "WWWAUDIOFILE",       "WWWAudioFile",    freeform!("WWWAUDIOFILE"), ""),
    row(Field::SourceWebsite, "WOAS",            "WWWAUDIOSOURCE",     "WWWAudioSource",  freeform!("WWWAUDIOSOURCE"), ""),
    row(Field::LabelWebsite, "WPUB",             "WWWPUBLISHER",       "WWWPublisher",    freeform!("WWWPUBLISHER"), ""),
    row(Field::RadioWebsite, "WORS",             "WWWRADIOPAGE",       "WWWRadioPage",    freeform!("WWWRADIOPAGE"), ""),
    row(Field::PurchaseInfo, "WCOM",             "WWWCOMMERCIALINFO",  "WWWCommercialInfo", freeform!("WWWCOMMERCIALINFO"), ""),
    row(Field::PaymentWebsite, "WPAY",           "WWWPAYMENT",         "WWWPayment",      freeform!("WWWPAYMENT"), ""),
    row(Field::ReleaseSeries, "TXXX:SERIES",     "SERIES",             "Series",          freeform!("SERIES"), ""),
    row(Contact,             "TXXX:CONTACT",     "CONTACT",            "Contact",         freeform!("CONTACT"), ""),
    row(EncodedBy,           "TENC",             "ENCODEDBY",          "EncodedBy",       "©enc", "IENC"),
    row(Encoder,             "TSSE",             "ENCODERSETTINGS",    "EncoderSettings", "©too", "ISFT"),
    row(OriginalFileName,    "TOFN",             "ORIGINALFILENAME",   "Originalfilename", freeform!("ORIGINAL FILENAME"), ""),
    row(FileOwner,           "TOWN",             "OWNER",              "Owner",           "ownr", ""),
    row(RadioStation,        "TRSN",             "RADIO_STATION",      "Radio Station",   freeform!("RADIO_STATION"), ""),
    row(ReplayGainTrackGain, "TXXX:REPLAYGAIN_TRACK_GAIN", "REPLAYGAIN_TRACK_GAIN", "REPLAYGAIN_TRACK_GAIN", freeform!("replaygain_track_gain"), ""),
    row(ReplayGainTrackPeak, "TXXX:REPLAYGAIN_TRACK_PEAK", "REPLAYGAIN_TRACK_PEAK", "REPLAYGAIN_TRACK_PEAK", freeform!("replaygain_track_peak"), ""),
    row(ReplayGainAlbumGain, "TXXX:REPLAYGAIN_ALBUM_GAIN", "REPLAYGAIN_ALBUM_GAIN", "REPLAYGAIN_ALBUM_GAIN", freeform!("replaygain_album_gain"), ""),
    row(ReplayGainAlbumPeak, "TXXX:REPLAYGAIN_ALBUM_PEAK", "REPLAYGAIN_ALBUM_PEAK", "REPLAYGAIN_ALBUM_PEAK", freeform!("replaygain_album_peak"), ""),
    row(Field::Favorite,     "TXXX:MO_FAVORITE", "MO_FAVORITE",        "MO_FAVORITE",     freeform!("MO_FAVORITE"), ""),
    row(Field::Rating,       "TXXX:FMPS_Rating", "FMPS_RATING",        "FMPS_RATING",     freeform!("FMPS_Rating"), ""),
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
const FOREIGN: [&str; 7] = [
    "TXXX:H2_MULTIPLE_ARTISTS",
    "TXXX:#Helium Multiple Artists",
    "H2_MULTIPLE_ARTISTS",
    "H2_MultipleArtists",
    "muar",
    "MART",
    "GRP1",
];

/// Helium stores the names between bars and omits spaces around them.
pub(crate) fn barred(key: &NativeKey) -> bool {
    let mut names = other_keys(key.location, ArtistSplit).iter();
    // Files of other kinds have the app's own key, without a level.
    !key.location.is_matroska() && names.any(|name| key.is(key.location, name))
}

/// The [`other_keys`] that can also have something else than the own key: a publisher that is not the
/// label, and what tells a release from others of the same name, which is mostly its version.
const SIMILAR: [&str; 8] = [
    "PUBLISHER",
    "50:PUBLISHER",
    "30:PUBLISHER",
    "ORGANIZATION",
    "Publisher",
    "TXXX:MusicBrainz Album Comment",
    "MUSICBRAINZ_ALBUMCOMMENT",
    freeform!("MusicBrainz Album Comment"),
];

/// Keys under which other programs store a field, the preferred ones first. A field without a
/// value under its own key shows the first of these that has one.
///
/// The Vorbis comment specification names `ORGANIZATION` for the record label. The other ones in
/// ID3 are user text for which the own key is a frame that the program did not use, such as a
/// release date in ID3v2.3. Most of the rest are from Mp3tag, Yate, Kid3, beets and Helium Music
/// Manager.
#[rustfmt::skip]
fn other_keys(location: Location, field: Field) -> &'static [&'static str] {
    match location {
        Location::Lyrics3 if matches!(field, Field::Lyrics) => &["LYR"],
        Location::Aiff | Location::Dsdiff | Location::Lyrics3 | Location::Id3v1 => &[],
        Location::Id3 => other_id3_keys(field),
        Location::Vorbis => other_vorbis_keys(field),
        Location::Asf => asf::others(field),
        Location::Ape => other_ape_keys(field),
        Location::Mp4 => other_mp4_keys(field),
        Location::MatroskaAudio => matroska::others(field, false),
        Location::MatroskaVideo => matroska::others(field, true),
        Location::Riff => match field {
            AlbumArtist => &["IAAR"],
            TrackNumber => &["IPRT"],
            ArtistSplit => &["MART"],
            Field::Rating => &["IRTD"],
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
        ReleaseDate => &["TDRL", "TXXX:RELEASEDATE", "TXXX:RELEASEYEAR"],
        Performer => &["TXXX:Performer", "TMCL"],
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
        License => &["WCOP"],
        AlbumVersion => &["TXXX:MusicBrainz Album Comment"],
        Field::ReleaseSeries => &["TXXX:Series"],
        ArtistNames => &["TXXX:Artists"],
        ArtistSplit => &["TXXX:#Helium Multiple Artists", "TXXX:H2_MULTIPLE_ARTISTS"],
        AlbumArtistNames => &["TXXX:ALBUM_ARTISTS", "TXXX:ALBUM ARTISTS"],
        ReplayGainTrackGain => &["TXXX:replaygain_track_gain", "TXXX:ReplayGain_Track_Gain"],
        ReplayGainTrackPeak => &["TXXX:replaygain_track_peak", "TXXX:ReplayGain_Track_Peak"],
        ReplayGainTrackRange => &["TXXX:REPLAYGAIN_TRACK_RANGE", "TXXX:replaygain_track_range", "TXXX:ReplayGain_Track_Range"],
        ReplayGainAlbumGain => &["TXXX:replaygain_album_gain", "TXXX:ReplayGain_Album_Gain"],
        ReplayGainAlbumPeak => &["TXXX:replaygain_album_peak", "TXXX:ReplayGain_Album_Peak"],
        ReplayGainAlbumRange => &["TXXX:REPLAYGAIN_ALBUM_RANGE", "TXXX:replaygain_album_range", "TXXX:ReplayGain_Album_Range"],
        ReplayGainReferenceLoudness => &["TXXX:REPLAYGAIN_REFERENCE_LOUDNESS", "TXXX:replaygain_reference_loudness", "TXXX:ReplayGain_Reference_Loudness"],
        Field::Mp3GainUndo => &["TXXX:MP3GAIN_UNDO"],
        Field::Mp3GainMinMax => &["TXXX:MP3GAIN_MINMAX"],
        Field::Mp3GainAlbumMinMax => &["TXXX:MP3GAIN_ALBUM_MINMAX"],
        Field::SoundCheck => &["COMM:iTunNORM"],
        Field::Gapless => &["COMM:iTunSMPB"],
        Field::GaplessAlbum => &["COMM:iTunPGAP"],
        Field::RelativeVolume => &["RVA2:track", "RVA2:album", "RVAD", "RVA2"],
        Field::Pictures => &["APIC"],
        Field::PrivateFrames => &["PRIV"],
        Field::PlayCount => &["PCNT", "TXXX:FMPS_Playcount", "TXXX:FMPS_PlayCount", "TXXX:FMPS_PLAYCOUNT"],
        Field::Rating => &["TXXX:FMPS_RATING", "TXXX:RATING", "TXXX:Rating", "TXXX:rating", "POPM"],
        Field::Lyrics => &["USLT:Unsynchronized Lyrics", "SYLT", "TXXX:LYRICS", "TXXX:UNSYNCEDLYRICS"],
        Field::UniqueFileIds => &["UFID"],
        Field::CdIdentifier => &["MCDI"],
        Field::CdToc => &["TXXX:CDTOC"],
        Field::DiscId => &["TXXX:DISCID", "COMM:CDDB Disc ID", "TXXX:DiscID"],
        Field::AccurateRipDiscId => &["TXXX:ACCURATERIPDISCID", "TXXX:AccurateRipDiscID"],
        Field::ItunesCddb => &["COMM:iTunes_CDDB_IDs"],
        Field::ItunesCddbData => &["COMM:iTunes_CDDB_1"],
        Field::MbRecordingId => &["TXXX:MusicBrainz Track Id", "UFID:http://musicbrainz.org"],
        Field::MbReleaseTrackId => &["TXXX:MusicBrainz Release Track Id"],
        Field::MbReleaseId => &["TXXX:MusicBrainz Album Id"],
        Field::MbReleaseGroupId => &["TXXX:MusicBrainz Release Group Id"],
        Field::MbArtistId => &["TXXX:MusicBrainz Artist Id"],
        Field::MbReleaseArtistId => &["TXXX:MusicBrainz Album Artist Id"],
        Field::MbWorkId => &["TXXX:MusicBrainz Work Id"],
        Field::MbDiscId => &["TXXX:MusicBrainz Disc Id"],
        Field::MbComposerId => &["TXXX:MusicBrainz Composer Id"],
        Field::MbOriginalArtistId => &["TXXX:MusicBrainz Original Artist Id"],
        Field::MbOriginalReleaseId => &["TXXX:MusicBrainz Original Album Id"],
        Field::AcoustId => &["TXXX:Acoustid Id"],
        Field::AcoustFingerprint => &["TXXX:Acoustid Fingerprint"],
        _ => &[],
    }
}

#[rustfmt::skip]
const fn common_vorbis_ape_keys(field: Field) -> &'static [&'static str] {
    match field {
        AlbumVersion => &["MUSICBRAINZ_ALBUMCOMMENT"],
        AlbumArtistNames => &["ALBUM_ARTISTS", "ALBUM ARTISTS"],
        ReplayGainTrackRange => &["REPLAYGAIN_TRACK_RANGE"],
        ReplayGainAlbumRange => &["REPLAYGAIN_ALBUM_RANGE"],
        ReplayGainReferenceLoudness => &["REPLAYGAIN_REFERENCE_LOUDNESS"],
        Field::Mp3GainUndo => &["MP3GAIN_UNDO"],
        Field::Mp3GainMinMax => &["MP3GAIN_MINMAX"],
        Field::Mp3GainAlbumMinMax => &["MP3GAIN_ALBUM_MINMAX"],
        Field::CdToc => &["CDTOC"],
        Field::AccurateRipDiscId => &["ACCURATERIPDISCID"],
        Field::MbRecordingId => &["MUSICBRAINZ_TRACKID"],
        Field::MbReleaseTrackId => &["MUSICBRAINZ_RELEASETRACKID"],
        Field::MbReleaseId => &["MUSICBRAINZ_ALBUMID"],
        Field::MbReleaseGroupId => &["MUSICBRAINZ_RELEASEGROUPID"],
        Field::MbArtistId => &["MUSICBRAINZ_ARTISTID"],
        Field::MbReleaseArtistId => &["MUSICBRAINZ_ALBUMARTISTID"],
        Field::MbWorkId => &["MUSICBRAINZ_WORKID"],
        Field::MbDiscId => &["MUSICBRAINZ_DISCID"],
        Field::MbComposerId => &["MUSICBRAINZ_COMPOSERID"],
        Field::MbOriginalArtistId => &["MUSICBRAINZ_ORIGINALARTISTID"],
        Field::MbOriginalReleaseId => &["MUSICBRAINZ_ORIGINALALBUMID"],
        _ => &[],
    }
}

#[rustfmt::skip]
const fn other_vorbis_keys(field: Field) -> &'static [&'static str] {
    match field {
        AlbumArtist => &["ALBUM ARTIST", "ALBUM_ARTIST"],
        TrackTotal => &["TOTALTRACKS"],
        DiscTotal => &["TOTALDISCS"],
        TitleSort => &["TITLESORTORDER"],
        ArtistSort => &["ARTISTSORTORDER"],
        AlbumSort => &["ALBUMSORTORDER"],
        AlbumArtistSort => &["ALBUMARTISTSORTORDER"],
        ComposerSort => &["COMPOSERSORTORDER"],
        OriginalArtist => &["ORIGINAL ARTIST"],
        OriginalLyricist => &["ORIGINALLYRICIST"],
        OriginalAlbum => &["ORIGINAL ALBUM"],
        OriginalDate => &["ORIGINALYEAR"],
        ReleaseDate => &["RELEASEDATE", "RELEASE DATE", "RELEASEYEAR", "YEAR"],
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
        Field::RadioWebsite => &["WWWRADIO"],
        EncodedBy => &["ENCODED-BY", "ENCODED_BY", "ENCODED BY"],
        Encoder => &["ENCODER"],
        OriginalFileName => &["ORIGINAL FILENAME"],
        ArtistSplit => &["H2_MULTIPLE_ARTISTS"],
        ReplayGainTrackGain => &[R128_TRACK_GAIN],
        ReplayGainAlbumGain => &[R128_ALBUM_GAIN],
        Field::Pictures => &["METADATA_BLOCK_PICTURE", "COVERARTMIME"],
        Field::PlayCount => &["PLAYCOUNT", "FMPS_PLAYCOUNT"],
        Field::Rating => &["RATING"],
        Field::Lyrics => &["UNSYNCEDLYRICS"],
        Field::DiscId => &["DISCID", "CDDB DISC ID"],
        Field::ItunesCddb => &["ITUNES_CDDB_IDS"],
        Field::ItunesCddbData => &["ITUNES_CDDB_1"],
        Field::AcoustId => &["ACOUSTID_ID"],
        Field::AcoustFingerprint => &["ACOUSTID_FINGERPRINT"],
        _ => common_vorbis_ape_keys(field),
    }
}

#[rustfmt::skip]
const fn other_ape_keys(field: Field) -> &'static [&'static str] {
    match field {
        AlbumArtist => &["ALBUMARTIST", "ALBUM_ARTIST"],
        OriginalArtist => &["OriginalArtist"],
        OriginalLyricist => &["OriginalLyricist"],
        OriginalAlbum => &["Original Album"],
        OriginalDate => &["OriginalYear"],
        ReleaseDate => &["Releasedate", "Release Date", "ReleaseYear"],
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
        Field::RadioWebsite => &["WWWRadio"],
        OriginalFileName => &["Original Filename"],
        ArtistSplit => &["H2_MULTIPLE_ARTISTS", "H2_MultipleArtists"],
        Field::Pictures => &lofty::picture::APE_PICTURE_TYPES,
        Field::PlayCount => &["PlayCount", "FMPS_PLAYCOUNT"],
        Field::Rating => &["Rating"],
        Field::Lyrics => &["UnsyncedLyrics"],
        Field::DiscId => &["DiscID"],
        Field::AcoustId => &["Acoustid_Id"],
        Field::AcoustFingerprint => &["Acoustid_Fingerprint"],
        _ => common_vorbis_ape_keys(field),
    }
}

#[rustfmt::skip]
const fn other_mp4_keys(field: Field) -> &'static [&'static str] {
    match field {
        OriginalArtist => &[freeform!("ORIGINALARTIST"), "©ope"],
        OriginalLyricist => &[freeform!("ORIGINALLYRICIST")],
        OriginalAlbum => &[freeform!("ORIGINALALBUM")],
        OriginalDate => &[freeform!("ORIGINAL YEAR"), freeform!("ORIGINALYEAR")],
        ReleaseDate => &[freeform!("RELEASEDATE"), freeform!("RELEASE DATE")],
        Conductor => &["©con"],
        Performer => &["©prf"],
        Arranger => &["©arg"],
        Engineer => &["©sne"],
        Producer => &["©prd"],
        Key => &[freeform!("KEY")],
        Work => &[freeform!("WORK")],
        AlbumVersion => &[freeform!("MusicBrainz Album Comment")],
        Website => &[freeform!("WEBSITE")],
        Field::RadioWebsite => &[freeform!("WWWRADIO")],
        Field::ReleaseSeries => &[freeform!("Series")],
        ArtistSplit => &["muar"],
        AlbumArtistNames => &[freeform!("ALBUM_ARTISTS"), freeform!("ALBUM ARTISTS")],
        ReplayGainTrackGain => &[freeform!("REPLAYGAIN_TRACK_GAIN")],
        ReplayGainTrackPeak => &[freeform!("REPLAYGAIN_TRACK_PEAK")],
        ReplayGainTrackRange => &[freeform!("replaygain_track_range"), freeform!("REPLAYGAIN_TRACK_RANGE")],
        ReplayGainAlbumGain => &[freeform!("REPLAYGAIN_ALBUM_GAIN")],
        ReplayGainAlbumPeak => &[freeform!("REPLAYGAIN_ALBUM_PEAK")],
        ReplayGainAlbumRange => &[freeform!("replaygain_album_range"), freeform!("REPLAYGAIN_ALBUM_RANGE")],
        ReplayGainReferenceLoudness => &[freeform!("replaygain_reference_loudness"), freeform!("REPLAYGAIN_REFERENCE_LOUDNESS")],
        Field::SoundCheck => &[freeform!("iTunNORM")],
        Field::Gapless => &[freeform!("iTunSMPB")],
        Field::GaplessAlbum => &["pgap"],
        Field::Pictures => &["covr"],
        Field::Rating => &[freeform!("FMPS_RATING"), "rate", freeform!("RATING"), freeform!("Rating")],
        Field::CdToc => &[freeform!("CDTOC")],
        Field::DiscId => &[freeform!("DISCID"), freeform!("DiscID")],
        Field::AccurateRipDiscId => &[freeform!("ACCURATERIPDISCID"), freeform!("AccurateRipDiscID")],
        Field::ItunesCddb => &[freeform!("iTunes_CDDB_IDs")],
        Field::ItunesCddbData => &[freeform!("iTunes_CDDB_1")],
        Field::ItunesContentId => &["cnID"],
        Field::ItunesArtistId => &["atID"],
        Field::ItunesAlbumId => &["plID"],
        Field::ItunesComposerId => &["cmID"],
        Field::ItunesGenreId => &["geID"],
        Field::ItunesStorefrontId => &["sfID"],
        Field::ItunesAccountId => &["apID"],
        Field::MbRecordingId => &[freeform!("MusicBrainz Track Id")],
        Field::MbReleaseTrackId => &[freeform!("MusicBrainz Release Track Id")],
        Field::MbReleaseId => &[freeform!("MusicBrainz Album Id")],
        Field::MbReleaseGroupId => &[freeform!("MusicBrainz Release Group Id")],
        Field::MbArtistId => &[freeform!("MusicBrainz Artist Id")],
        Field::MbReleaseArtistId => &[freeform!("MusicBrainz Album Artist Id")],
        Field::MbWorkId => &[freeform!("MusicBrainz Work Id")],
        Field::MbDiscId => &[freeform!("MusicBrainz Disc Id")],
        Field::MbComposerId => &[freeform!("MusicBrainz Composer Id")],
        Field::MbOriginalArtistId => &[freeform!("MusicBrainz Original Artist Id")],
        Field::MbOriginalReleaseId => &[freeform!("MusicBrainz Original Album Id")],
        Field::AcoustId => &[freeform!("Acoustid Id")],
        Field::AcoustFingerprint => &[freeform!("Acoustid Fingerprint")],
        Field::PlayCount => &[freeform!("FMPS_Playcount"), freeform!("FMPS_PlayCount"), freeform!("FMPS_PLAYCOUNT")],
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

/// The chunk of a DSDIFF file that stores a field.
const fn dsdiff_chunk(field: Field) -> Option<&'static str> {
    match field {
        Title => Some(dsd::TITLE),
        Artist => Some(dsd::ARTIST),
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
        Location::MatroskaAudio | Location::MatroskaVideo => matroska::own(field, row.vorbis),
        Location::Asf => asf::own(field, row.vorbis),
        Location::Ape => row.ape,
        Location::Riff => row.riff,
        Location::Aiff => return aiff_chunk(field),
        Location::Dsdiff => return dsdiff_chunk(field),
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

/// Items managed as data, including the type of a legacy Vorbis picture. They have no
/// independent text value for a column or the library.
pub(super) fn binary(location: Location, key: &str) -> bool {
    if super::binary::readable(location, key) {
        return false;
    }
    match location {
        Location::Id3 => {
            !key.starts_with(['T', 'W'])
                && !key.starts_with("COMM:")
                && !key.starts_with("USLT:")
                && !matches!(key, "COMM" | "USLT" | "MVNM" | "MVIN" | "GRP1")
        }
        Location::Vorbis => matches!(key, super::text::PICTURE | "COVERART" | "COVERARTMIME"),
        Location::Ape => lofty::picture::APE_PICTURE_TYPES
            .iter()
            .any(|name| name.eq_ignore_ascii_case(key)),
        Location::Asf => key.eq_ignore_ascii_case("WM/Picture"),
        Location::MatroskaAudio | Location::MatroskaVideo => {
            key.eq_ignore_ascii_case(super::matroska::PICTURE)
        }
        Location::Mp4 => key == "covr",
        _ => false,
    }
}

pub(super) const RELEASE: [Field; 3] = [ReleaseType, ReleaseStatus, Medium];

/// One Helium field can say which kind of release, its status or its medium.
fn release_keys(location: Location) -> &'static [&'static str] {
    match location {
        Location::Id3 => &["TXXX:RELEASE_TYPE", "TXXX:ReleaseType"],
        Location::Vorbis | Location::Ape => &["RELEASE_TYPE"],
        Location::Mp4 => &[freeform!("RELEASE_TYPE")],
        _ => &[],
    }
}

pub(crate) fn release_key(location: Location, name: &str) -> bool {
    release_keys(location)
        .iter()
        .any(|key| same_key(location, key, name))
}

/// The scale that a field has the rating on.
pub(super) fn rating_scale(location: Location, key: &str) -> Scale {
    let upper = key.to_ascii_uppercase();
    match location {
        Location::Id3 if super::binary::family(key) == Some(super::binary::RATING) => Scale::Byte,
        _ if upper.ends_with("FMPS_RATING") => Scale::Fraction,
        // Quod Libet and Picard have one for each person.
        Location::Vorbis if upper.starts_with("RATING:") => Scale::Fraction,
        Location::Asf if upper == "WM/SHAREDUSERRATING" => Scale::Windows,
        Location::Riff => Scale::Percent,
        Location::Mp4 if key == "rate" => Scale::Percent,
        _ => Scale::Any,
    }
}

/// The fields without a key of their own that a save changes where a file has them. They would not
/// be about the gain any more otherwise once that is calculated anew.
const FOLLOWING: [Field; 3] = [
    ReplayGainTrackRange,
    ReplayGainAlbumRange,
    ReplayGainReferenceLoudness,
];

/// What the app does with one of the [`other_keys`] until the user chooses otherwise.
fn other_use(location: Location, key: &str, field: Field) -> Use {
    if location == Location::Asf && field == Field::Rating {
        // Windows only shows whole stars. The app also writes its exact value.
        return Use::Write;
    }
    if location.is_matroska()
        && let Some(usage) = matroska::usage(field, key, location == Location::MatroskaVideo)
    {
        return usage;
    }
    if field == Field::Pictures && super::pictures::pictured(location, key) {
        // A save only changes those that the user edited, and moves those of metadata that goes.
        return Use::Write;
    }
    let written = KEYS.iter().any(|row| row.field == field) || FOLLOWING.contains(&field);
    // Programs do not agree on the scale of the other ratings.
    let unclear = field == Field::Rating && rating_scale(location, key) != Scale::Fraction;
    if binary(location, key) || unclear {
        Use::Ignore
    } else if field == Field::Lyrics || !written || FOREIGN.contains(&key) || SIMILAR.contains(&key)
    {
        Use::Read
    } else {
        Use::Update
    }
}

/// Whether another key of a field is tried before its own. Most programs only know the own key of
/// the release date, and some mean the date of the recording by it, as the ID3 and Vorbis
/// specifications do. The keys that are named after the release say for sure.
fn before_own(field: Field, location: Location, key: &str) -> bool {
    field == ReleaseDate && key != "YEAR" && !location.is_matroska() && location != Location::Asf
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
    let others = others.filter(|key| Some(**key) != own);
    let (before, after): (Vec<_>, Vec<_>) = others
        .map(|key| (*key, other_use(location, key, field)))
        .partition(|(key, _)| before_own(field, location, key));
    let own = own.map(|own| (own, own_use));
    before.into_iter().chain(own).chain(after).collect()
}

fn list(field: Field) -> Vec<NativeKey> {
    let mut list = Vec::new();
    for location in Location::ALL {
        let mut keys = listed(field, location);
        if RELEASE.contains(&field) {
            keys.extend(release_keys(location).iter().map(|&name| (name, Use::Read)));
        }
        // The place of a number can have the total too. Where both always share it, it is the
        // total's own.
        if let Some((number, total)) = pair(field)
            && field == total
            && !matches!(location, Location::Mp4 | Location::Id3v1)
        {
            let mut shared = listed(number, location);
            // The old Windows Media track index never has a total.
            shared.retain(|(name, _)| location != Location::Asf || *name != "WM/Track");
            let known = |key: &str| keys.iter().any(|(own, _)| *own == key);
            let shared: Vec<_> = shared.into_iter().filter(|(key, _)| !known(key)).collect();
            keys.extend(shared.into_iter().map(|(key, _)| (key, Use::Update)));
        }
        list.extend(keys.into_iter().map(|(name, usage)| NativeKey {
            location,
            name: name.to_owned(),
            usage,
            default: true,
        }));
    }
    list.sort_by_key(NativeKey::order);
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
