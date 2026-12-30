//! Values that the library keeps for a file, as the file cannot hold them.

use std::{borrow::Cow, collections::BTreeMap};

use super::{
    Custom, DatePart, Field, Fields, InFile, SEPARATOR, date,
    plan::outcome,
    split,
    values::{get, owned},
};
use crate::{subtracks::KeptSong, tr, tr_mark, translation};

/// A value that only the library has.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeptValue {
    /// The values of the field. There are none if it was cleared in the library alone.
    pub values: Vec<String>,
    /// What the file has instead, such as the year of a date.
    pub in_file: Vec<String>,
}

/// What the library is to keep for fields, or `None` for those it has nothing for any more.
pub type KeptChanges = BTreeMap<Field, Option<KeptValue>>;

/// The values that only the library has for a file and for the songs within it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Kept {
    /// Those of the file, by field.
    fields: BTreeMap<Field, KeptValue>,
    songs: Vec<KeptSong>,
}

impl Kept {
    /// The songs in the file for which the library has values, in the order in which they are heard.
    /// They can be ones that the file does not have any more.
    #[must_use]
    pub fn songs(&self) -> &[KeptSong] {
        &self.songs
    }

    /// Have these values for the songs in the file. Those without any are left out.
    pub fn set_songs(&mut self, mut songs: Vec<KeptSong>) {
        songs.retain(|song| !song.kept.is_empty());
        songs.sort_by_key(|song| song.part.start);
        self.songs = songs;
    }

    /// Forget the values of these fields, but for those of the songs.
    pub(crate) fn forget(&mut self, fields: impl Fn(Field) -> bool) {
        self.fields.retain(|&field, _| !fields(field));
    }

    /// Whether something other than a split of a text that has changed since is kept for a field.
    fn fits<Text: AsRef<str>>(&self, field: Field, in_file: &impl Fn(Field) -> Vec<Text>) -> bool {
        let Some(tag) = field.companion_of() else {
            return true;
        };
        let text = in_file(tag);
        let text = match self.values(tag, &text) {
            Some(values) => joined(values),
            None => joined(&text),
        };
        let mut splits = self.fields[&field].values.iter();
        splits.all(|split| split::Split::new(split).is_some_and(|split| split.is_of(&text)))
    }

    /// The values of a field that only the library has, if the file has `in_file`. When another
    /// program has given the file other values since, those count instead. The same ones in another
    /// order do not, as an upgraded index may not know the order until the file is read again.
    #[must_use]
    pub fn values(&self, field: Field, in_file: &[impl AsRef<str>]) -> Option<&[String]> {
        let kept = self.fields.get(&field)?;
        let mut in_file: Vec<_> = in_file.iter().map(AsRef::as_ref).collect();
        let mut known: Vec<_> = kept.in_file.iter().map(String::as_str).collect();
        in_file.sort_unstable();
        known.sort_unstable();
        (in_file.is_empty() || in_file == known).then_some(&kept.values)
    }

    /// The names of the tags with a value that counts, given what the file has for a field. A date
    /// that does not show it has the names of the parts that do.
    #[must_use]
    pub fn names<Text: AsRef<str>>(
        &self,
        in_file: impl Fn(Field) -> Vec<Text>,
        custom: &Custom,
    ) -> String {
        let order = custom.order().iter();
        let kept =
            order.filter(|field| self.fields.contains_key(field) && self.fits(**field, &in_file));
        let names = kept.flat_map(|&field| {
            let in_file = in_file(field);
            let Some(values) = self.values(field, &in_file) else {
                return Vec::new();
            };
            marked_names(custom, field, values, &in_file)
        });
        // The index can have values for a custom tag that an earlier build has removed.
        let names: Vec<_> = names.filter(|name| !name.is_empty()).collect();
        names.join(SEPARATOR)
    }

    /// What to know about the values of a field, or about one part of its date, if only the library
    /// has them.
    #[must_use]
    pub fn remark(
        &self,
        (field, part): (Field, Option<DatePart>),
        file: InFile<'_>,
    ) -> Option<String> {
        let in_file = file.values(field);
        let values = self.values(field, &in_file)?;
        if !adds(field, part, &joined(values), &joined(&in_file)) {
            return None;
        }
        let value = |other: Field| {
            let in_file = file.values(other);
            let kept = self.values(other, &in_file);
            kept.map_or_else(|| owned(&in_file), <[String]>::to_vec)
        };
        let (after, reason) = outcome(file, field, value);
        let reason = if after.join(SEPARATOR) == values.join(SEPARATOR) {
            WRITABLE
        } else {
            reason
        };
        Some(only_kept(field, reason))
    }

    /// The values that the library shows for a file with these, and the fields whose values no
    /// longer count, as they are splits of a text that has changed since.
    pub(super) fn shown<'a>(&self, in_file: &'a Fields) -> (Cow<'a, Fields>, Vec<Field>) {
        let mut shown = Cow::Borrowed(in_file);
        let mut forgotten = Vec::new();
        let of = |field| get(in_file, field).to_vec();
        for &field in self.fields.keys() {
            let Some(values) = self.values(field, get(in_file, field)) else {
                continue;
            };
            if self.fits(field, &of) {
                shown.to_mut().insert(field, values.to_vec());
            } else {
                forgotten.push(field);
            }
        }
        (shown, forgotten)
    }

    /// Stay in place of what a file has for a field, if that changes with the definitions from
    /// `before` to `after`, as no other program has changed it. Returns what is kept in another way
    /// now.
    pub fn follow(&mut self, before: InFile<'_>, after: InFile<'_>) -> KeptChanges {
        let changes = self.fields.iter().filter_map(|(&field, kept)| {
            let (old, new) = (before.values(field), after.values(field));
            self.values(field, &old)?;
            let follows = old != new && kept.in_file != new;
            let value = || KeptValue {
                values: kept.values.clone(),
                in_file: owned(&new),
            };
            follows.then(|| (field, Some(value())))
        });
        let changes: KeptChanges = changes.collect();
        self.apply(changes.clone());
        changes
    }

    /// What is kept for a field, whether it counts or not.
    pub(crate) fn get(&self, field: Field) -> Option<&KeptValue> {
        self.fields.get(&field)
    }

    /// What is kept for each field of the file, whether it counts or not.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (Field, &KeptValue)> {
        self.fields.iter().map(|(&field, kept)| (field, kept))
    }

    /// Whether nothing is kept, for the songs neither.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.songs.is_empty()
    }

    /// Take the changes of a save.
    pub fn apply(&mut self, changes: KeptChanges) {
        for (field, value) in changes {
            match value {
                Some(value) => self.fields.insert(field, value),
                None => self.fields.remove(&field),
            };
        }
    }
}

impl FromIterator<(Field, KeptValue)> for Kept {
    fn from_iter<T: IntoIterator<Item = (Field, KeptValue)>>(values: T) -> Self {
        Self {
            fields: values.into_iter().collect(),
            songs: Vec::new(),
        }
    }
}

pub(super) const WRITABLE: &str =
    tr_mark!("The file can hold it by now, and gets it when its tags are saved again");

/// The same marks as in the grid, naming only the affected parts if the date looks unchanged.
pub(super) fn marked_names<'a>(
    custom: &'a Custom,
    field: Field,
    values: &[String],
    in_file: &[impl AsRef<str>],
) -> Vec<&'a str> {
    let (values, in_file) = (joined(values), joined(in_file));
    if adds(field, None, &values, &in_file) {
        return vec![custom.display_name(field)];
    }
    let parts = DatePart::ALL.into_iter().filter(|_| field.is_date());
    let parts = parts.filter(|part| adds(field, Some(*part), &values, &in_file));
    parts.map(|part| field.display_part_name(part)).collect()
}

/// Whether a column for a field, or for one part of its date, shows something else of the values
/// that the library has than of those in the file.
fn adds(field: Field, part: Option<DatePart>, library: &str, in_file: &str) -> bool {
    let read: fn(&str) -> Option<&str> = match part {
        Some(part) => part.read(),
        None if field.is_date() => |date| Some(date::shown(date)),
        None => |value| Some(value),
    };
    read(library).unwrap_or_default() != read(in_file).unwrap_or_default()
}

fn joined(values: &[impl AsRef<str>]) -> String {
    let values: Vec<_> = values.iter().map(AsRef::as_ref).collect();
    values.join(SEPARATOR)
}

/// Invalid edits are refused altogether, so the library cannot keep them either.
pub(super) fn valid(file: InFile<'_>, field: Field, values: &[String]) -> bool {
    values
        .iter()
        .all(|value| super::text::mistake(file, field, value).is_none())
}

/// What to know about the value of a field, or about one part of its date, if the file cannot hold
/// it. `after` gives the values of a field as edits leave them.
pub fn remark_on_edit(
    (field, part): (Field, Option<DatePart>),
    after: impl Fn(Field) -> Vec<String>,
    file: InFile<'_>,
) -> Option<String> {
    let values = after(field);
    if !valid(file, field, &values) {
        return None;
    }
    let (in_file, reason) = outcome(file, field, after);
    adds(field, part, &joined(&values), &joined(&in_file)).then(|| only_kept(field, reason))
}

/// What to know about a value that only the library has, given why.
pub(crate) fn only_kept(field: Field, reason: &'static str) -> String {
    let reason = translation::find(reason);
    if field.is_split() {
        tr!(
            // Translators: A split records where one value ends and another begins in a tag.
            "The split is only in the library: {reason}",
            reason
        )
    } else {
        tr!("Only in the library: {reason}", reason)
    }
}
