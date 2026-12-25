//! Suggested words for the release tags. Other words are just as valid.

use super::SEPARATOR;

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

/// Where a type comes among the others: the main ones first, and unknown ones last.
pub(crate) fn rank(kind: &str) -> usize {
    let mut words = MAIN.iter().chain(FURTHER);
    let known = words.position(|word| word.eq_ignore_ascii_case(kind));
    known.unwrap_or(usize::MAX)
}

/// The [names](name) of the types that the values of a file give, the main one first. One value can
/// have several of them.
#[must_use]
pub fn names(values: &[impl AsRef<str>]) -> Vec<String> {
    let values = values.iter().map(AsRef::as_ref);
    let mut kinds: Vec<_> = values
        .flat_map(|value: &str| value.split(SEPARATOR))
        .filter(|kind| !kind.is_empty())
        .collect();
    // Unknown ones keep their order.
    kinds.sort_by_key(|kind| rank(kind));
    kinds.into_iter().map(name).collect()
}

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

    #[test]
    fn the_main_type_comes_first_however_a_file_has_them() {
        for (values, expected) in [
            (&["live", "ep"][..], &["EP", "Live"][..]),
            (&["ep", "live"], &["EP", "Live"]),
            (&["EP; live"], &["EP", "Live"]),
            (&["best of; demo", "Live"], &["Live", "Demo", "Best of"]),
            (&["best of; second"], &["Best of", "Second"]),
            (&["", "single; "], &["Single"]),
            (&[], &[]),
        ] {
            assert_eq!(names(values), expected, "{values:?}");
        }
    }
}
