//! The Windows Media names used by Windows Media Player and Picard.
//! <https://picard-docs.musicbrainz.org/en/appendices/tag_mapping.html>

use super::Field::{
    self, Album, AlbumArtist, AlbumArtistNames, AlbumArtistSort, AlbumSort, Artist, ArtistNames,
    ArtistSort, Barcode, Bpm, CatalogNumber, Comment, Compilation, Composer, ComposerSort,
    Conductor, Copyright, Description, DiscNumber, DiscSubtitle, DiscTotal, DjMixer, EncodedBy,
    Encoder, Engineer, Genre, Grouping, Isrc, Key, Label, Language, Lyricist, Lyrics, Medium,
    Mixer, Mood, OriginalAlbum, OriginalArtist, OriginalDate, OriginalFileName, Pictures, Producer,
    Rating, ReleaseDate, Remixer, ReplayGainAlbumRange, ReplayGainReferenceLoudness,
    ReplayGainTrackRange, Subtitle, Title, TitleSort, TrackNumber, Website, Work,
};

pub(super) const fn own(field: Field, fallback: &'static str) -> &'static str {
    match field {
        Title => "Title",
        Artist => "Author",
        Comment => "Description",
        Copyright => "Copyright",
        Album => "WM/AlbumTitle",
        AlbumArtist => "WM/AlbumArtist",
        TrackNumber => "WM/TrackNumber",
        DiscNumber | DiscTotal => "WM/PartOfSet",
        ReleaseDate => "WM/Year",
        Genre => "WM/Genre",
        Composer => "WM/Composer",
        TitleSort => "WM/TitleSortOrder",
        ArtistSort => "WM/ArtistSortOrder",
        AlbumSort => "WM/AlbumSortOrder",
        AlbumArtistSort => "WM/AlbumArtistSortOrder",
        ComposerSort => "WM/ComposerSortOrder",
        OriginalArtist => "WM/OriginalArtist",
        OriginalAlbum => "WM/OriginalAlbumTitle",
        OriginalDate => "WM/OriginalReleaseTime",
        Conductor => "WM/Conductor",
        Lyricist => "WM/Writer",
        Remixer => "WM/ModifiedBy",
        DjMixer => "WM/DJMixer",
        Mixer => "WM/Mixer",
        Engineer => "WM/Engineer",
        Producer => "WM/Producer",
        Label => "WM/Publisher",
        CatalogNumber => "WM/CatalogNo",
        Barcode => "WM/Barcode",
        Medium => "WM/Media",
        Compilation => "WM/IsCompilation",
        Isrc => "WM/ISRC",
        Bpm => "WM/BeatsPerMinute",
        Key => "WM/InitialKey",
        Mood => "WM/Mood",
        Language => "WM/Language",
        Grouping => "WM/ContentGroupDescription",
        Work => "WM/Work",
        Subtitle => "WM/SubTitle",
        DiscSubtitle => "WM/SetSubTitle",
        Description => "WM/SubTitleDescription",
        Website => "WM/AuthorURL",
        EncodedBy => "WM/EncodedBy",
        Encoder => "WM/EncodingSettings",
        OriginalFileName => "WM/OriginalFilename",
        ArtistNames => "WM/ARTISTS",
        AlbumArtistNames => "WM/ALBUMARTISTS",
        _ => fallback,
    }
}

pub(super) const fn others(field: Field) -> &'static [&'static str] {
    match field {
        TrackNumber => &["WM/Track"],
        ReleaseDate => &["date"],
        OriginalDate => &["WM/OriginalReleaseYear"],
        Pictures => &["WM/Picture"],
        Lyrics => &["WM/Lyrics"],
        // The fixed field Rating is an audience classification.
        Rating => &["WM/SharedUserRating"],
        ReplayGainAlbumRange => &["REPLAYGAIN_ALBUM_RANGE"],
        ReplayGainTrackRange => &["REPLAYGAIN_TRACK_RANGE"],
        ReplayGainReferenceLoudness => &["REPLAYGAIN_REFERENCE_LOUDNESS"],
        _ => &[],
    }
}
