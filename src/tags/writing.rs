//! What a save does about the other tags of a file: an MP3 file can have an `ID3v1` and an APE tag
//! beside the `ID3v2` tag that the editor shows.

use std::collections::BTreeSet;

use lofty::file::FileType;

use super::{
    Custom,
    Field::{self, Comment, TrackNumber},
    Fields, Items, Metadata, Replaced, SEPARATOR, TagKind, id3v1,
    native::{DATA, PAIRS, Write, halves, owned, owners, pair, same_key, stored_values, writes},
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
    pub(super) action: Action,
    /// The values it cannot hold all of, and what it gets of them.
    pub(super) short: Vec<(Field, Replaced)>,
    /// What it has that the shown tag did not, and what replaces that.
    pub(super) differs: Vec<(Field, Replaced)>,
}

#[derive(Debug)]
pub(super) enum Action {
    /// Leave the tag as it is, and a file without it as well.
    Keep,
    /// Edit the tag, or add it.
    Write(Vec<Write>),
    /// Take the tag out of the file, with these values that the shown tag lacks, and what that has
    /// for them.
    Remove(Vec<Replaced>),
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
            (Mode::Remove, Some(items)) => {
                let lost = lost(kind, items, data, &after);
                return Some(Other::removed(kind, Some(items), lost));
            }
            // A read passes over an APE tag that ends too early. The removal then says why it
            // fails. It does nothing to a file without the tag.
            (Mode::Remove, None)
                if kind == TagKind::Ape && possible(data.format, data.tag, kind) =>
            {
                return Some(Other::removed(kind, None, Vec::new()));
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

/// Whether a tag has nothing under a key of a field that the shown tag lacks. `fitted` is what the
/// tag has room for of that.
fn known(kind: TagKind, field: Field, key: &str, old: &[String], fitted: &[String]) -> bool {
    let [old, fitted] = [old, fitted].map(|values| values.join(SEPARATOR).trim_end().to_owned());
    old == fitted
        || kind == TagKind::Id3v1 && id3v1::same(key, &old, &fitted)
        // It may have only the year of a whole date.
        || field.is_date() && fitted.starts_with(&old)
}

/// What a tag has that the shown one lacks, both before and `after` an edit, and what the shown tag
/// has instead then.
fn lost(kind: TagKind, items: &Items, data: &Metadata, after: &Fields) -> Vec<Replaced> {
    let custom = &data.custom;
    let track = items.contains(id3v1::NUMBER);
    let mut lost = Vec::new();
    let mut rest = Vec::new();
    for (key, mut values) in items.iter() {
        values.retain(|value| !value.is_empty());
        let mut fields = owners(kind, key, custom).peekable();
        if fields.peek().is_none() {
            rest.extend(lost_item(key, &values, &data.items));
        }
        for field in fields {
            // A RIFF INFO list can have the key in upper and in lower case, with a value in each.
            let old = owned(&match pair(field) {
                Some((_, total)) if kind == TagKind::Ape => halves(&values, field == total),
                _ => values.clone(),
            });
            let fields = together(kind, field).collect();
            let mut shown = [&data.fields, after].into_iter();
            let shown = shown.any(|shown| {
                let (fitted, _) = fit(kind, shown, &fields, track, custom);
                let fitted = fitted.get(&field).map(Vec::as_slice);
                known(kind, field, key, &old, fitted.unwrap_or_default())
            });
            if !old.is_empty() && !shown {
                lost.push(Replaced {
                    key: custom.name(field).to_owned(),
                    old,
                    new: after.get(&field).cloned().unwrap_or_default(),
                });
            }
        }
    }
    lost.extend(rest);
    lost
}

/// The same for an item that belongs to no field.
fn lost_item(key: &str, old: &[&str], shown: &Items) -> Option<Replaced> {
    let replaced = |new: &[&str]| Replaced {
        key: key.to_owned(),
        old: owned(old),
        new: owned(new),
    };
    if old == [DATA] {
        // Whether the shown tag has a picture as well is not known.
        return Some(replaced(old));
    }
    let new = named(shown, key);
    (!old.is_empty() && old != new).then(|| replaced(&new))
}

/// What a tag has under a key that another kind of tag uses for something without a field, such as
/// `ReplayGain`. `ID3v2` has it as user text.
fn named<'a>(items: &'a Items, key: &str) -> Vec<&'a str> {
    let name = |own: &'a str| own.strip_prefix("TXXX:").unwrap_or(own);
    let mut items = items.iter();
    let found = items.find(|(own, _)| name(own).eq_ignore_ascii_case(key));
    found.map_or_else(Vec::new, |(_, values)| values)
}

fn shortened(field: Field, whole: &[String], fits: &[String], custom: &Custom) -> Replaced {
    Replaced {
        key: custom.name(field).to_owned(),
        old: whole.to_vec(),
        new: fits.to_vec(),
    }
}

impl Other {
    fn removed(kind: TagKind, items: Option<&Items>, lost: Vec<Replaced>) -> Self {
        Self {
            kind,
            items: items.cloned(),
            action: Action::Remove(lost),
            short: Vec::new(),
            differs: Vec::new(),
        }
    }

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
            let old = owned(&stored_values(kind, stored, write.field, &write.key));
            let mut expected = expected.iter().filter(|other| other.key == write.key);
            let known = old.is_empty()
                || old == write.values
                || expected
                    .any(|expected| known(kind, write.field, &write.key, &old, &expected.values));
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
            let comment = owned(&stored.get(id3v1::COMMENT));
            if let Some(cut) = comment.first().and_then(|text| id3v1::beside_track(text)) {
                let cut = vec![cut];
                short.push((Comment, shortened(Comment, &comment, &cut, custom)));
                fitted.insert(Comment, cut);
            }
        }
        let writes = plan(&fitted);
        let changes = writes
            .iter()
            .any(|write| stored_values(kind, stored, write.field, &write.key) != write.values);
        // Writing a tag again could still lose what was not read of it, and one without any value is
        // not added. The user still has to know of values that do not fit.
        if !changes && short.is_empty() {
            return None;
        }
        Some(Self {
            kind,
            items: items.cloned(),
            action: if changes {
                Action::Write(writes)
            } else {
                Action::Keep
            },
            short,
            differs,
        })
    }

    /// Whether the file has the tag as it was to be: with everything that was to be written and the
    /// rest as it was, or not at all.
    pub(super) fn reached(&self, after: Option<&Items>) -> bool {
        let writes = match &self.action {
            Action::Keep => return after == self.items.as_ref(),
            Action::Remove(_) => return after.is_none(),
            Action::Write(writes) => writes,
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
