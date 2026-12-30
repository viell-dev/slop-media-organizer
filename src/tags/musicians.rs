//! The list of musicians that only `ID3v2.4` has, with an instrument for each.
//!
//! An item of the list has the instrument and the name, as the frame does. A tag shows them in one
//! text, which is what files with other metadata store: `Nora Vale (guitar)`.

use std::borrow::Cow;

use super::{
    Items, SEPARATOR, TagKind,
    text::{CREDIT, role},
};
use crate::tr_mark;

/// The frame with the list, which is also the key of its items.
pub(super) const LIST: &str = "TMCL";

/// What stands for the instrument of someone without one. `MusicBrainz` Picard writes it too, and
/// some programs skip the list if it has an empty text instead.
const NO_INSTRUMENT: &str = "performer";

/// Why a tag of `ID3v2.3` does not have the list.
pub(super) const NO_LIST: &str = tr_mark!("ID3v2.3 has no list for the musicians alone");

pub(super) fn item(instrument: &str, name: &str) -> String {
    format!("{instrument}\0{name}")
}

/// The instrument and the name in an item.
fn parts(item: &str) -> (&str, &str) {
    item.split_once('\0').unwrap_or(("", item))
}

/// An item as the text of a tag, which is empty without a name.
pub(super) fn text(item: &str) -> Cow<'_, str> {
    let (instrument, name) = parts(item);
    let without = instrument.is_empty() || instrument.eq_ignore_ascii_case(NO_INSTRUMENT);
    if name.is_empty() || without {
        name.into()
    } else {
        format!("{name} ({instrument})").into()
    }
}

/// The texts of any item as the user reads them.
pub(super) fn shown<'a>(key: &str, texts: &[&'a str]) -> Vec<Cow<'a, str>> {
    let shown = |&stored: &&'a str| match key {
        LIST => text(stored),
        _ => stored.into(),
    };
    texts.iter().map(shown).collect()
}

/// The text that a tag has for someone who plays an instrument, or for a name alone.
pub(crate) fn musician_text(name: &str, instrument: &str) -> String {
    text(&item(instrument, name)).into_owned()
}

/// The name and the instrument, if there is one, in the text that a tag has for someone.
pub(crate) fn musician(value: &str) -> (&str, &str) {
    with_instrument(value).unwrap_or((value, ""))
}

/// The people in one text that can have several, as from a file that can only hold one.
pub(crate) fn musicians_in(value: &str) -> Vec<String> {
    let single = divide(value).into_iter();
    let single = single.filter(|text| !text.is_empty());
    single.map(str::to_owned).collect()
}

/// The name and the instrument in the text of a tag. Parentheses at its end have the instrument, if
/// the text can be told from both again.
fn with_instrument(value: &str) -> Option<(&str, &str)> {
    let mut depth = 0;
    let open = value.char_indices().rev().find(|(_, c)| {
        match c {
            ')' => depth += 1,
            '(' => depth -= 1,
            _ => {}
        }
        depth == 0
    });
    let (open, _) = open?;
    let name = value[..open].strip_suffix(' ')?;
    let instrument = value[open..].strip_prefix('(')?.strip_suffix(')')?;
    (musician_text(name, instrument) == value).then_some((name, instrument))
}

/// The item for the text of a tag.
fn parse(value: &str) -> String {
    let (name, instrument) = with_instrument(value).unwrap_or((value, NO_INSTRUMENT));
    item(instrument, name)
}

/// The texts of the single musicians. One text can have all of them, as from a file that can only hold
/// one. If it says the same as the list, that tells them apart. Several texts are apart already.
pub(super) fn apart(stored: &[&str], values: &[String]) -> Vec<String> {
    let [value] = values else {
        return values.to_vec();
    };
    let listed = stored.iter().map(|item| text(item).into_owned());
    let listed: Vec<_> = listed.filter(|text| !text.is_empty()).collect();
    if listed.join(SEPARATOR) == *value {
        return listed;
    }
    if listed.contains(value) {
        return values.to_vec();
    }
    musicians_in(value)
}

/// Divide a text at its separators. One in parentheses belongs to the name before them, such as
/// between two instruments.
fn divide(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut from = 0;
    let mut depth = 0_u32;
    for (at, c) in value.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && at >= from && value[at..].starts_with(SEPARATOR) {
            parts.push(&value[from..at]);
            from = at + SEPARATOR.len();
        }
    }
    parts.push(&value[from..]);
    parts
}

/// The items for these texts. Those that the file has already stay as they are, as a name can have
/// parentheses too.
pub(super) fn replace(stored: &[&str], values: &[String]) -> Vec<String> {
    let mut stored = stored.to_vec();
    let items = values.iter().map(|value| {
        let same = stored.iter().position(|item| text(item) == *value);
        same.map_or_else(|| parse(value), |same| stored.remove(same).to_owned())
    });
    items.collect()
}

/// Whether the list goes into the credits, as a tag becomes one of `ID3v2.3`. One that is of that
/// version already keeps it, if another program wrote it there.
pub(super) fn merge(key: &str, from: TagKind, to: TagKind) -> bool {
    key == LIST && from != to && to == TagKind::Id3v23
}

/// The key and the name that an item has in the credits.
pub(super) fn credit(item: &str) -> (String, &str) {
    let (instrument, name) = parts(item);
    let instrument = if instrument.is_empty() {
        NO_INSTRUMENT
    } else {
        instrument
    };
    (format!("{CREDIT}{}", role(instrument)), name)
}

/// Whether the credits have an item.
pub(super) fn credited(credits: &Items, item: &str) -> bool {
    let (key, name) = credit(item);
    credits.values(&key).contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_a_name_with_its_instrument() {
        for (instrument, name, expected) in [
            ("guitar", "Nora Vale", "Nora Vale (guitar)"),
            ("guitar (bass)", "Nora Vale", "Nora Vale (guitar (bass))"),
            ("guitar", "Nora (Tom) Vale", "Nora (Tom) Vale (guitar)"),
            ("performer", "Nora Vale", "Nora Vale"),
            ("Performer", "Nora Vale", "Nora Vale"),
            ("", "Nora Vale", "Nora Vale"),
            ("guitar", "", ""),
        ] {
            assert_eq!(text(&item(instrument, name)), expected);
        }
    }

    #[test]
    fn parentheses_at_the_end_have_the_instrument() {
        for (value, instrument, name) in [
            ("Nora Vale (guitar)", "guitar", "Nora Vale"),
            ("Nora Vale (guitar (bass))", "guitar (bass)", "Nora Vale"),
            ("Nora (Tom) (guitar)", "guitar", "Nora (Tom)"),
            ("Światło (gęśle)", "gęśle", "Światło"),
            // No program could tell these from others with the same text.
            ("Nora Vale", "performer", "Nora Vale"),
            (
                "Nora Vale (performer)",
                "performer",
                "Nora Vale (performer)",
            ),
            ("Nora Vale ()", "performer", "Nora Vale ()"),
            ("Nora Vale(guitar)", "performer", "Nora Vale(guitar)"),
            ("(guitar)", "performer", "(guitar)"),
            (" (guitar)", "performer", " (guitar)"),
            ("Drone O)))", "performer", "Drone O)))"),
            ("Drone ((O)", "performer", "Drone ((O)"),
            (")", "performer", ")"),
        ] {
            let parsed = parse(value);
            assert_eq!(parts(&parsed), (instrument, name), "{value}");
            assert_eq!(text(&parsed), value);
            let (name, instrument) = musician(value);
            assert_eq!(musician_text(name, instrument), value);
        }
    }

    #[test]
    fn a_text_with_several_musicians_is_divided() {
        let stored = [item("piano", "Tess; Kim"), item("bass", "Nia")];
        let stored: Vec<_> = stored.iter().map(String::as_str).collect();
        for (value, expected) in [
            // It is the same list, in which one name has the separator.
            (
                "Tess; Kim (piano); Nia (bass)",
                &["Tess; Kim (piano)", "Nia (bass)"][..],
            ),
            ("Tess; Kim (piano)", &["Tess; Kim (piano)"]),
            ("Nia (bass); Ann", &["Nia (bass)", "Ann"]),
            (
                "Nia (bass; cello); Ann (drums)",
                &["Nia (bass; cello)", "Ann (drums)"],
            ),
            ("Drone O))); Ann", &["Drone O)))", "Ann"]),
            ("; Ann; ; ", &["Ann"]),
            ("Nia;Ann", &["Nia;Ann"]),
            ("", &[]),
        ] {
            assert_eq!(apart(&stored, &[value.to_owned()]), expected, "{value}");
        }
        for values in [&["Ann; Tom", "Nia (bass)"][..], &[]] {
            let values: Vec<_> = values.iter().map(|&value| value.to_owned()).collect();
            assert_eq!(apart(&stored, &values), values);
        }
    }

    #[test]
    fn unchanged_items_stay_as_they_are() {
        let stored = [
            item("", "Nora Vale"),
            item("Performer", "Tom (Junior)"),
            item("guitar", "Nora Vale"),
            item("bass", ""),
        ];
        let stored: Vec<_> = stored.iter().map(String::as_str).collect();
        let values = |values: &[&str]| -> Vec<_> { values.iter().map(|&v| v.to_owned()).collect() };
        let wanted = values(&["Tom (Junior)", "Ann (drums)", "Nora Vale", "Nora Vale"]);
        assert_eq!(
            replace(&stored, &wanted),
            [
                stored[1],
                &item("drums", "Ann"),
                stored[0],
                &item("performer", "Nora Vale")
            ]
        );
        assert_eq!(replace(&stored, &[]), Vec::<String>::new());
    }
}
