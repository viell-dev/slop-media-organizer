//! Splits: the names in the text of a tag, such as those of two artists, and the text between
//! them.
//!
//! The tag keeps its whole text, as every program shows it. Two other tags go along with it: one
//! has the [`Split`], and one only the names, which other programs know.

use super::{
    Field::{self, AlbumArtist, AlbumArtistSort, Artist, ArtistSort},
    Fields, Metadata,
    native::{can_clear, owned},
};

/// The tags whose text can be split.
pub(super) const SPLITTABLE: [Field; 4] = [Artist, AlbumArtist, ArtistSort, AlbumArtistSort];

/// What is between the parts of a split where it is stored. Hardly any text has this symbol.
const MARK: char = '␟';

/// A text divided into names and what is before, between and after them, as a file stores it.
///
/// The parts in a row are the text. Every second one is a name, and the first and the last one are
/// the text around all of them, which is mostly empty. `␟Nora Vale␟ feat. ␟Tom Reed␟` is the split
/// of `Nora Vale feat. Tom Reed`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Split<'a>(&'a str);

impl<'a> Split<'a> {
    /// Read a split as it is stored, or return `None` for any other text.
    #[must_use]
    pub fn new(stored: &'a str) -> Option<Self> {
        let split = Self(stored);
        let parts = split.parts().count();
        let complete = parts > 1 && parts % 2 == 1;
        (complete && split.names().all(|name| !name.is_empty())).then_some(split)
    }

    /// The split with these parts, which are names and the text around them, as it is stored.
    #[must_use]
    pub fn stored<'b>(parts: impl IntoIterator<Item = &'b str>) -> String {
        let parts: Vec<_> = parts.into_iter().collect();
        parts.join(MARK.encode_utf8(&mut [0; MARK.len_utf8()]))
    }

    /// Whether a text has the character in it that divides the parts of a stored split, so that it
    /// cannot be one of them.
    #[must_use]
    pub fn divides(text: &str) -> bool {
        text.contains(MARK)
    }

    /// The names and the text around them, in a row.
    pub fn parts(self) -> impl Iterator<Item = &'a str> {
        self.0.split(MARK)
    }

    /// The text that this is the split of.
    #[must_use]
    pub fn text(self) -> String {
        self.parts().collect()
    }

    /// The names alone.
    pub fn names(self) -> impl Iterator<Item = &'a str> {
        self.parts().skip(1).step_by(2)
    }

    /// Whether this is a split of a text. Another program can have changed the text since.
    #[must_use]
    pub fn is_of(self, text: &str) -> bool {
        let mut parts = self.parts();
        let rest = parts.try_fold(text, |rest, part| rest.strip_prefix(part));
        rest == Some("")
    }
}

/// The split of the values of a tag, as it is stored, given what the tag for its split has. There
/// is none if that is not a split of them.
#[must_use]
pub fn split_of<'a>(values: &[impl AsRef<str>], stored: &'a [impl AsRef<str>]) -> Option<&'a str> {
    let ([text], [stored]) = (values, stored) else {
        return None;
    };
    let stored = stored.as_ref();
    let split = Split::new(stored).filter(|split| split.is_of(text.as_ref()));
    split.is_some().then_some(stored)
}

/// The names in the values of a tag, given what the tag for its split has. There are none if that
/// is not a split of them.
#[must_use]
pub fn names<'a>(values: &[impl AsRef<str>], stored: &[&'a str]) -> Option<Vec<&'a str>> {
    let &[stored] = stored else {
        return None;
    };
    split_of(values, &[stored])?;
    Some(Split::new(stored)?.names().collect())
}

/// What some programs put between names that they store as one text.
const SEPARATORS: [&str; 5] = ["; ", ";", " / ", "/", "\\\\"];

/// Find the names in a text that another program has stored without saying what is between them, and
/// return the split of the text as it is stored.
///
/// The names are separate values, or one text with any of the usual separators. All of them have to
/// be in the text in this order.
#[must_use]
pub fn locate(text: &str, values: &[impl AsRef<str>]) -> Option<String> {
    let [value] = values else {
        return mark(text, values.iter().map(AsRef::as_ref));
    };
    let value = value.as_ref();
    let pieces = |separator| mark(text, value.split(separator));
    // One program has bars around every name, with the text between two in front of the second.
    let barred = value
        .strip_prefix('|')
        .and_then(|rest| rest.strip_suffix('|'));
    let barred = barred.and_then(|rest| mark(text, rest.split('|').step_by(2)));
    barred
        .or_else(|| mark(text, [value].into_iter()))
        .or_else(|| SEPARATORS.into_iter().find_map(pieces))
}

/// Mark names in a text, or return `None` if one is not in what follows the one before it.
fn mark<'a>(text: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut marked = String::new();
    let mut rest = text;
    for name in names {
        let (before, after) = around(rest, name)?;
        for part in [before, name] {
            marked.push_str(part);
            marked.push(MARK);
        }
        rest = after;
    }
    marked.push_str(rest);
    Some(marked).filter(|marked| Split::new(marked).is_some())
}

/// The text before and after the first place where a name is whole, so that `Tim` is not in
/// `Timber`.
fn around<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let name = Some(name).filter(|name| !name.is_empty())?;
    let mut places = text.match_indices(name);
    places.find_map(|(start, _)| {
        let (before, after) = (&text[..start], &text[start + name.len()..]);
        let cut = |one: Option<char>, other: Option<char>| {
            [one, other]
                .iter()
                .all(|c| c.is_some_and(char::is_alphanumeric))
        };
        let whole = !cut(before.chars().next_back(), name.chars().next())
            && !cut(name.chars().next_back(), after.chars().next());
        whole.then_some((before, after))
    })
}

/// The values that a field has once a file with the values `before` is edited.
fn after<'a>(field: Field, edits: &'a Fields, before: &'a Fields) -> &'a [String] {
    let values = edits.get(&field).or_else(|| before.get(&field));
    values.map_or(&[], Vec::as_slice)
}

/// The names in the split that a tag has then, if it has one.
fn names_in<'a>(tag: Field, edits: &'a Fields, before: &'a Fields) -> Option<Vec<&'a str>> {
    let split = after(tag.split()?, edits, before);
    let split: Vec<_> = split.iter().map(String::as_str).collect();
    names(after(tag, edits, before), &split)
}

/// The tags that can be split of which edits change the text or the split.
fn edited(edits: &Fields) -> impl Iterator<Item = (Field, Field)> {
    let tags = SPLITTABLE.into_iter();
    let tags = tags.filter_map(|tag| Some((tag, tag.split()?)));
    tags.filter(|(tag, split)| edits.contains_key(tag) || edits.contains_key(split))
}

/// Have edits take out the splits of texts that they replace, if they bring no other ones.
pub(super) fn follow(edits: &mut Fields, before: &Fields) {
    let tags: Vec<_> = edited(edits).collect();
    for (tag, split) in tags {
        if !after(split, edits, before).is_empty() && names_in(tag, edits, before).is_none() {
            edits.insert(split, Vec::new());
        }
    }
}

/// What a file has to tell other programs about the names in the texts that edits change or split,
/// as further edits.
///
/// Names that another program has stored stay as long as they are in the text. They go with a split
/// that has the same ones.
pub(super) fn names_after(edits: &Fields, before: &Fields, data: &Metadata) -> Fields {
    let (kind, items, custom) = (data.tag, &data.items, &data.custom);
    let names = edited(edits).filter_map(|(tag, _)| {
        let field = tag.names()?;
        let stored = data.fields.get(&field).map_or(&[][..], Vec::as_slice);
        let known = match after(tag, edits, before) {
            [text] => locate(text, stored),
            _ => None,
        };
        let known = known.as_deref().and_then(Split::new);
        let room = |names: &[&str]| {
            kind.has_place(items, field, custom)
                && (names.len() < 2 || kind.multiple(field, custom))
        };
        let values = match (names_in(tag, edits, before), known) {
            (Some(names), Some(known)) if known.names().eq(names.iter().copied()) => return None,
            (Some(names), _) if room(&names) => owned(&names),
            (None, Some(_)) if names_in(tag, &Fields::new(), before).is_none() => return None,
            _ => Vec::new(),
        };
        let changes = !values.is_empty() || can_clear(kind, items, field, custom);
        changes.then_some((field, values))
    });
    names.collect()
}
