//! The values of the fields that a file has, found through the keys of each.

use std::borrow::Cow;

use super::{
    Custom, Field, Fields, Format, Location, NativeKey, Split, TagKind, Tags, Use,
    custom::{Form, Slot},
    text::{self, names, read, texts},
};

/// The metadata of a file, with the definitions that say what it means.
#[derive(Clone, Copy, Debug)]
pub struct InFile<'a> {
    /// The format of the file.
    pub format: Format,
    /// What the file has.
    pub tags: &'a Tags,
    /// The keys of each field, and what the app does with the metadata.
    pub custom: &'a Custom,
}

/// What a file has under one of the keys of a field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Stored {
    /// The key, with what the app does with it.
    pub key: NativeKey,
    /// Its values, without empty ones.
    pub values: Vec<String>,
    /// Whether the field has its value from here.
    pub shown: bool,
}

/// What the app does with a key in metadata with another use. Only what the app writes can be
/// changed item by item, and nothing is added to metadata that is only updated. Such metadata can be
/// there for one purpose, such as an APE tag with nothing but `ReplayGain`.
pub(super) const fn within(metadata: Use, key: Use) -> Use {
    match (metadata, key) {
        (Use::Update, Use::Write) => return Use::Update,
        (Use::Write | Use::Update, _) => return key,
        _ => {}
    }
    match metadata {
        Use::Read | Use::Take if !key.reads() => match metadata {
            Use::Take => Use::Remove,
            _ => Use::Ignore,
        },
        _ => metadata,
    }
}

impl<'a> InFile<'a> {
    /// What the app does with a key in files of this format.
    pub(super) fn usage(self, key: &NativeKey) -> Use {
        let metadata = self.custom.rules().of(self.format, key.location);
        within(metadata, key.usage)
    }

    /// What the file has under a key of a field.
    pub(super) fn stored(self, slot: &Slot) -> Vec<Cow<'a, str>> {
        self.stored_with(slot, |field| self.values(field))
    }

    fn stored_with(
        self,
        slot: &Slot,
        values: impl FnOnce(Field) -> Vec<Cow<'a, str>>,
    ) -> Vec<Cow<'a, str>> {
        let Some((kind, items)) = self.tags.get(slot.key.location) else {
            return Vec::new();
        };
        text::decode(kind, slot, &texts(kind, items, &slot.key.name), values)
    }

    /// The first split with bars that fits the edited artist, even if a stored split
    /// of the old text comes first in the list.
    pub(super) fn barred_split(self, artist: &str) -> Option<String> {
        let (_, values) = first(self, Field::ArtistSplit, |slot| {
            if slot.form != Form::Bars {
                return Vec::new();
            }
            self.stored_with(slot, |_| vec![Cow::Borrowed(artist)])
        })?;
        values.into_iter().next().map(Cow::into_owned)
    }

    /// The values of a field: those of the first of its keys that has any. Keys that the app does
    /// not write come after those that it does, so that a new value is the one that shows.
    #[must_use]
    pub fn values(self, field: Field) -> Vec<Cow<'a, str>> {
        self.source(field)
            .map_or_else(Vec::new, |(_, values)| values)
    }

    /// The key that the values of a field are from, with those.
    pub(super) fn source(self, field: Field) -> Option<(&'a NativeKey, Vec<Cow<'a, str>>)> {
        first(self, field, |slot| self.stored(slot))
    }

    /// The values of every standard field and custom tag that has any.
    #[must_use]
    pub fn fields(self) -> Fields {
        let values = self.custom.fields();
        let values = values.map(|field| (field, owned(&self.values(field))));
        values.filter(|(_, values)| !values.is_empty()).collect()
    }

    /// Whether a sample can show a value of this tag, including data without text and fields
    /// that the current settings ignore or remove.
    #[must_use]
    pub fn has_item(self, field: Field) -> bool {
        self.custom
            .slots(field)
            .iter()
            .any(|slot| !self.stored(slot).is_empty() || self.has_data(slot))
    }

    /// What the file has under each of the keys of a field, in the order they are tried. A key
    /// with no readable value has a description for display only.
    #[must_use]
    pub fn by_key(self, field: Field) -> Vec<Stored> {
        let source = self.source(field).map(|(key, _)| key);
        let slots = self.custom.slots(field).iter();
        let stored = slots.map(|slot| {
            let mut values = self.stored(slot);
            if let Some((_, items)) = self.tags.get(slot.key.location) {
                if slot.key.catch_all() {
                    let count = items
                        .iter()
                        .filter(|(key, _)| {
                            self.custom.mapped_key(slot.key.location, key) == slot.key.name
                        })
                        .count();
                    if count > 0 {
                        values.push(
                            format!("{count} {}", if count == 1 { "other" } else { "others" })
                                .into(),
                        );
                    }
                } else if slot.key.name.starts_with("POPM:") && slot.key.location == Location::Id3 {
                    values = items
                        .get(&slot.key.name)
                        .into_iter()
                        .map(Cow::Borrowed)
                        .collect();
                } else {
                    values.extend(
                        items
                            .descriptions(slot.key.location, &slot.key.name)
                            .into_iter()
                            .map(Cow::Borrowed),
                    );
                }
            }
            Stored {
                key: slot.key.clone(),
                values: owned(&values),
                shown: source == Some(&slot.key),
            }
        });
        stored.collect()
    }

    /// Whether the file has something other than text under a key of a field.
    fn has_data(self, slot: &Slot) -> bool {
        let Some((kind, items)) = self.tags.get(slot.key.location) else {
            return false;
        };
        !items
            .descriptions(slot.key.location, &slot.key.name)
            .is_empty()
            || slot.key.catch_all()
                && items
                    .iter()
                    .any(|(key, _)| self.custom.mapped_key(kind.location(), key) == slot.key.name)
    }

    /// The items that a field has no part in, each with the metadata it is in.
    pub fn unrelated(self, field: Field) -> impl Iterator<Item = (TagKind, &'a str, Vec<&'a str>)> {
        let items = self.tags.iter().flat_map(|(kind, items)| {
            let items = items.iter();
            items.map(move |(key, values)| (kind, key, values))
        });
        items.filter(move |(kind, key, _)| {
            let mut slots = self.custom.slots(field).iter();
            !slots.any(|slot| belongs(slot, *kind, key))
        })
    }

    /// The fields that an item with this key belongs to. A number and its total can share one.
    pub(super) fn owners(self, kind: TagKind, key: &str) -> impl Iterator<Item = Field> {
        self.owner_slots(kind, key).map(|(field, _)| field)
    }

    /// The same fields, with the part of the item that each holds.
    pub(super) fn owner_slots(
        self,
        kind: TagKind,
        key: &str,
    ) -> impl Iterator<Item = (Field, &'a Slot)> {
        let key = self.custom.mapped_key(kind.location(), key);
        self.custom.fields().filter_map(move |field| {
            let mut slots = self.custom.slots(field).iter();
            Some((field, slots.find(|slot| belongs(slot, kind, key))?))
        })
    }

    /// The kind of metadata that the file has or gets with a key, and the key, if a new value of a
    /// field can be stored there.
    fn places(self, field: Field) -> impl Iterator<Item = (TagKind, &'a Slot)> {
        let slots = self.custom.slots(field).iter();
        slots.filter_map(move |slot| {
            if !slot.key.accepts_text() {
                return None;
            }
            let location = slot.key.location;
            let usage = self.usage(&slot.key);
            let kind = match self.tags.get(location) {
                Some((kind, items)) => {
                    let texts = texts(kind, items, &slot.key.name);
                    let found = !read(kind, slot, &texts).is_empty();
                    let writes = usage == Use::Write
                        && items
                            .descriptions(slot.key.location, &slot.key.name)
                            .is_empty();
                    (writes || usage == Use::Update && found).then_some(Some(kind))?
                }
                None if usage == Use::Write => None,
                None => return None,
            };
            Some((self.kind_after(location, kind), slot))
        })
    }

    /// The kind of metadata that a save leaves in place of the one that the file has, with the
    /// version that the user chose.
    pub(super) fn kind_after(self, location: Location, before: Option<TagKind>) -> TagKind {
        match location {
            Location::Id3 => self.custom.rules().id3.of(before),
            Location::Vorbis => TagKind::Vorbis,
            Location::Mp4 => TagKind::Mp4,
            Location::Ape => TagKind::Ape,
            Location::Riff => TagKind::Riff,
            Location::Aiff => TagKind::Aiff,
            Location::Lyrics3 => TagKind::Lyrics3,
            Location::Id3v1 => TagKind::Id3v1,
        }
    }

    /// Whether a save can store a value of a field anywhere in the file.
    #[must_use]
    pub fn has_place(self, field: Field) -> bool {
        self.places(field).next().is_some()
    }

    /// Whether a save can store several values of a field anywhere in the file.
    #[must_use]
    pub fn multiple(self, field: Field) -> bool {
        self.places(field)
            .any(|(kind, slot)| text::multiple(kind, slot))
    }
}

/// The first key of a field that has values, given what is `stored` under each, with those.
pub(super) fn first<'a, 'b>(
    file: InFile<'a>,
    field: Field,
    stored: impl Fn(&Slot) -> Vec<Cow<'b, str>>,
) -> Option<(&'a NativeKey, Vec<Cow<'b, str>>)> {
    let mut only_read = None;
    for slot in file.custom.slots(field) {
        let usage = file.usage(&slot.key);
        if !usage.reads() || usage == Use::Read && only_read.is_some() || slot.key.is_binary() {
            continue;
        }
        let mut values = stored(slot);
        if field.is_split() {
            // Any other text under the key of a split says nothing.
            values.retain(|text| Split::new(text).is_some());
            values.truncate(1);
        }
        if values.is_empty() {
            continue;
        }
        if usage != Use::Read {
            return Some((&slot.key, values));
        }
        only_read = Some((&slot.key, values));
    }
    only_read
}

/// Whether a key of a field names an item of a kind of metadata.
fn belongs(slot: &Slot, kind: TagKind, key: &str) -> bool {
    slot.key.location == kind.location() && names(slot.key.location, &slot.key.name, key)
}

/// Copies of values.
pub(super) fn owned(values: &[impl AsRef<str>]) -> Vec<String> {
    values
        .iter()
        .map(|value| value.as_ref().to_owned())
        .collect()
}
