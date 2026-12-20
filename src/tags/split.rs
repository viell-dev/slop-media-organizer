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

/// Edits, with the values that they change.
#[derive(Clone, Copy)]
pub(super) struct Edit<'a> {
    pub(super) edits: &'a Fields,
    pub(super) before: &'a Fields,
}

impl<'a> Edit<'a> {
    /// The values that a field has afterwards.
    fn after(self, field: Field) -> &'a [String] {
        let edited = self.edits.get(&field);
        edited.map_or_else(|| values(self.before, field), Vec::as_slice)
    }

    /// Whether a field has other values afterwards.
    fn changes(self, field: Field) -> bool {
        self.after(field) != values(self.before, field)
    }

    /// The names in the split that a tag has afterwards, if it has one.
    fn names(self, tag: Field) -> Option<Vec<&'a str>> {
        names_in(self.after(tag), self.after(tag.split()?))
    }

    /// The names in the split that a tag had, if it had one.
    fn names_before(self, tag: Field) -> Option<Vec<&'a str>> {
        names_in(values(self.before, tag), values(self.before, tag.split()?))
    }
}

fn values(fields: &Fields, field: Field) -> &[String] {
    fields.get(&field).map_or(&[], Vec::as_slice)
}

fn names_in<'a>(values: &[String], split: &'a [String]) -> Option<Vec<&'a str>> {
    let split: Vec<_> = split.iter().map(String::as_str).collect();
    names(values, &split)
}

/// Have edits take out the splits of texts that they replace, if they bring no other ones.
pub(super) fn follow(edits: &mut Fields, before: &Fields) {
    for tag in SPLITTABLE {
        let Some(split) = tag.split() else {
            continue;
        };
        let edited = edits.contains_key(&tag) || edits.contains_key(&split);
        let edit = Edit { edits, before };
        if edited && !edit.after(split).is_empty() && edit.names(tag).is_none() {
            edits.insert(split, Vec::new());
        }
    }
}

/// What a file tells other programs about the names in its texts, as further edits.
///
/// The names are those of the text that the file has afterwards, which can be another one than the
/// library keeps. They replace all others if that text is new, or if the user has split it. If the
/// file only gets a split that the library had, they replace those of its former split alone.
///
/// Without a split, names stay as long as they are in the text. They go with a split that has the
/// same ones.
pub(super) fn names_after(
    asked: &Fields,
    library: Edit<'_>,
    data: &Metadata,
    file: &Fields,
) -> Fields {
    let (kind, items, custom) = (data.tag, &data.items, &data.custom);
    let in_file = Edit {
        edits: file,
        before: &data.fields,
    };
    let names = SPLITTABLE.into_iter().filter_map(|tag| {
        let (split, field) = (tag.split()?, tag.names()?);
        // The library can have the split of a text that is in the file.
        let same = library.after(tag) == in_file.after(tag);
        let edit = if same { library } else { in_file };
        let replaced = in_file.changes(tag);
        let edited = same && (asked.contains_key(&tag) || asked.contains_key(&split));
        if !replaced && !edited && !in_file.changes(split) {
            return None;
        }
        let stored = data.fields.get(&field).map_or(&[][..], Vec::as_slice);
        let located = match in_file.after(tag) {
            [text] => locate(text, stored),
            _ => None,
        };
        let located = located.as_deref().and_then(Split::new);
        let located: Option<Vec<_>> = located.map(|split| split.names().collect());
        let of_split = [edit, in_file].iter().any(|edit| {
            edit.names_before(tag)
                .is_some_and(|names| stored.iter().eq(&names) || located.as_ref() == Some(&names))
        });
        // Those that the app only reads are for one program alone.
        let writable = can_clear(kind, items, field, custom);
        let values = match edit.names(tag) {
            Some(names) if writable && located.as_ref() == Some(&names) => return None,
            Some(_) if !replaced && !edited && !of_split && !stored.is_empty() => return None,
            Some(names) if kind.has_place(items, field, custom) && kind.multiple(field, custom) => {
                owned(&names)
            }
            None if !of_split && (located.is_some() || !replaced) => return None,
            _ => Vec::new(),
        };
        (!values.is_empty() || writable).then_some((field, values))
    });
    names.collect()
}
