//! Suggested words for the release tags. Other words are just as valid.

use std::borrow::Cow;

use super::SEPARATOR;
use crate::{tr_in, tr_mark_in, translation};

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

// In the same order as MAIN and FURTHER. These are also the names in navigation keys.
const NAMES: [&str; MAIN.len() + FURTHER.len()] = [
    tr_mark_in!("release type", "Album"),
    tr_mark_in!("release type", "Single"),
    tr_mark_in!("release type", "EP"),
    tr_mark_in!("release type", "Broadcast"),
    tr_mark_in!("release type", "Other"),
    tr_mark_in!("release type", "Compilation"),
    tr_mark_in!("release type", "Soundtrack"),
    tr_mark_in!("release type", "Spokenword"),
    tr_mark_in!("release type", "Interview"),
    tr_mark_in!("release type", "Audiobook"),
    tr_mark_in!("release type", "Audio drama"),
    tr_mark_in!("release type", "Live"),
    tr_mark_in!("release type", "Remix"),
    tr_mark_in!("release type", "DJ-mix"),
    tr_mark_in!("release type", "Mixtape/street"),
    tr_mark_in!("release type", "Demo"),
    tr_mark_in!("release type", "Field recording"),
];

/// Stable [English names](english_name) for matching a file and following links, main type
/// first. Use [`display_name`] on each to show them.
#[must_use]
pub fn english_names(values: &[impl AsRef<str>]) -> Vec<String> {
    let values = values.iter().map(AsRef::as_ref);
    let mut kinds: Vec<_> = values
        .flat_map(|value: &str| value.split(SEPARATOR))
        .filter(|kind| !kind.is_empty())
        .collect();
    // Unknown ones keep their order.
    kinds.sort_by_key(|kind| rank(kind));
    kinds.into_iter().map(english_name).collect()
}

/// The English navigation key in sentence case. Keep the file value itself for writing,
/// and use [`display_name`] to show a key.
#[must_use]
pub fn english_name(kind: &str) -> String {
    NAMES
        .get(rank(kind))
        .map_or_else(|| capitalized(kind), |name| (*name).to_owned())
}

/// Show a type in the selected language. Unknown types keep their spelling. Use
/// [`english_name`] for navigation and the original tag value for writing.
#[must_use]
pub fn display_name(english: &str) -> &str {
    let Some(&name) = NAMES.get(rank(english)) else {
        return english;
    };
    translation::find_in("release type", name)
}

/// Show a proposed value alongside its translation if different. Always write the original.
#[must_use]
pub fn display_value(word: &str) -> Cow<'_, str> {
    let name = display_name(word);
    if name.eq_ignore_ascii_case(word) {
        return word.into();
    }
    tr_in!(
        "release type choice",
        // Translators: The translated release type and the exact value written to the file.
        "{name} ({word})",
        name,
        word
    )
    .into()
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
        for (word, name) in MAIN.iter().chain(FURTHER).zip(NAMES) {
            assert!(word.eq_ignore_ascii_case(name), "{word}: {name}");
        }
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
            assert_eq!(english_name(kind), expected);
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
            assert_eq!(english_names(values), expected, "{values:?}");
        }
    }
}
