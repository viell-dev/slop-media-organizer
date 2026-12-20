//! Values that the library keeps for a file, as the file cannot hold them.

use std::{borrow::Cow, collections::BTreeMap};

use super::{
    Custom, DatePart, Error, Field, Fields, Items, Metadata, Refusal, SEPARATOR, TagKind, Use,
    date,
    native::{can_clear, field_values, left_in, owned, pairs},
    split::{self, Edit},
};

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

/// The values that only the library has for a file, by field.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Kept(BTreeMap<Field, KeptValue>);

impl Kept {
    /// The fields with a value that counts, given what the file has for a field.
    fn fields<Text: AsRef<str>>(
        &self,
        in_file: impl Fn(Field) -> Vec<Text>,
    ) -> impl Iterator<Item = Field> {
        let fields = self.0.keys().copied();
        fields.filter(move |&field| self.values(field, &in_file(field)).is_some())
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
        let mut splits = self.0[&field].values.iter();
        splits.all(|split| split::Split::new(split).is_some_and(|split| split.is_of(&text)))
    }

    /// The values of a field that only the library has, if the file has `in_file`. When another
    /// program has given the file other values since, those count instead.
    #[must_use]
    pub fn values(&self, field: Field, in_file: &[impl AsRef<str>]) -> Option<&[String]> {
        let kept = self.0.get(&field)?;
        let in_file = in_file.iter().map(AsRef::as_ref);
        let same = in_file.len() == 0 || in_file.eq(kept.in_file.iter());
        same.then_some(&kept.values)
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
        let kept = order.filter(|field| self.0.contains_key(field) && self.fits(**field, &in_file));
        let names = kept.flat_map(|&field| {
            let in_file = in_file(field);
            let Some(values) = self.values(field, &in_file) else {
                return Vec::new();
            };
            let (values, in_file) = (joined(values), joined(&in_file));
            if adds(field, None, &values, &in_file) {
                return vec![custom.name(field)];
            }
            let parts = DatePart::ALL.into_iter().filter(|_| field.is_date());
            let parts = parts.filter(|part| adds(field, Some(*part), &values, &in_file));
            parts.map(|part| field.part_title(part)).collect()
        });
        // The index can have values for a custom tag that an earlier build has removed.
        let names: Vec<_> = names.filter(|name| !name.is_empty()).collect();
        names.join(SEPARATOR)
    }

    /// What to know about the values of a field, or about one part of its date, if only the library
    /// has them, for a file whose tag has these items.
    #[must_use]
    pub fn remark(
        &self,
        (field, part): (Field, Option<DatePart>),
        tag: TagKind,
        items: &Items,
        custom: &Custom,
    ) -> Option<String> {
        let in_file = field_values(tag, items, field, custom);
        let values = self.values(field, &in_file)?;
        adds(field, part, &joined(values), &joined(&in_file))
            .then(|| only_kept(field, &why_kept(tag, items, field, values, custom)))
    }

    /// Take the changes of a save.
    pub fn apply(&mut self, changes: KeptChanges) {
        for (field, value) in changes {
            match value {
                Some(value) => self.0.insert(field, value),
                None => self.0.remove(&field),
            };
        }
    }
}

impl FromIterator<(Field, KeptValue)> for Kept {
    fn from_iter<T: IntoIterator<Item = (Field, KeptValue)>>(values: T) -> Self {
        Self(values.into_iter().collect())
    }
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

/// What to know about the value of a field, or about one part of its date, if a file whose tag has
/// these items cannot hold it. `after` gives the values of a field as edits leave them.
pub fn remark_on_edit(
    (field, part): (Field, Option<DatePart>),
    after: impl Fn(Field) -> Vec<String>,
    tag: TagKind,
    items: &Items,
    custom: &Custom,
) -> Option<String> {
    let values = after(field);
    let alone = number_before(tag, field).is_some_and(|number| after(number).is_empty());
    let in_file = if alone {
        Vec::new()
    } else {
        left(tag, items, field, &values, custom)
    };
    adds(field, part, &joined(&values), &joined(&in_file))
        .then(|| only_kept(field, &why_kept(tag, items, field, &values, custom)))
}

/// The number without which such a tag has no place for a total.
pub fn number_before(tag: TagKind, total: Field) -> Option<Field> {
    let pair = pairs(tag.location())
        .iter()
        .find(|(_, field)| *field == total);
    pair.filter(|_| tag.numbers_totals()).map(|pair| pair.0)
}

fn needs_number(tag: TagKind) -> Cow<'static, str> {
    format!("{} has a total only together with its number", tag.name()).into()
}

/// What an edit to `values` stores in a file whose tag has a place for the field.
fn fitting(
    tag: TagKind,
    items: &Items,
    field: Field,
    values: &[String],
    custom: &Custom,
) -> Vec<String> {
    if no_room(tag, items, field, values, custom).is_none() {
        return values.to_vec();
    }
    let fitting = match values {
        [value] => tag.fitting(field, value, custom),
        _ => None,
    };
    fitting.into_iter().collect()
}

/// What a file whose tag has these items has for a field after an edit to `values`.
fn left(
    tag: TagKind,
    items: &Items,
    field: Field,
    values: &[String],
    custom: &Custom,
) -> Vec<String> {
    if !tag.has_place(items, field, custom) {
        return owned(&field_values(tag, items, field, custom));
    }
    let stored = fitting(tag, items, field, values, custom);
    if stored.is_empty() {
        owned(&left_in(tag, items, field, custom))
    } else {
        stored
    }
}

/// What to know about a value that only the library has, given why.
fn only_kept(field: Field, reason: &str) -> String {
    if field.is_split() {
        format!("The split is only in the library: {reason}")
    } else {
        format!("Only in the library: {reason}")
    }
}

/// Why a tag with these items cannot hold values that are no mistakes, or `None` if it can.
fn no_room(
    tag: TagKind,
    items: &Items,
    field: Field,
    values: &[impl AsRef<str>],
    custom: &Custom,
) -> Option<Cow<'static, str>> {
    if !tag.has_place(items, field, custom) {
        let name = tag.name();
        let chosen = tag
            .location()
            .and_then(|location| custom.chosen(field, location));
        // Those that are only read come last.
        let first = chosen.map(|keys| keys.first().map(|key| key.usage));
        let reason = match first {
            // It can still have a field that other programs use.
            None if field.is_split() => format!("{name} has no place for it"),
            None => format!("{name} has no place for this tag"),
            Some(None) => format!("The settings give this tag no field in {name}"),
            Some(Some(Use::Read)) => {
                format!("The fields of this tag in {name} are set to read only")
            }
            Some(Some(_)) => {
                format!("The fields of this tag in {name} are not set to write new ones")
            }
        };
        return Some(reason.into());
    }
    let mut refusals = values
        .iter()
        .filter_map(|value| tag.refusal(field, value.as_ref(), custom));
    refusals.find_map(|refusal| match refusal {
        Refusal::NoRoom(reason) => Some(reason.into()),
        Refusal::Mistake(_) => None,
    })
}

/// Why clearing a tag leaves a value in a file.
const READ_ONLY: &str = "The file still has a value in a field that is read only";

/// Why only the library has values that it keeps for a file with such a tag.
fn why_kept(
    tag: TagKind,
    items: &Items,
    field: Field,
    values: &[impl AsRef<str>],
    custom: &Custom,
) -> Cow<'static, str> {
    if values.is_empty() {
        return READ_ONLY.into();
    }
    no_room(tag, items, field, values, custom).unwrap_or_else(|| {
        if number_before(tag, field).is_some() {
            needs_number(tag)
        } else {
            "The file can hold it by now, and gets it when its tags are saved again".into()
        }
    })
}

/// The edits of a file, divided into what it can hold and what only the library can.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Divided {
    /// What changes in the file. No values clear a field.
    pub file: Fields,
    /// What changes in the library.
    pub library: KeptChanges,
}

/// Divide the edits of a file for which the library has `kept`. Without that it does not have the
/// file, which has to take all of them.
///
/// The file gets what it can hold of a value that only the library can keep, such as the year of a
/// date, and otherwise loses its old one, which the edit has replaced. A value that the library
/// kept goes into the file with the next edit after the file can hold it.
///
/// The split of a text goes when the text becomes another one and no other split comes with it. The
/// file only gets the split of a text that it has, and also tells other programs the names in that.
///
/// # Errors
/// Returns an error if a value is a mistake, which neither of them takes, or if the file would show
/// another value instead of none and the library cannot keep that it has none.
pub fn divide(data: &Metadata, edits: &Fields, kept: Option<&Kept>) -> Result<Divided, Error> {
    let (tag, items, custom) = (data.tag, &data.items, &data.custom);
    for (field, values) in edits {
        for value in values {
            if let Some(Refusal::Mistake(reason)) = tag.refusal(*field, value, custom) {
                return Err(Error::invalid(*field, reason));
            }
        }
    }
    let in_file = |field| data.fields.get(&field).map_or(&[][..], Vec::as_slice);
    let none = Kept::default();
    let known = kept.unwrap_or(&none);
    let mut fields = edits.clone();
    let mut before = data.fields.clone();
    let mut divided = Divided::default();
    for field in known.fields(|field| in_file(field).to_vec()) {
        if known.fits(field, &|field| in_file(field).to_vec()) {
            let values = &known.0[&field].values;
            fields.entry(field).or_insert_with(|| values.clone());
            before.insert(field, values.clone());
        } else {
            divided.library.insert(field, None);
        }
    }
    split::follow(&mut fields, &before);
    if kept.is_none() {
        if let Some((field, reason)) = uncleared(data, &fields) {
            return Err(Error::invalid(field, reason));
        }
        divided.file.clone_from(&fields);
        // One that is only read can stay, as it does not fit the new text.
        divided.file.retain(|&field, values| {
            !field.is_split() || !values.is_empty() || can_clear(tag, items, field, custom)
        });
    } else {
        for (&field, values) in &fields {
            let of_file = split_in_file(field, &fields, data);
            let asked = of_file.as_ref().unwrap_or(values);
            if tag.has_place(items, field, custom) {
                let stored = fitting(tag, items, field, asked, custom);
                divided.file.insert(field, stored);
            }
            let in_file = left(tag, items, field, asked, custom);
            let value = (*values != in_file).then(|| KeptValue {
                values: values.clone(),
                in_file,
            });
            divided.library.insert(field, value);
        }
        if tag.numbers_totals() {
            divided.keep_totals(data);
        }
        divided.file.retain(|&field, values| {
            in_file(field) != *values
                && (!values.is_empty() || can_clear(tag, items, field, custom))
        });
        divided
            .library
            .retain(|field, value| known.0.get(field) != value.as_ref());
    }
    let library = Edit {
        edits: &fields,
        before: &before,
    };
    let names = split::names_after(edits, library, data, &divided.file);
    divided.file.extend(names);
    Ok(divided)
}

/// The split that a file is to have if only the library gets the text of the edited one, which is no
/// split of what the file has instead. This is the one that it has, unless its text changes too.
fn split_in_file(split: Field, edits: &Fields, data: &Metadata) -> Option<Vec<String>> {
    let text = split.companion_of()?;
    let values = edits.get(&text)?;
    let in_file = left(data.tag, &data.items, text, values, &data.custom);
    if in_file == *values {
        return None;
    }
    let mut stored = data.fields.get(&split).cloned().unwrap_or_default();
    stored.retain(|stored| split::names(&in_file, &[stored]).is_some());
    Some(stored)
}

/// The first field that edits clear and that the file would still show a value for, with the reason.
/// Only the library can keep that it has none.
pub fn uncleared(data: &Metadata, edits: &Fields) -> Option<(Field, &'static str)> {
    let cleared = edits.iter().filter(|(_, values)| values.is_empty());
    let mut remaining = cleared.filter(|&(&field, _)| {
        let left = left_in(data.tag, &data.items, field, &data.custom);
        match field.companion_of() {
            Some(text) => {
                let edited = edits.get(&text).or_else(|| data.fields.get(&text));
                split::names(edited.map_or(&[], Vec::as_slice), &left).is_some()
            }
            None => !left.is_empty(),
        }
    });
    remaining.next().map(|(&field, _)| (field, READ_ONLY))
}

impl Divided {
    /// Keep the totals that would be without a number in the file.
    fn keep_totals(&mut self, data: &Metadata) {
        for &(number, total) in pairs(data.tag.location()) {
            if !self.file.contains_key(&number) && !self.file.contains_key(&total) {
                continue;
            }
            let after = |field| self.file.get(&field).or_else(|| data.fields.get(&field));
            if after(number).is_some_and(|number| !number.is_empty()) {
                continue;
            }
            if let Some(values) = after(total).filter(|total| !total.is_empty()).cloned() {
                self.file.insert(total, Vec::new());
                let in_file = Vec::new();
                self.library
                    .insert(total, Some(KeptValue { values, in_file }));
            }
        }
    }
}
