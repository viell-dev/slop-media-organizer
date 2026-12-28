//! The fields of Matroska files. Each has a name, and can have a level that says what it is about,
//! as in `30:TITLE` for a song and `50:TITLE` for its album.
//!
//! The own fields are those that `FFmpeg` makes of the ones in a FLAC file, without a level. Nearly
//! all songs and videos with tags come from it, and it is what most players read them with. Some of
//! these join all fields of one name, so that a file with `TITLE` on several levels has the title
//! "Album / Song" there.
//!
//! The others are those of the standard, <https://www.matroska.org/technical/tagging.html>, of
//! Mp3tag, <https://docs.mp3tag.de/mapping/>, and of `TagLib`. For these, a video is about a film or a
//! concert on level 50, which is the album of a song.

use super::super::{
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
    Use,
    matroska::TITLE,
};

/// The field that edits write, for a tag that a FLAC file has in this one.
pub(super) const fn own(field: Field, vorbis: &'static str) -> &'static str {
    match field {
        // The only one that all players show.
        Title => TITLE,
        AlbumArtist => "ALBUM_ARTIST",
        TrackNumber => "PART_NUMBER",
        DiscNumber => "DISC",
        DiscSubtitle => "DISC_SUBTITLE",
        Performer => "LEAD_PERFORMER",
        // Names have no spaces.
        OriginalLyricist => "ORIGINAL_LYRICIST",
        EncodedBy => "ENCODED_BY",
        Encoder => "ENCODER",
        Field::PurchaseInfo => "PURCHASE_INFO",
        Field::PaymentWebsite => "PURCHASE_ITEM",
        // The standard counts stars from 0 to 5.
        Field::Rating => "RATING",
        _ => vorbis,
    }
}

/// The other fields of the tags for which a song and a film have different levels.
const fn leveled(field: Field, video: bool) -> Option<&'static [&'static str]> {
    Some(match (field, video) {
        (Title, false) => &["TITLE", "30:TITLE"],
        (Title, true) => &["TITLE", "50:TITLE", "30:TITLE"],
        (Artist, false) => &["30:ARTIST"],
        (Artist, true) => &["50:ARTIST", "30:ARTIST"],
        (Album, false) => &["50:TITLE", "30:ALBUM"],
        (Album, true) => &["60:TITLE", "30:ALBUM"],
        (AlbumArtist, false) => &["ALBUMARTIST", "50:ARTIST", "30:ALBUMARTIST"],
        (AlbumArtist, true) => &["ALBUMARTIST", "60:ARTIST", "30:ALBUMARTIST"],
        (TitleSort, false) => &["30:TITLESORT"],
        (TitleSort, true) => &["50:TITLESORT", "30:TITLESORT"],
        (ArtistSort, false) => &["30:ARTISTSORT"],
        (ArtistSort, true) => &["50:ARTISTSORT", "30:ARTISTSORT"],
        (AlbumSort, false) => &["50:TITLESORT", "30:ALBUMSORT"],
        (AlbumSort, true) => &["60:TITLESORT", "30:ALBUMSORT"],
        (AlbumArtistSort, false) => &["50:ARTISTSORT", "30:ALBUMARTISTSORT"],
        (AlbumArtistSort, true) => &["60:ARTISTSORT", "30:ALBUMARTISTSORT"],
        (Subtitle, false) => &["30:SUBTITLE"],
        (Subtitle, true) => &["50:SUBTITLE", "30:SUBTITLE"],
        (DiscSubtitle, false) => &["DISCSUBTITLE", "50:SUBTITLE", "30:DISCSUBTITLE"],
        (DiscSubtitle, true) => &["DISCSUBTITLE", "60:SUBTITLE", "30:DISCSUBTITLE"],
        (Field::PurchaseInfo, false) => &["30:PURCHASE_INFO", "WWWCOMMERCIALINFO"],
        (Field::PurchaseInfo, true) => &["50:PURCHASE_INFO", "WWWCOMMERCIALINFO"],
        (Field::PaymentWebsite, false) => &["30:PURCHASE_ITEM", "WWWPAYMENT"],
        (Field::PaymentWebsite, true) => &["50:PURCHASE_ITEM", "WWWPAYMENT"],
        _ => return None,
    })
}

/// The other fields of a tag in audio files and in videos, the preferred ones first.
pub(super) const fn others(field: Field, video: bool) -> &'static [&'static str] {
    match leveled(field, video) {
        Some(keys) => keys,
        None => shared(field),
    }
}

#[rustfmt::skip]
const fn shared(field: Field) -> &'static [&'static str] {
    match field {
        Field::Pictures => &[super::super::matroska::PICTURE],
        TrackNumber => &["30:PART_NUMBER", "TRACKNUMBER", "TRACK"],
        // The standard has the number of songs with the album. TagLib and others take that for the
        // number of discs.
        TrackTotal => &["30:TOTAL_PARTS", "TOTAL_PARTS", "TOTALTRACKS"],
        DiscNumber => &["50:PART_NUMBER", "DISCNUMBER"],
        DiscTotal => &["50:TOTAL_PARTS", "TOTALDISCS"],
        // Mp3tag and TagLib have the year in the date of the recording.
        ReleaseDate => &["50:DATE_RELEASED", "DATE_RELEASED", "30:DATE_RELEASED", "30:DATE",
            "50:DATE_RECORDED", "30:DATE_RECORDED", "DATE_RECORDED"],
        Genre => &["50:GENRE", "30:GENRE"],
        Composer => &["50:COMPOSER", "30:COMPOSER"],
        Comment => &["50:COMMENT", "30:COMMENT"],
        ComposerSort => &["30:COMPOSERSORT"],
        OriginalArtist => &["30:ORIGINALARTIST", "30:ORIGARTIST"],
        OriginalLyricist => &["ORIGINALLYRICIST", "30:ORIGINALLYRICIST", "30:ORIGLYRICIST"],
        OriginalAlbum => &["30:ORIGINALALBUM", "30:ORIGALBUM"],
        OriginalDate => &["30:ORIGINALDATE", "30:ORIGYEAR"],
        RecordingDate => &["30:RECORDINGDATE"],
        Conductor => &["50:CONDUCTOR", "30:CONDUCTOR"],
        Performer => &["PERFORMER", "50:LEAD_PERFORMER", "30:LEAD_PERFORMER", "30:PERFORMER"],
        Ensemble => &["30:ENSEMBLE"],
        Lyricist => &["50:LYRICIST", "30:LYRICIST"],
        Writer => &["WRITTEN_BY", "50:WRITTEN_BY", "30:WRITTEN_BY", "30:WRITER"],
        Arranger => &["30:ARRANGER"],
        Remixer => &["REMIXED_BY", "30:REMIXED_BY", "30:REMIXER"],
        DjMixer => &["30:DJMIXER"],
        Mixer => &["MIXED_BY", "30:MIXED_BY", "30:MIXER"],
        Engineer => &["SOUND_ENGINEER", "30:SOUND_ENGINEER", "30:ENGINEER"],
        Producer => &["50:PRODUCER", "30:PRODUCER"],
        Label => &["30:LABEL", "PUBLISHER", "50:PUBLISHER", "30:PUBLISHER"],
        LabelCode => &["LABEL_CODE", "30:LABEL_CODE", "30:LABELCODE"],
        CatalogNumber => &["CATALOG_NUMBER", "30:CATALOG_NUMBER", "30:CATALOGNUMBER"],
        Barcode => &["30:BARCODE"],
        Medium => &["ORIGINAL_MEDIA_TYPE", "50:ORIGINAL_MEDIA_TYPE", "30:ORIGINAL_MEDIA_TYPE",
            "30:MEDIA"],
        ReleaseType => &["30:RELEASETYPE"],
        ReleaseStatus => &["30:RELEASESTATUS"],
        ReleaseCountry => &["30:RELEASECOUNTRY"],
        Compilation => &["30:COMPILATION"],
        Isrc => &["30:ISRC"],
        Bpm => &["30:BPM"],
        Key => &["INITIAL_KEY", "INITIALKEY", "30:INITIAL_KEY", "30:INITIALKEY"],
        Mood => &["30:MOOD"],
        Language => &["30:LANGUAGE"],
        Grouping => &["30:GROUPING"],
        Work => &["30:WORK"],
        MovementName => &["20:TITLE", "30:MOVEMENTNAME"],
        MovementNumber => &["20:PART_NUMBER", "30:MOVEMENT", "30:MOVEMENTNUMBER"],
        MovementTotal => &["30:MOVEMENTTOTAL", "30:MOVEMENTCOUNT"],
        Version => &["30:VERSION"],
        AlbumSubtitle => &["30:ALBUMSUBTITLE"],
        AlbumVersion => &["30:ALBUMVERSION"],
        Description => &["50:DESCRIPTION", "30:DESCRIPTION"],
        Keywords => &["50:KEYWORDS", "30:KEYWORDS"],
        RecordingLocation => &["RECORDING_LOCATION", "50:RECORDING_LOCATION",
            "30:RECORDING_LOCATION", "30:RECORDINGLOCATION"],
        Copyright => &["50:COPYRIGHT", "30:COPYRIGHT"],
        RecordingCopyright => &["PRODUCTION_COPYRIGHT", "50:PRODUCTION_COPYRIGHT",
            "30:PRODUCTION_COPYRIGHT"],
        License => &["50:LICENSE", "30:LICENSE"],
        Website => &["30:WEBSITE", "30:WWWARTIST"],
        Field::RecordingWebsite => &["30:WWWAUDIOFILE"],
        Field::SourceWebsite => &["30:WWWAUDIOSOURCE"],
        Field::LabelWebsite => &["30:WWWPUBLISHER"],
        Field::RadioWebsite => &["30:WWWRADIOPAGE", "WWWRADIO"],
        Field::ReleaseSeries => &["30:SERIES"],
        Contact => &["30:CONTACT"],
        EncodedBy => &["ENCODEDBY", "50:ENCODED_BY", "30:ENCODED_BY"],
        Encoder => &["50:ENCODER", "30:ENCODER", "ENCODERSETTINGS", "ENCODER_SETTINGS",
            "50:ENCODER_SETTINGS", "30:ENCODER_SETTINGS"],
        OriginalFileName => &["30:ORIGINALFILENAME", "30:ORIGFILENAME"],
        FileOwner => &["PURCHASE_OWNER", "50:PURCHASE_OWNER", "30:PURCHASE_OWNER"],
        RadioStation => &["30:RADIO_STATION", "30:NETRADIOSTATION"],
        ReplayGainTrackGain => &["30:REPLAYGAIN_GAIN", "30:REPLAYGAIN_TRACK_GAIN"],
        ReplayGainTrackPeak => &["30:REPLAYGAIN_PEAK", "30:REPLAYGAIN_TRACK_PEAK"],
        ReplayGainAlbumGain => &["50:REPLAYGAIN_GAIN", "30:REPLAYGAIN_ALBUM_GAIN"],
        ReplayGainAlbumPeak => &["50:REPLAYGAIN_PEAK", "30:REPLAYGAIN_ALBUM_PEAK"],
        ReplayGainTrackRange => &["REPLAYGAIN_TRACK_RANGE", "30:REPLAYGAIN_TRACK_RANGE"],
        ReplayGainAlbumRange => &["REPLAYGAIN_ALBUM_RANGE", "30:REPLAYGAIN_ALBUM_RANGE"],
        ReplayGainReferenceLoudness => &["REPLAYGAIN_REFERENCE_LOUDNESS",
            "30:REPLAYGAIN_REFERENCE_LOUDNESS"],
        Field::Favorite => &["30:MO_FAVORITE"],
        Field::Rating => &["50:RATING", "30:RATING", "FMPS_RATING", "30:FMPS_RATING"],
        ArtistSplit => &["30:MO_ARTIST"],
        AlbumArtistSplit => &["30:MO_ALBUMARTIST"],
        ArtistSortSplit => &["30:MO_ARTISTSORT"],
        AlbumArtistSortSplit => &["30:MO_ALBUMARTISTSORT"],
        ArtistNames => &["30:ARTISTS"],
        AlbumArtistNames => &["30:ALBUMARTISTS"],
        Field::PlayCount => &["PLAY_COUNTER", "30:PLAY_COUNTER"],
        Field::Lyrics => &["50:LYRICS", "30:LYRICS"],
        _ => identifiers(field),
    }
}

#[rustfmt::skip]
const fn identifiers(field: Field) -> &'static [&'static str] {
    match field {
        Field::MbRecordingId => &["MUSICBRAINZ_TRACKID", "30:MUSICBRAINZ_TRACKID"],
        Field::MbReleaseTrackId => &["MUSICBRAINZ_RELEASETRACKID",
            "30:MUSICBRAINZ_RELEASETRACKID"],
        Field::MbReleaseId => &["MUSICBRAINZ_ALBUMID", "50:MUSICBRAINZ_ALBUMID",
            "30:MUSICBRAINZ_ALBUMID"],
        Field::MbReleaseGroupId => &["MUSICBRAINZ_RELEASEGROUPID", "50:MUSICBRAINZ_RELEASEGROUPID",
            "30:MUSICBRAINZ_RELEASEGROUPID"],
        Field::MbArtistId => &["MUSICBRAINZ_ARTISTID", "30:MUSICBRAINZ_ARTISTID"],
        Field::MbReleaseArtistId => &["MUSICBRAINZ_ALBUMARTISTID", "50:MUSICBRAINZ_ALBUMARTISTID",
            "30:MUSICBRAINZ_ALBUMARTISTID"],
        Field::MbWorkId => &["MUSICBRAINZ_WORKID", "30:MUSICBRAINZ_WORKID"],
        Field::AcoustId => &["ACOUSTID_ID", "30:ACOUSTID_ID"],
        Field::AcoustFingerprint => &["ACOUSTID_FINGERPRINT", "30:ACOUSTID_FINGERPRINT"],
        _ => &[],
    }
}

/// What the app does with one of the [`others`] by default, if that is not the usual.
pub(super) fn usage(field: Field, key: &str, video: bool) -> Option<Use> {
    match field {
        // It can be the date of a concert that was released years later.
        ReleaseDate if key.ends_with("DATE_RECORDED") => Some(Use::Read),
        Encoder if key.ends_with("SETTINGS") => Some(Use::Read),
        Field::Rating => Some(Use::Update),
        // A song on a video of its whole concert can have one of its own.
        Title | Artist | TitleSort | ArtistSort | Subtitle if video && key.starts_with("30:") => {
            Some(Use::Read)
        }
        _ => None,
    }
}
