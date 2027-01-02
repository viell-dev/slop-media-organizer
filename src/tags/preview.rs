//! What a save does beyond the edits the grid already shows.

use std::{borrow::Cow, collections::BTreeMap};

use super::{
    Field, Fields, InFile, Items, Kept, Metadata, Plan, TagKind, Use,
    custom::{Form, Slot},
    kept::{WRITABLE, marked_names, valid},
    musicians, pictures,
    plan::{matched_key, outcome, same_text},
    split_of, text,
    values::{get, owned},
};
use crate::{subtracks, tr, translation};

/// What a save does to one file that the grid does not show, and the values only the library has.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    /// What the user changed in columns that are not shown. The [records] add it.
    ///
    /// [records]: crate::folder::Records::previews
    pub hidden: Vec<ValueChange>,
    /// The pictures that go and come with an edit of them.
    pub pictures: Vec<SaveChange>,
    /// Lists entered in cells whose tags can only store one value.
    pub joined: Vec<ValueChange>,
    /// Each value that only the library has, and why.
    pub library: Vec<LibraryValue>,
    /// Changes to the file beyond what the user typed.
    pub other: Vec<SaveChange>,
}

/// A tag with other values than before.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValueChange {
    /// The tag that changes.
    pub field: Field,
    /// Its name.
    pub tag: String,
    /// The values it had.
    pub before: Vec<String>,
    /// The values it gets.
    pub after: Vec<String>,
}

/// A marked tag, including one in a hidden column.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LibraryValue {
    /// Tag whose value is marked.
    pub field: Field,
    /// Name of the tag or date part.
    pub tag: String,
    /// Values shown in the editor.
    pub values: Vec<String>,
    /// What the file holds instead.
    pub in_file: Vec<String>,
    /// The reason for the mark.
    pub reason: &'static str,
}

/// A change to metadata as a whole or to one of its fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SaveChange {
    /// Add this kind of metadata.
    Add(TagKind),
    /// Remove this kind of metadata.
    Remove(TagKind),
    /// Convert from one version to another.
    Convert(TagKind, TagKind),
    /// Replace the numbered MP4 genre with its name.
    Mp4Genre,
    /// Change the same subtracks in these other lists, too.
    Subtracks(Vec<String>),
    /// Take out a list of subtracks, as another one has them by then.
    MoveSubtracks {
        /// The list that goes.
        from: String,
        /// The one that has them.
        to: String,
    },
    /// Copy an existing list of subtracks to another field.
    CopySubtracks {
        /// The field that keeps the list.
        from: (TagKind, &'static str),
        /// The field that gets a copy.
        to: (TagKind, &'static str),
    },
    /// Replace the values of one field.
    Field {
        /// Kind of metadata containing the field.
        kind: TagKind,
        /// Tag and its display name, if mapped.
        tag: Option<(Field, String)>,
        /// Native field name.
        key: String,
        /// Values before the save.
        before: Vec<String>,
        /// Values after the save.
        after: Vec<String>,
    },
}

impl Preview {
    /// Without a plan (a failed save or an invalid edit), existing marks still count.
    pub(crate) fn new(
        data: &Metadata,
        edits: &Fields,
        kept: Option<&Kept>,
        plan: Option<&Plan>,
    ) -> Self {
        let mut preview = Self::default();
        if let Some(kept) = kept
            && (!kept.is_empty() || plan.map_or(!edits.is_empty(), |plan| !plan.library.is_empty()))
        {
            preview.library = library(data, edits, kept, plan);
        }
        if let Some(plan) = plan.filter(|plan| plan.writes()) {
            preview.pictures = pictures(data.in_file(), plan);
            preview.other = changes(data.in_file(), edits, plan);
        }
        preview
    }
}

/// Include marks that predate the edits, even if a new setting lets the file take the value now.
fn library(data: &Metadata, edits: &Fields, kept: &Kept, plan: Option<&Plan>) -> Vec<LibraryValue> {
    let file = data.in_file();
    let original = |field| get(&data.fields, field);
    let known = |field| kept.values(field, original(field));
    let value = |field| {
        edits
            .get(&field)
            .map(Vec::as_slice)
            .or_else(|| known(field))
            .unwrap_or_else(|| original(field))
    };
    let mut entries = Vec::new();
    for &field in data.custom.order() {
        let edited = edits.contains_key(&field)
            || field
                .number()
                .is_some_and(|number| edits.contains_key(&number));
        let marked = known(field).is_some() || plan.is_some_and(|p| p.reasons.contains_key(&field));
        if !(marked || plan.is_none() && edited) {
            continue;
        }
        let wanted = value(field);
        if field.is_split()
            && let Some(tag) = field.companion_of()
            && split_of(value(tag), wanted).is_none()
            && !wanted.is_empty()
        {
            continue;
        }
        let (after, reason) = if let Some(plan) = plan {
            let after = InFile {
                tags: plan.tags().unwrap_or(&data.tags),
                ..file
            }
            .values(field);
            (
                owned(&after),
                plan.reasons.get(&field).copied().unwrap_or(WRITABLE),
            )
        } else {
            // A mistake blocks the whole plan. The other cells still have their own marks.
            if edited && !valid(file, field, wanted) {
                continue;
            }
            outcome(file, field, |field| value(field).to_vec())
        };
        let (instead, reason) =
            if !edited && after.join(super::SEPARATOR) == wanted.join(super::SEPARATOR) {
                (original(field), WRITABLE)
            } else {
                (after.as_slice(), reason)
            };
        for tag in marked_names(file.custom, field, wanted, instead) {
            entries.push(LibraryValue {
                field,
                tag: tag.to_owned(),
                values: wanted.to_vec(),
                in_file: instead.to_vec(),
                reason: translation::find(reason),
            });
        }
    }
    entries
}

/// Compare only the kinds of metadata the plan writes. A tag that disappears as a whole gets
/// one entry plus the values that the file loses with it.
fn changes(file: InFile<'_>, edits: &Fields, plan: &Plan) -> Vec<SaveChange> {
    let mut changes = Vec::new();
    let saved = InFile {
        tags: &plan.after,
        ..file
    };
    for step in &plan.steps {
        let at = step.kind.location();
        // An edit of the pictures has a list of its own.
        let is_listed = |key: &str| step.pictures.is_some() && pictures::pictured(at, key);
        let before = file.tags.get(at);
        let after = plan.after.get(at);
        let Some((kind, items)) = after else {
            if let Some((old, before)) = before {
                changes.push(SaveChange::Remove(old));
                for (key, values) in before.iter().filter(|(key, _)| !is_listed(key)) {
                    fields(&mut changes, file, edits, old, key, (&values, &[]), saved);
                }
            }
            continue;
        };
        let Some((old, before)) = before else {
            changes.push(SaveChange::Add(kind));
            for (key, values) in items.iter().filter(|(key, _)| !is_listed(key)) {
                fields(&mut changes, file, edits, kind, key, (&[], &values), saved);
            }
            continue;
        };
        // The reader already presents a numbered genre under its new key, with the name.
        // There is no field move to report if the save removes the genre instead.
        if old == TagKind::Mp4Gnre && kind == TagKind::Mp4 {
            if items.contains("©gen") {
                changes.push(SaveChange::Mp4Genre);
            }
        } else if old != kind {
            changes.push(SaveChange::Convert(old, kind));
        }
        if before == items {
            continue;
        }
        let mut previous = previous_items(before, old, kind, items);
        for (key, values) in items.iter() {
            let was = previous.remove(key).unwrap_or_default();
            if was != values && !is_listed(key) {
                fields(&mut changes, file, edits, kind, key, (&was, &values), saved);
            }
        }
        for (key, was) in previous {
            if !is_listed(&key) {
                fields(&mut changes, file, edits, old, &key, (&was, &[]), saved);
            }
        }
    }
    if let Some([from, to]) = plan.copied_list {
        changes.push(SaveChange::CopySubtracks { from, to });
    }
    changes
}

/// The pictures that go and come with an edit, by the field that has them.
fn pictures(file: InFile<'_>, plan: &Plan) -> Vec<SaveChange> {
    let mut changes = Vec::new();
    for step in &plan.steps {
        let Some(list) = &step.pictures else {
            continue;
        };
        let at = step.kind.location();
        let (gone, new) = list.difference();
        let mut fields = BTreeMap::<_, [Vec<String>; 2]>::new();
        for (side, pictures) in [gone, new].into_iter().enumerate() {
            for picture in pictures {
                let key = picture.key(at).unwrap_or_default();
                fields.entry(key).or_default()[side].push(picture.about_in(at));
            }
        }
        let name = file.custom.display_name(Field::Pictures);
        if let Some(attached) = &file.tags.attached {
            let losses = attached.losses(list);
            if !losses.is_empty() {
                changes.push(SaveChange::Field {
                    kind: step.kind,
                    tag: None,
                    key: tr!("Tags about pictures").to_owned(),
                    before: losses,
                    after: Vec::new(),
                });
            }
        }
        let fields = fields.into_iter();
        changes.extend(fields.map(|(key, [before, after])| {
            SaveChange::Field {
                kind: step.kind,
                tag: Some((Field::Pictures, name.to_owned())),
                key: if at.is_matroska() {
                    tr!("Attachments")
                } else {
                    key
                }
                .to_owned(),
                before,
                after,
            }
        }));
    }
    changes
}

/// Match renamed frames across versions without converting the old values.
fn previous_items<'a>(
    before: &'a Items,
    old: TagKind,
    kind: TagKind,
    after: &'a Items,
) -> BTreeMap<Cow<'a, str>, Vec<&'a str>> {
    let mut previous = BTreeMap::<_, Vec<_>>::new();
    for (key, values) in before.iter() {
        if musicians::merge(key, old, kind) {
            for item in values {
                let (role, name) = musicians::credit(item);
                // Those who are not there any more go from their own list.
                let (key, text) = if musicians::credited(after, item) {
                    (role.into(), name)
                } else {
                    (key.into(), item)
                };
                previous.entry(key).or_default().push(text);
            }
            continue;
        }
        let name = matched_key(key, old, kind, before, Some(after));
        previous.entry(name).or_default().extend(values);
    }
    previous
}

/// A number and its total can share one key, as can different kinds of release information.
fn fields(
    changes: &mut Vec<SaveChange>,
    file: InFile<'_>,
    edits: &Fields,
    kind: TagKind,
    key: &str,
    (before, after): (&[&str], &[&str]),
    saved: InFile<'_>,
) {
    let removed = saved.tags.get(kind.location()).is_none();
    let added = file.tags.get(kind.location()).is_none();
    let mut owners = file.custom.owners(kind, key).peekable();
    // A description never counts as a value, even if a tag has that exact text.
    // These items can disappear, but a save never creates or edits one.
    if file
        .tags
        .get(kind.location())
        .is_some_and(|(_, items)| !items.descriptions(kind.location(), key).is_empty())
    {
        if after.is_empty() {
            changes.push(SaveChange::Field {
                kind,
                key: key.to_owned(),
                tag: owners
                    .next()
                    .map(|(field, _)| (field, file.custom.display_name(field).to_owned())),
                before: owned(&raw(before)),
                after: Vec::new(),
            });
        }
        return;
    }
    // The songs in the list have cells of their own, and the text of all of it helps nobody.
    let is_list = owners
        .peek()
        .is_none_or(|(field, _)| *field == Field::Subtracks);
    if is_list && (owners.peek().is_some() || subtracks::is_source(kind.location(), key)) {
        if !after.is_empty() {
            return;
        }
        if let Some(list) = file.list_of_subtracks(kind, key) {
            // One that moves is listed by what moves it.
            if list.usage != Use::Take {
                let name = file.custom.display_name(Field::Subtracks);
                changes.push(SaveChange::Field {
                    kind,
                    key: key.to_owned(),
                    tag: Some((Field::Subtracks, name.to_owned())),
                    before: subtracks::lines(&list, file.custom),
                    after: Vec::new(),
                });
            }
            return;
        }
    }
    let mut push = |field: Option<Field>, before: &[Cow<'_, str>], after: &[Cow<'_, str>]| {
        if removed && retained(saved, field, key, before) {
            return;
        }
        changes.push(SaveChange::Field {
            kind,
            key: key.to_owned(),
            tag: field.map(|field| (field, file.custom.display_name(field).to_owned())),
            before: owned(before),
            after: owned(after),
        });
    };
    if owners.peek().is_none() {
        let shown = |texts| musicians::shown(key, texts);
        push(None, &shown(before), &shown(after));
    }
    for (field, slot) in owners {
        let stars = matches!(slot.form, Form::Rating(_)).then(|| text::read(kind, slot, after));
        let before = decoded(file, kind, slot, before);
        let after = decoded(saved, kind, slot, after);
        let exact = edits
            .get(&field)
            .is_some_and(|values| same_text(stars.as_ref().unwrap_or(&after), values));
        // The cell shows only the first line. Include even the exact edit of a lyrics field.
        let lyrics = field == Field::Lyrics || slot.key.lyrics();
        if before == after || !lyrics && (exact || added && file.values(field) == after) {
            continue;
        }
        push(Some(field), &before, &after);
    }
}

fn raw<'a>(texts: &[&'a str]) -> Vec<Cow<'a, str>> {
    texts.iter().copied().map(Cow::Borrowed).collect()
}

/// Preserve every item of an ordinary text field. Interpret encoded fields in the context
/// of the file on the same side of the change, including the artist of a split with bars.
fn decoded<'a>(
    file: InFile<'a>,
    kind: TagKind,
    slot: &Slot,
    texts: &[&'a str],
) -> Vec<Cow<'a, str>> {
    if matches!(slot.form, Form::Text | Form::Date | Form::Rating(_)) {
        return raw(texts);
    }
    let decoded = text::decode(kind, slot, texts, |field| file.values(field));
    if decoded.is_empty() && !texts.is_empty() {
        // Keep an unreadable value visible on removal, just once for a shared release key.
        match slot.form {
            Form::R128 | Form::Bars => return raw(texts),
            Form::Release(Field::ReleaseType)
                if texts.iter().all(|v| text::release(v).is_none()) =>
            {
                return raw(texts);
            }
            _ => {}
        }
    }
    decoded
}

/// A different value of the same tag elsewhere does not account for the one that disappears.
fn retained(saved: InFile<'_>, field: Option<Field>, key: &str, before: &[Cow<'_, str>]) -> bool {
    let Some(field) = field else {
        return before
            .iter()
            .all(|value| super::plan::has(saved.tags, key, |v| v == *value));
    };
    let mut remaining = Vec::new();
    for slot in saved.custom.slots(field) {
        let values = saved.stored(slot);
        if values == before
            || values.len() != before.len()
                && !values.is_empty()
                && values.join(super::SEPARATOR) == before.join(super::SEPARATOR)
        {
            return true;
        }
        remaining.extend(values);
    }
    before.iter().all(|v| remaining.contains(v))
}
