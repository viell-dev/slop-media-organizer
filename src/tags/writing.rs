//! What a save does about the other tags of a file: an MP3 file can have an `ID3v1` and an APE tag
//! beside the `ID3v2` tag that the editor shows.

use std::collections::BTreeSet;

use lofty::file::FileType;

use super::{
    Custom,
    Field::{self, Comment, TrackNumber},
    Fields, Items, Metadata, Replaced, SEPARATOR, TagKind, id3v1,
    native::{PAIRS, Write, pair, same_key, stored_values, writes},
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
    /// What the tag has now, or `None` to add it.
    pub(super) items: Option<Items>,
    /// What it gets. Without anything, it stays as it is, and a file without the tag gets none.
    pub(super) writes: Vec<Write>,
    /// The values it cannot hold all of, and what it gets of them.
    pub(super) short: Vec<(Field, Replaced)>,
    /// What it has that the shown tag did not, and what replaces that.
    pub(super) differs: Vec<(Field, Replaced)>,
}

/// What saving `edits` does to the other tags of a file.
pub(super) fn others(data: &Metadata, edits: &Fields, writing: Writing) -> Vec<Other> {
    let mut after = data.fields.clone();
    after.extend(edits.clone());
    let kinds = Writing::OTHERS.into_iter();
    let others = kinds.filter_map(|kind| {
        let items = data.others.get(&kind);
        let fields: BTreeSet<_> = match (writing.mode(kind), items) {
            (Mode::Update | Mode::Always, Some(_)) => {
                let edited = edits.keys().copied();
                edited.flat_map(|field| together(kind, field)).collect()
            }
            (Mode::Always, None) if possible(data.format, data.tag, kind) => {
                after.keys().copied().collect()
            }
            _ => return None,
        };
        Other::new(kind, items, &fields, (&data.fields, &after), &data.custom)
    });
    others.collect()
}

/// A field with those that a kind of tag keeps in the same item: a number and its total in APE.
fn together(kind: TagKind, field: Field) -> impl Iterator<Item = Field> {
    let pair = pair(field).filter(|_| kind == TagKind::Ape);
    let (one, other) = pair.map_or((field, None), |(one, other)| (one, Some(other)));
    [Some(one), other].into_iter().flatten()
}

/// Fit the values of fields into another kind of tag. Also returned are those that do not fit, and
/// what is left of them.
fn fit(
    kind: TagKind,
    values: &Fields,
    fields: &BTreeSet<Field>,
    track: bool,
    custom: &Custom,
) -> (Fields, Vec<(Field, Replaced)>) {
    let mut fitted = Fields::new();
    let mut short = Vec::new();
    for &field in fields.iter().filter(|field| kind.supports(**field, custom)) {
        let whole = values.get(&field).cloned().unwrap_or_default();
        let (fits, loses) = match id3v1::key(field).filter(|_| kind == TagKind::Id3v1) {
            Some(key) => id3v1::fit(key, &whole, track),
            None if kind.multiple(field, custom) || whole.len() < 2 => (whole.clone(), false),
            None => (vec![whole.join(SEPARATOR)], false),
        };
        if loses {
            short.push((field, shortened(field, &whole, &fits, custom)));
        }
        fitted.insert(field, fits);
    }
    if kind == TagKind::Ape {
        for (number, total) in PAIRS {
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
                let whole = fitted.insert(field, Vec::new()).unwrap_or_default();
                short.push((field, shortened(field, &whole, &[], custom)));
            }
        }
    }
    (fitted, short)
}

fn shortened(field: Field, whole: &[String], fits: &[String], custom: &Custom) -> Replaced {
    Replaced {
        key: custom.name(field).to_owned(),
        old: whole.to_vec(),
        new: fits.to_vec(),
    }
}

impl Other {
    /// What edits of these fields do to a tag, if anything.
    fn new(
        kind: TagKind,
        items: Option<&Items>,
        fields: &BTreeSet<Field>,
        (before, after): (&Fields, &Fields),
        custom: &Custom,
    ) -> Option<Self> {
        let none = Items::default();
        let stored = items.unwrap_or(&none);
        let had_track = stored.contains(id3v1::NUMBER);
        let track = if fields.contains(&TrackNumber) {
            let track = after.get(&TrackNumber).map(Vec::as_slice);
            let (fits, _) = id3v1::fit(id3v1::NUMBER, track.unwrap_or_default(), false);
            !fits.is_empty()
        } else {
            had_track
        };
        let (mut fitted, mut short) = fit(kind, after, fields, track, custom);
        let plan = |fitted: &Fields| {
            writes(kind, stored, fitted, custom).expect("only what the tag stores")
        };
        let expected = plan(&fit(kind, before, fields, track, custom).0);
        let differs = plan(&fitted).into_iter().filter_map(|write| {
            let old = stored_values(kind, stored, write.field, &write.key);
            let mut expected = expected.iter().filter(|other| other.key == write.key);
            let known = old.is_empty()
                || old == write.values
                || expected.any(|expected| match (&old[..], &expected.values[..]) {
                    ([old], [fitted]) if kind == TagKind::Id3v1 => {
                        id3v1::same(&write.key, old, fitted)
                    }
                    (old, fitted) => old == fitted,
                });
            let replaced = Replaced {
                key: write.key,
                old,
                new: write.values,
            };
            (!known).then_some((write.field, replaced))
        });
        let differs = differs.collect();
        if kind == TagKind::Id3v1 && track && !had_track && !fields.contains(&Comment) {
            // The track takes the end of a long comment.
            let comment = stored.get(id3v1::COMMENT);
            if let Some(cut) = comment.first().and_then(|text| id3v1::beside_track(text)) {
                let cut = vec![cut];
                short.push((Comment, shortened(Comment, comment, &cut, custom)));
                fitted.insert(Comment, cut);
            }
        }
        let mut writes = plan(&fitted);
        let changes = writes
            .iter()
            .any(|write| stored_values(kind, stored, write.field, &write.key) != write.values);
        if !changes {
            // Writing a tag again could still lose what was not read of it, and one without any
            // value is not added. The user still has to know of values that do not fit.
            if short.is_empty() {
                return None;
            }
            writes.clear();
        }
        Some(Self {
            kind,
            items: items.cloned(),
            writes,
            short,
            differs,
        })
    }

    /// Whether the tag has everything that was to be written, and the rest as it was.
    pub(super) fn reached(&self, after: &Items) -> bool {
        let same = |a: &str, b: &str| match self.kind.location() {
            Some(location) => same_key(location, a, b),
            None => a == b,
        };
        let rest = |items: &Items| {
            let items = items
                .iter()
                .map(|(key, values)| (key.to_owned(), values.to_vec()));
            let kept = items.filter(|(key, _)| !self.writes.iter().any(|w| same(&w.key, key)));
            kept.collect::<Vec<_>>()
        };
        let mut writes = self.writes.iter();
        self.items.as_ref().map_or_else(Vec::new, rest) == rest(after)
            && writes.all(|write| {
                stored_values(self.kind, after, write.field, &write.key) == write.values
            })
    }
}
