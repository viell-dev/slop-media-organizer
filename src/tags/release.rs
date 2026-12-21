//! Suggested words for the release tags. Other words are just as valid.

// MusicBrainz lists the types, statuses and medium formats here:
// https://musicbrainz.org/doc/Release_Group/Type
// https://musicbrainz.org/doc/Style/Release#Status
// https://musicbrainz.org/statistics/formats
// Picard lowercases the types and status, puts the primary type first and takes the format as is:
// https://github.com/metabrainz/picard/blob/master/picard/mbjson.py
/// At most one of these describes a release.
pub const MAIN: &[&str] = &["album", "single", "ep", "broadcast", "other"];

/// Any number of these can follow the main type.
pub const FURTHER: &[&str] = &[
    "compilation",
    "soundtrack",
    "spokenword",
    "interview",
    "audiobook",
    "audio drama",
    "live",
    "remix",
    "dj-mix",
    "mixtape/street",
    "demo",
    "field recording",
];

/// How official a release is.
pub const STATUS: &[&str] = &[
    "official",
    "promotion",
    "bootleg",
    "pseudo-release",
    "withdrawn",
    "expunged",
    "cancelled",
];

/// Common formats, from a much longer list.
pub const MEDIA: &[&str] = &[
    "CD",
    "CD-R",
    "Digital Media",
    "Vinyl",
    "12\" Vinyl",
    "10\" Vinyl",
    "7\" Vinyl",
    "Cassette",
    "MiniDisc",
    "SACD",
    "Hybrid SACD",
    "Enhanced CD",
    "DVD",
    "DVD-Audio",
    "DVD-Video",
    "Blu-ray",
];
