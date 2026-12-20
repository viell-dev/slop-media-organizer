//! Values that the library keeps for a file, as the file cannot hold them.

use std::{borrow::Cow, collections::BTreeMap};

use super::{
    Custom, DatePart, Error, Field, Fields, Metadata, Refusal, SEPARATOR, TagKind, date,
    native::PAIRS,
};

/// A value that only the library has.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeptValue {
    /// The values of the field.
    pub values: Vec<String>,
    /// What the file got instead, such as the year of a date.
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
        let names = self.0.keys().flat_map(|&field| {
            let in_file = in_file(field);
            let values = self.values(field, &in_file).unwrap_or_default();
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
    /// has them, for a file with such a tag that has `in_file`.
    #[must_use]
    pub fn remark(
        &self,
        (field, part): (Field, Option<DatePart>),
        in_file: &[impl AsRef<str>],
        tag: TagKind,
        custom: &Custom,
    ) -> Option<String> {
        let values = self.values(field, in_file)?;
        adds(field, part, &joined(values), &joined(in_file))
            .then(|| only_kept(&why_kept(tag, field, values, custom)))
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

/// Whether a column for a field, or for one part of its date, shows something of the values that
/// the library has, and not the same of those in the file.
fn adds(field: Field, part: Option<DatePart>, library: &str, in_file: &str) -> bool {
    let read: fn(&str) -> Option<&str> = match part {
        Some(part) => part.read(),
        None if field.is_date() => |date| Some(date::shown(date)),
        None => |value| Some(value),
    };
    let shown = read(library).unwrap_or_default();
    !shown.is_empty() && shown != read(in_file).unwrap_or_default()
}

fn joined(values: &[impl AsRef<str>]) -> String {
    let values: Vec<_> = values.iter().map(AsRef::as_ref).collect();
    values.join(SEPARATOR)
}

/// What to know about the value of a field, or about one part of its date, if a file with such a tag
/// cannot hold it. `after` gives the values of a field as edits leave them.
pub fn remark_on_edit(
    (field, part): (Field, Option<DatePart>),
    after: impl Fn(Field) -> Vec<String>,
    tag: TagKind,
    custom: &Custom,
) -> Option<String> {
    let values = after(field);
    let alone = || number_before(tag, field).is_some_and(|number| after(number).is_empty());
    let reason =
        no_room(tag, field, &values, custom).or_else(|| alone().then(|| needs_number(tag)))?;
    let in_file = fitting(tag, field, &values, custom);
    adds(field, part, &joined(&values), &joined(&in_file)).then(|| only_kept(&reason))
}

/// The number without which such a tag has no place for a total.
pub fn number_before(tag: TagKind, total: Field) -> Option<Field> {
    let pair = PAIRS.iter().find(|(_, field)| *field == total);
    pair.filter(|_| tag.numbers_totals()).map(|pair| pair.0)
}

fn needs_number(tag: TagKind) -> Cow<'static, str> {
    format!("{} has a total only together with its number", tag.name()).into()
}

/// What a file with such a tag gets of values that it cannot hold.
fn fitting(tag: TagKind, field: Field, values: &[String], custom: &Custom) -> Vec<String> {
    let fitting = match values {
        [value] if tag.supports(field, custom) => tag.fitting(field, value, custom),
        _ => None,
    };
    fitting.into_iter().collect()
}

/// What to know about a value that only the library has, given why.
fn only_kept(reason: &str) -> String {
    format!("Only in the library: {reason}")
}

/// Why a tag cannot hold values that are no mistakes, or `None` if it can.
fn no_room(
    tag: TagKind,
    field: Field,
    values: &[impl AsRef<str>],
    custom: &Custom,
) -> Option<Cow<'static, str>> {
    if custom.is_unstored(field) {
        return Some("This custom tag has no fields in files".into());
    }
    if !tag.supports(field, custom) {
        return Some(format!("{} has no place for this tag", tag.name()).into());
    }
    let mut refusals = values
        .iter()
        .filter_map(|value| tag.refusal(field, value.as_ref(), custom));
    refusals.find_map(|refusal| match refusal {
        Refusal::NoRoom(reason) => Some(reason.into()),
        Refusal::Mistake(_) => None,
    })
}

/// Why only the library has values that it keeps for a file with such a tag.
fn why_kept(
    tag: TagKind,
    field: Field,
    values: &[impl AsRef<str>],
    custom: &Custom,
) -> Cow<'static, str> {
    no_room(tag, field, values, custom).unwrap_or_else(|| {
        if number_before(tag, field).is_some() {
            needs_number(tag)
        } else {
            "The file can hold it by now, and gets it when its tags are saved again".into()
        }
    })
}

/// The edits of a file, divided into what it can hold and what only the library can.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Split {
    /// What changes in the file. No values clear a field.
    pub file: Fields,
    /// What changes in the library.
    pub library: KeptChanges,
}

/// Divide the edits of a file for which the library has `kept`.
///
/// The file gets what it can hold of a value that only the library can keep, such as the year of a
/// date, and otherwise loses its old one, which the edit has replaced. A value that the library
/// kept goes into the file with the next edit after the file can hold it.
///
/// # Errors
/// Returns an error if a value is a mistake, which neither of them takes.
pub fn split(data: &Metadata, edits: &Fields, kept: &Kept) -> Result<Split, Error> {
    let (tag, custom) = (data.tag, &data.custom);
    for (field, values) in edits {
        for value in values {
            if let Some(Refusal::Mistake(reason)) = tag.refusal(*field, value, custom) {
                return Err(Error::invalid(*field, reason));
            }
        }
    }
    let in_file = |field| data.fields.get(&field).map_or(&[][..], Vec::as_slice);
    let mut fields = edits.clone();
    for field in kept.fields(|field| in_file(field).to_vec()) {
        let values = &kept.0[&field].values;
        fields.entry(field).or_insert_with(|| values.clone());
    }
    let mut split = Split::default();
    for (field, values) in fields {
        if !values.is_empty() && no_room(tag, field, &values, custom).is_some() {
            split.keep(data, field, values);
        } else {
            split.library.insert(field, None);
            if tag.supports(field, custom) {
                split.file.insert(field, values);
            }
        }
    }
    if tag.numbers_totals() {
        split.keep_totals(data);
    }
    split
        .file
        .retain(|field, values| in_file(*field) != *values);
    split
        .library
        .retain(|field, value| kept.0.get(field) != value.as_ref());
    Ok(split)
}

impl Split {
    /// Keep values in the library, and leave what fits of them in the file.
    fn keep(&mut self, data: &Metadata, field: Field, values: Vec<String>) {
        let (tag, custom) = (data.tag, &data.custom);
        let in_file = fitting(tag, field, &values, custom);
        if tag.supports(field, custom) {
            self.file.insert(field, in_file.clone());
        }
        let value = KeptValue { values, in_file };
        self.library.insert(field, Some(value));
    }

    /// Keep the totals that would be without a number in the file.
    fn keep_totals(&mut self, data: &Metadata) {
        for (number, total) in PAIRS {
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
