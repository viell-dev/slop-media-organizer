//! Splits: the names in the text of a tag, such as those of two artists, and the text between
//! them.
//!
//! The tag keeps its whole text, as every program shows it. Two other tags go along with it: one
//! has the [`Split`], and one only the names, which other programs know.

use super::{
    Field::{self, AlbumArtist, AlbumArtistSort, Artist, ArtistSort},
    Fields, InFile,
    values::owned,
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

/// Read names between bars only if every non-space character agrees. Keep spaces inside a
/// name and give the rest to the surrounding text, exactly as they are in the artist.
pub(super) fn barred(text: &str, bars: &str) -> Option<String> {
    if Split::divides(text) {
        return None;
    }
    let mut rest = text;
    let mut marked = String::new();
    let mut names = 0;
    for (index, part) in bars.split('|').enumerate() {
        let name = index % 2 == 1;
        if name {
            if part.trim().is_empty() {
                return None;
            }
            let start = rest.trim_start();
            marked.push_str(&rest[..rest.len() - start.len()]);
            rest = start;
            marked.push(MARK);
            names += 1;
        }
        let start = rest;
        for c in part.chars().filter(|c| !c.is_whitespace()) {
            rest = rest.trim_start().strip_prefix(c)?;
        }
        marked.push_str(&start[..start.len() - rest.len()]);
        if name {
            marked.push(MARK);
        }
    }
    marked.push_str(rest);
    (names > 1 && rest.trim().is_empty() && bars.matches('|').count().is_multiple_of(2))
        .then_some(marked)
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
    mark(text, [value].into_iter()).or_else(|| SEPARATORS.into_iter().find_map(pieces))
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

/// Drop splits that no longer fit an edit. A field with bars can still supply a split of
/// the new artist, unless the user chose a split or cleared it in the library.
pub(super) fn follow(file: InFile<'_>, wanted: &mut Fields, edits: &Fields) {
    for tag in SPLITTABLE {
        let Some(split) = tag.split() else {
            continue;
        };
        let of = |field| wanted.get(&field).map_or(&[][..], Vec::as_slice);
        let edited = edits.contains_key(&split);
        if !(edited || edits.contains_key(&tag)) || split_of(of(tag), of(split)).is_some() {
            continue;
        }
        if tag == Artist
            && !edited
            && !wanted.get(&split).is_some_and(Vec::is_empty)
            && let [artist] = of(tag)
            && let Some(stored) = file.barred_split(artist)
        {
            wanted.insert(split, vec![stored]);
        } else if !of(split).is_empty() {
            wanted.insert(split, Vec::new());
        }
    }
}

/// The text of a tag and its split, before a save and after it.
#[derive(Clone, Copy)]
pub(super) struct Texts<'a> {
    pub(super) before: (&'a [String], &'a [String]),
    pub(super) after: (&'a [String], &'a [String]),
}

impl<'a> Texts<'a> {
    fn names((text, split): (&[String], &'a [String])) -> Option<Vec<&'a str>> {
        Some(Split::new(split_of(text, split)?)?.names().collect())
    }
}

/// What a file is to tell other programs about the names in a text, or `None` if what it has stays.
/// `stored` is that, and `own` whether a save can write it.
///
/// The names are those of the text that the file has afterwards, which can be another one than the
/// library keeps. They replace all others if that text is new, or if the user has `edited` it or its
/// split. If the file only gets a split that the library had, they replace those of its former split
/// alone.
///
/// Without a split, names stay as long as they are in the text. They go with a split that has the
/// same ones.
pub(super) fn names_after(
    stored: &[String],
    own: bool,
    library: Texts<'_>,
    in_file: Texts<'_>,
    edited: bool,
) -> Option<Vec<String>> {
    // The library can have the split of a text that is in the file.
    let same = library.after.0 == in_file.after.0;
    let texts = if same { library } else { in_file };
    let replaced = in_file.before.0 != in_file.after.0;
    let edited = same && edited;
    if !replaced && !edited && in_file.before.1 == in_file.after.1 {
        return None;
    }
    let located = match in_file.after.0 {
        [text] => locate(text, stored),
        _ => None,
    };
    let located = located.as_deref().and_then(Split::new);
    let located: Option<Vec<_>> = located.map(|split| split.names().collect());
    let of_split = [texts, in_file].iter().any(|texts| {
        Texts::names(texts.before)
            .is_some_and(|names| stored.iter().eq(&names) || located.as_ref() == Some(&names))
    });
    match Texts::names(texts.after) {
        Some(names) if own && located.as_ref() == Some(&names) => None,
        Some(_) if !replaced && !edited && !of_split && !stored.is_empty() => None,
        Some(names) => Some(owned(&names)),
        None if !of_split && (located.is_some() || !replaced) => None,
        None => Some(Vec::new()),
    }
}
