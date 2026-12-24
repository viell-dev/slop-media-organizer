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

/// The name to show for a release type: a word from the lists above in sentence case, in whatever
/// case it is written, or other text with a capital first letter.
#[must_use]
pub fn name(kind: &str) -> String {
    let mut words = MAIN.iter().chain(FURTHER);
    match words.find(|word| word.eq_ignore_ascii_case(kind)) {
        Some(&"ep") => "EP".to_owned(),
        Some(&"dj-mix") => "DJ-mix".to_owned(),
        Some(word) => capitalized(word),
        None => capitalized(kind),
    }
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let Some(first) = letters.next() else {
        return String::new();
    };
    first.to_uppercase().chain(letters).collect()
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_have_names_in_sentence_case() {
        for (kind, expected) in [
            ("album", "Album"),
            ("ALBUM", "Album"),
            ("Audio Drama", "Audio drama"),
            ("ep", "EP"),
            ("Ep", "EP"),
            ("DJ-Mix", "DJ-mix"),
            ("mixtape/street", "Mixtape/street"),
            ("sound effects", "Sound effects"),
            ("LP", "LP"),
            ("éxito", "Éxito"),
        ] {
            assert_eq!(name(kind), expected);
        }
    }
}
