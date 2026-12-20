//! What a save does about the other tags of a file: an MP3 file can have an `ID3v1` and an APE tag
//! beside the `ID3v2` tag that the editor shows.

use std::{borrow::Cow, collections::BTreeSet};

use lofty::file::FileType;

use super::{
    Custom,
    Field::{self, Comment, TrackNumber},
    Fields, Items, Metadata, SEPARATOR, TagKind, id3v1,
    native::{
        DATA, Write, field_values, halves, owned, owners, pair, pairs, same_key, stored_values,
        writes,
    },
};

/// What a save does with another kind of tag.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    /// Leave it as it is, even if it contradicts the edit.
    #[default]
    Leave,
    /// Edit the same fields in it if the file has it.
    Update,
    /// The same, and add it with every field it has a place for if the file lacks it.
    Always,
    /// Take it out of the file.
    Remove,
}

/// How to write tags.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Writing {
    /// Whether an MP3 file without a tag gets `ID3v2.3` instead of `ID3v2.4`.
    pub new_id3v23: bool,
    modes: [Mode; Self::OTHERS.len()],
}

impl Writing {
    /// The kinds of tags that a file can have beside the one the editor shows, in the order a save
    /// writes them. An `ID3v1` tag is last in a file too.
    pub const OTHERS: [TagKind; 4] = [TagKind::Ape, TagKind::Riff, TagKind::Aiff, TagKind::Id3v1];

    /// What a save does with one of the [`OTHERS`](Self::OTHERS). The rest are left alone.
    #[must_use]
    pub fn mode(self, kind: TagKind) -> Mode {
        let mut modes = Self::OTHERS.into_iter().zip(self.modes);
        let mode = modes.find_map(|(other, mode)| (other == kind).then_some(mode));
        mode.unwrap_or_default()
    }

    /// Choose what a save does with one of the [`OTHERS`](Self::OTHERS).
    pub fn set_mode(&mut self, kind: TagKind, mode: Mode) {
        let index = Self::OTHERS.iter().position(|other| *other == kind);
        if let Some(index) = index {
            self.modes[index] = mode;
        }
    }
}

/// Whether a save can add a kind of tag to a file of this format beside the one that is shown.
///
/// `ID3v1` is for MP3 files only. `WavPack` and Monkey's Audio files can end in one too, but `FFmpeg`
/// then does not find their APE tag.
fn possible(format: FileType, shown: TagKind, other: TagKind) -> bool {
    match other {
        TagKind::Id3v1 => format == FileType::Mpeg,
        TagKind::Ape => format == FileType::Mpeg && shown.id3(),
        TagKind::Riff => format == FileType::Wav && shown.id3(),
        TagKind::Aiff => format == FileType::Aiff && shown.id3(),
        _ => false,
    }
}

/// What a save does to another tag of a file.
#[derive(Debug)]
pub(super) struct Other {
    pub(super) kind: TagKind,
    /// What the tag has now, or `None` if the file does not have one that can be read.
    pub(super) items: Option<Items>,
    action: Action,
}

#[derive(Debug)]
enum Action {
    /// Edit the tag, or add it.
    Write(Vec<Write>),
    /// Take the tag out of the file.
    Remove,
}

/// What saving `edits` does to the other tags of a file.
pub(super) fn others(data: &Metadata, edits: &Fields, writing: Writing) -> Vec<Other> {
    let mut values = data.fields.clone();
    values.extend(edits.clone());
    let kinds = Writing::OTHERS.into_iter();
    let others = kinds.filter_map(|kind| {
        let items = data.others.get(&kind);
        let mut values = Cow::Borrowed(&values);
        let fields: BTreeSet<_> = match (writing.mode(kind), items) {
            (Mode::Update | Mode::Always, Some(items)) => {
                let edited = edits.keys().copied();
                let fields: BTreeSet<_> = edited.flat_map(|field| together(kind, field)).collect();
                // Only this tag can have the total of an edited number, which then stays.
                let own = fields.iter().filter(|field| {
                    !edits.contains_key(field) && values.get(field).is_none_or(Vec::is_empty)
                });
                let own = own.map(|&field| {
                    let own = field_values(kind, items, field, &data.custom);
                    (field, owned(&own))
                });
                let own: Vec<_> = own.filter(|(_, own)| !own.is_empty()).collect();
                if !own.is_empty() {
                    values.to_mut().extend(own);
                }
                fields
            }
            (Mode::Always, None) if possible(data.format, data.tag, kind) => {
                values.keys().copied().collect()
            }
            (Mode::Remove, Some(_)) => return Some(Other::removed(kind, items)),
            // A read passes over an APE tag that ends too early. The removal then says why it
            // fails. It does nothing to a file without the tag.
            (Mode::Remove, None)
                if kind == TagKind::Ape && possible(data.format, data.tag, kind) =>
            {
                return Some(Other::removed(kind, None));
            }
            _ => return None,
        };
        Other::written(kind, items, &fields, &values, &data.custom)
    });
    others.collect()
}

/// A field with those that a kind of tag keeps in the same item: a number and its total in APE.
fn together(kind: TagKind, field: Field) -> impl Iterator<Item = Field> {
    let pair = pair(kind.location(), field).filter(|_| kind == TagKind::Ape);
    let (one, other) = pair.map_or((field, None), |(one, other)| (one, Some(other)));
    [Some(one), other].into_iter().flatten()
}

/// Fit the values of fields into another kind of tag, which has these items.
fn fit(
    kind: TagKind,
    items: &Items,
    values: &Fields,
    fields: &BTreeSet<Field>,
    track: bool,
    custom: &Custom,
) -> Fields {
    let mut fitted = Fields::new();
    let fields = fields.iter().copied();
    for field in fields.filter(|field| kind.has_place(items, *field, custom)) {
        let whole = values.get(&field).cloned().unwrap_or_default();
        let fits = match id3v1::key(field).filter(|_| kind == TagKind::Id3v1) {
            Some(key) => id3v1::fit(key, &whole, track),
            None if kind.multiple(field, custom) || whole.len() < 2 => whole,
            None => vec![whole.join(SEPARATOR)],
        };
        fitted.insert(field, fits);
    }
    if kind == TagKind::Ape {
        for &(number, total) in pairs(kind.location()) {
            // One item holds both, as in `3/12`, which needs the number and no other slash.
            let one = |field| fitted.get(&field).and_then(|values| values.first());
            let alone = one(number).is_none_or(|number| number.contains('/'));
            let lost = [number, total].map(|field| {
                one(field).is_some_and(|text| text.contains('/') || field == total && alone)
            });
            for (field, _) in [number, total]
                .into_iter()
                .zip(lost)
                .filter(|(_, lost)| *lost)
            {
                fitted.insert(field, Vec::new());
            }
        }
    }
    fitted
}

/// A value that a file no longer has after a save, as it takes out the tag with it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Lost {
    /// The tag that has it.
    pub tag: TagKind,
    /// The name of the field, or the native key of an item that belongs to none.
    pub name: String,
    /// The values, or `(data)` for what is not text.
    pub values: Vec<String>,
}

impl Writing {
    /// Whether a save of an edit takes a tag out of the file.
    #[must_use]
    pub fn removes(self, data: &Metadata) -> bool {
        let mut others = data.others.keys();
        others.any(|kind| self.mode(*kind) == Mode::Remove)
    }

    /// What a file loses when `edits` are saved: values of the tags that the save takes out for
    /// which the shown tag has none. Those that only differ from its values are not among them, and
    /// neither are those that the user clears.
    #[must_use]
    pub fn loses(self, data: &Metadata, edits: &Fields) -> Vec<Lost> {
        let removed = data.others.iter();
        let removed = removed.filter(|(kind, _)| self.mode(**kind) == Mode::Remove);
        let lost = removed.flat_map(|(kind, items)| lost(*kind, items, data, edits));
        lost.collect()
    }
}

fn lost(kind: TagKind, items: &Items, data: &Metadata, edits: &Fields) -> Vec<Lost> {
    let custom = &data.custom;
    let shown = |field| {
        let before = data.fields.get(&field);
        let mut values = [before, edits.get(&field)].into_iter().flatten();
        values.any(|values| !values.is_empty())
    };
    let mut lost = Vec::new();
    for (key, mut values) in items.iter() {
        values.retain(|value| !value.is_empty());
        let fields: Vec<_> = owners(kind, key, custom).collect();
        // Whether the shown tag has a picture as well is not known.
        if fields.is_empty() && (values == [DATA] || !has(&data.items, key)) {
            lost.push((key, owned(&values)));
        }
        for field in fields.into_iter().filter(|field| !shown(*field)) {
            let values = match pair(kind.location(), field) {
                Some((_, total)) if kind == TagKind::Ape => halves(&values, field == total),
                _ => values.clone(),
            };
            lost.push((custom.name(field), owned(&values)));
        }
    }
    let lost = lost.into_iter().filter(|(_, values)| !values.is_empty());
    let lost = lost.map(|(name, values)| Lost {
        tag: kind,
        name: name.to_owned(),
        values,
    });
    lost.collect()
}

/// Whether a tag has a value under a key that another kind of tag uses for something without a
/// field, such as `ReplayGain`. `ID3v2` has it as user text.
fn has(items: &Items, key: &str) -> bool {
    items.iter().any(|(own, values)| {
        let own = own.strip_prefix("TXXX:").unwrap_or(own);
        own.eq_ignore_ascii_case(key) && values.iter().any(|value| !value.is_empty())
    })
}

impl Other {
    fn removed(kind: TagKind, items: Option<&Items>) -> Self {
        Self {
            kind,
            items: items.cloned(),
            action: Action::Remove,
        }
    }

    /// What edits that give the fields these `values` do to a tag, if anything.
    fn written(
        kind: TagKind,
        items: Option<&Items>,
        fields: &BTreeSet<Field>,
        values: &Fields,
        custom: &Custom,
    ) -> Option<Self> {
        let none = Items::default();
        let stored = items.unwrap_or(&none);
        let had_track = stored.contains(id3v1::NUMBER);
        let track = if fields.contains(&TrackNumber) {
            let track = values.get(&TrackNumber).map(Vec::as_slice);
            !id3v1::fit(id3v1::NUMBER, track.unwrap_or_default(), false).is_empty()
        } else {
            had_track
        };
        let mut fitted = fit(kind, stored, values, fields, track, custom);
        if kind == TagKind::Id3v1 && track && !had_track && !fields.contains(&Comment) {
            // The track takes the end of a long comment.
            let comment = owned(&stored.get(id3v1::COMMENT));
            if let Some(cut) = comment.first().and_then(|text| id3v1::beside_track(text)) {
                fitted.insert(Comment, vec![cut]);
            }
        }
        let writes = writes(kind, stored, &fitted, custom).expect("only what the tag stores");
        // Writing a tag again could still lose what was not read of it, and one without any value is
        // not added.
        let changes = writes
            .iter()
            .any(|write| stored_values(kind, stored, write.field, &write.key) != write.values);
        changes.then(|| Self {
            kind,
            items: items.cloned(),
            action: Action::Write(writes),
        })
    }

    /// What is written to the tag, or `None` if it is taken out.
    pub(super) fn writes(&self) -> Option<&[Write]> {
        match &self.action {
            Action::Write(writes) => Some(writes),
            Action::Remove => None,
        }
    }

    /// Whether the file has the tag as it was to be: with everything that was to be written and the
    /// rest as it was, or not at all.
    pub(super) fn reached(&self, after: Option<&Items>) -> bool {
        let Some(writes) = self.writes() else {
            return after.is_none();
        };
        let none = Items::default();
        let after = after.unwrap_or(&none);
        let same = |a: &str, b: &str| match self.kind.location() {
            Some(location) => same_key(location, a, b),
            None => a == b,
        };
        let kept = |(key, _): &(&str, _)| !writes.iter().any(|write| same(&write.key, key));
        let before = self.items.iter().flat_map(Items::iter).filter(kept);
        let mut writes = writes.iter();
        before.eq(after.iter().filter(kept))
            && writes.all(|write| {
                stored_values(self.kind, after, write.field, &write.key) == write.values
            })
    }
}
