//! The values of the fields that a file has, found through the keys of each.

use std::borrow::Cow;

use super::{
    Custom, Field, Fields, Format, Location, NativeKey, Split, TagKind, Tags, Use,
    custom::{Form, Slot},
    date, musicians,
    text::{self, has_value, texts},
};
use crate::{subtracks, tr_count};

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
    /// The same after what the app does with the kind of metadata in files of this format.
    pub usage: Use,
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

#[cfg(test)]
impl<'a> InFile<'a> {
    /// A FLAC file with these tags and the definitions at the start.
    pub(crate) fn plain(tags: &'a Tags) -> Self {
        static CUSTOM: std::sync::LazyLock<Custom> = std::sync::LazyLock::new(Custom::default);
        Self {
            format: Format::Flac,
            tags,
            custom: &CUSTOM,
        }
    }
}

impl<'a> InFile<'a> {
    /// What the app does with a key in files of this format.
    pub(super) fn usage(self, key: &NativeKey) -> Use {
        if key.location.is_matroska() && key.holds_picture() {
            return key.usage;
        }
        let metadata = self.custom.rules().of(self.format, key.location);
        within(metadata, key.usage)
    }

    /// What the app does with a list of subtracks under this name. That of the tag can have another
    /// case.
    pub(crate) fn list_use(self, location: Location, name: &str) -> Use {
        let chosen = |name| self.custom.list_use(location, name);
        let mut names = subtracks::keys(location).filter(|known| known.eq_ignore_ascii_case(name));
        let chosen = chosen(name).or_else(|| chosen(names.next()?));
        let metadata = self.custom.rules().of(self.format, location);
        let usage = match within(metadata, chosen.unwrap_or(Use::Update)) {
            Use::Take if self.custom.leaves_lists() => Use::Update,
            Use::Remove if self.custom.leaves_lists() => Use::Ignore,
            usage => usage,
        };
        match usage {
            // No list is added to a file only as it can have one.
            Use::Write | Use::Update if self.format.writes(location) => Use::Update,
            Use::Write | Use::Update => Use::Read,
            usage => usage,
        }
    }

    /// The list of subtracks under a key, unless another tag has that.
    pub(crate) fn list_of_subtracks(
        self,
        kind: TagKind,
        key: &str,
    ) -> Option<subtracks::Stored<'a>> {
        let mut owners = self.custom.owners(kind, key);
        if owners.any(|(field, _)| field != Field::Subtracks) {
            return None;
        }
        subtracks::all_keys(self).find(|stored| {
            let stored = stored.source.key();
            stored.is_some_and(|stored| stored.location == kind.location() && *stored.name == *key)
        })
    }

    /// Whether the settings let a save write a tag into such a file, and the app can.
    pub(crate) fn writes(self, location: Location) -> bool {
        let usage = self.custom.rules().of(self.format, location);
        usage.writes() && self.format.writes(location)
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

    /// The slot that supplies the displayed values, along with those values.
    pub(super) fn source(self, field: Field) -> Option<(&'a Slot, Vec<Cow<'a, str>>)> {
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
        let source = self.source(field).map(|(slot, _)| &slot.key);
        let slots = self.custom.slots(field).iter();
        let stored = slots.map(|slot| {
            let key = &slot.key;
            let mut values = owned(&self.stored(slot));
            if let Some((kind, items)) = self.tags.get(key.location) {
                if key.catch_all() {
                    let count = self.custom.covered(items, key).count();
                    if count > 0 {
                        values.push(tr_count!(
                            // Translators: The sample file has this many other fields of the same kind.
                            "{count} other",
                            "{count} others",
                            count
                        ));
                    }
                } else if field == Field::Subtracks {
                    let list = subtracks::all_keys(self).find(|list| {
                        let same = |name: &str| {
                            key.is(key.location, name)
                                || key.usual(field).is_some()
                                    && name.eq_ignore_ascii_case(&key.name)
                        };
                        let list = list.source.key();
                        list.is_some_and(|list| list.location == key.location && same(&list.name))
                    });
                    values =
                        list.map_or_else(Vec::new, |list| subtracks::lines(&list, self.custom));
                } else if matches!(slot.form, Form::Rating(_)) {
                    // Show it on its own scale, with the play count that can be beside it.
                    values = owned(&texts(kind, items, &key.name));
                } else if slot.form == Form::Date {
                    // Show the separators that the file has.
                    let texts = texts(kind, items, &key.name).into_iter();
                    values = texts.take(values.len()).map(str::to_owned).collect();
                } else {
                    values.extend(
                        items
                            .descriptions(key.location, &key.name)
                            .into_iter()
                            .map(str::to_owned),
                    );
                }
            }
            Stored {
                key: key.clone(),
                usage: self.usage(key),
                values,
                shown: source == Some(key),
            }
        });
        stored.collect()
    }

    /// Whether the file has something other than text under a key of a field.
    fn has_data(self, slot: &Slot) -> bool {
        let Some((_, items)) = self.tags.get(slot.key.location) else {
            return false;
        };
        !items
            .descriptions(slot.key.location, &slot.key.name)
            .is_empty()
            || matches!(slot.form, Form::Rating(_)) && items.contains(&slot.key.name)
            || slot.key.catch_all() && self.custom.covered(items, &slot.key).next().is_some()
    }

    /// The items that a field has no part in, each with the metadata it is in.
    pub fn unrelated(
        self,
        field: Field,
    ) -> impl Iterator<Item = (TagKind, &'a str, Vec<Cow<'a, str>>)> {
        let items = self.tags.iter().flat_map(|(kind, items)| {
            let items = items.iter();
            items.map(move |(key, values)| (kind, key, musicians::shown(key, &values)))
        });
        items.filter(move |(kind, key, _)| {
            let mut slots = self.custom.slots(field).iter();
            !crate::subtracks::is_chapter(kind.location(), key)
                && !slots.any(|slot| slot.key.names(*kind, key))
        })
    }

    /// The kind of metadata that the file has or gets with a key, and the key, if a new value of a
    /// field can be stored there.
    fn places(self, field: Field) -> impl Iterator<Item = (TagKind, &'a Slot)> {
        let slots = self.custom.slots(field).iter();
        slots.filter_map(move |slot| {
            let key = &slot.key;
            let usage = self.usage(key);
            if !usage.writes() || !key.accepts_text() {
                return None;
            }
            let before = self.tags.get(key.location);
            let writable = match usage {
                Use::Update => before.is_some_and(|(kind, items)| {
                    has_value(kind, slot, &texts(kind, items, &key.name))
                }),
                _ => before.is_none_or(|(_, items)| {
                    items.descriptions(key.location, &key.name).is_empty()
                }),
            };
            writable.then(|| {
                (
                    self.kind_after(key.location, before.map(|(kind, _)| kind)),
                    slot,
                )
            })
        })
    }

    /// The kind of metadata that a save leaves in place of the one that the file has, with the
    /// version that the user chose.
    pub(crate) fn kind_after(self, location: Location, before: Option<TagKind>) -> TagKind {
        match location {
            Location::Id3 => self.custom.rules().id3.of(before),
            Location::Vorbis => TagKind::Vorbis,
            Location::Mp4 => TagKind::Mp4,
            Location::MatroskaAudio => TagKind::MatroskaAudio,
            Location::MatroskaVideo => TagKind::MatroskaVideo,
            Location::Asf => TagKind::Asf,
            Location::Ape => TagKind::Ape,
            Location::Riff => TagKind::Riff,
            Location::Aiff => TagKind::Aiff,
            Location::Dsdiff => TagKind::Dsdiff,
            Location::Lyrics3 => TagKind::Lyrics3,
            Location::Id3v1 => TagKind::Id3v1,
        }
    }

    /// Whether a save can store a value of a field anywhere in the file.
    #[must_use]
    pub fn has_place(self, field: Field) -> bool {
        self.places(field).next().is_some()
    }

    /// A separator in lyrics is part of the text, even in a custom tag.
    pub(crate) fn lyrics(self, field: Field) -> bool {
        field == Field::Lyrics || self.places(field).any(|(_, slot)| slot.key.lyrics())
    }

    /// An empty library cell can hide the next language after a clear.
    pub(super) fn can_hide_translation(self, field: Field) -> bool {
        field == Field::Lyrics
            || self.places(field).any(|(kind, slot)| {
                slot.key.lyrics()
                    || kind.location() == Location::Id3 && text::translated(&slot.key.name)
            })
    }

    /// Whether a save can store several values of a field anywhere in the file.
    #[must_use]
    pub fn multiple(self, field: Field) -> bool {
        self.places(field)
            .any(|(kind, slot)| text::multiple(kind, slot))
    }
}

/// The first key of a field that has values, given what is `stored` under each, with those. Another
/// date can [say more](date::says_more) than the first one. Lists of subtracks are no values.
pub(super) fn first<'a, 'b>(
    file: InFile<'a>,
    field: Field,
    stored: impl Fn(&Slot) -> Vec<Cow<'b, str>>,
) -> Option<(&'a Slot, Vec<Cow<'b, str>>)> {
    if field == Field::Subtracks {
        return None;
    }
    let mut written: Option<(&Slot, Vec<Cow<'b, str>>)> = None;
    let mut only_read = None;
    for slot in file.custom.slots(field) {
        let usage = file.usage(&slot.key);
        // A save leaves those that are only read as they are, so they do not add to the others.
        let found = if usage == Use::Read {
            &mut only_read
        } else {
            &mut written
        };
        let decided = found.is_some() && !field.is_date();
        if !usage.reads() || decided || slot.key.is_binary() {
            continue;
        }
        let mut values = stored(slot);
        if field.is_split() {
            // Any other text under the key of a split says nothing.
            values.retain(|text| Split::new(text).is_some());
            values.truncate(1);
        }
        if values.is_empty()
            || found
                .as_ref()
                .is_some_and(|(_, known)| !adds(known, &values))
        {
            continue;
        }
        *found = Some((slot, values));
        if usage != Use::Read && !field.is_date() {
            break;
        }
    }
    written.or(only_read)
}

/// Whether a date takes the place of the one that comes before it. Several of them stay together.
fn adds(known: &[Cow<'_, str>], other: &[Cow<'_, str>]) -> bool {
    matches!((known, other), ([known], [other]) if date::says_more(known, other))
}

/// Missing fields read as empty. Save planning still distinguishes a missing edit from a clear.
pub(super) fn get(fields: &Fields, field: Field) -> &[String] {
    fields.get(&field).map_or(&[], Vec::as_slice)
}

/// Copies of values.
pub(super) fn owned(values: &[impl AsRef<str>]) -> Vec<String> {
    values
        .iter()
        .map(|value| value.as_ref().to_owned())
        .collect()
}
