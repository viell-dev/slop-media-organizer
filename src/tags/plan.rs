//! What a save makes of a file: what it writes to each kind of metadata and takes out of it, and
//! what the library has to keep, as the file has no place for it.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use super::{
    Error, Field, Fields, InFile, Items, Kept, KeptChanges, KeptValue, Location, Metadata,
    SEPARATOR, TagKind, Tags, Use,
    custom::{Form, Slot},
    id3v1,
    keys::{pair, same_key},
    split::{self, SPLITTABLE, Texts},
    text::{self, complete, converted, converted_key, encode, fit, mistake, names, read, texts},
    values::{first, owned, within},
};

/// Why clearing a tag leaves a value in a file.
const READ_ONLY: &str = "The file still has a value in a field that a save leaves alone";
const NO_FIELD: &str = "The settings give this tag no field that a save writes in such files";
const NOT_ADDED: &str = "A save only updates the fields of this tag, and the file has none of them";
const NEEDS_NUMBER: &str = "The file can only have a total together with its number";
const COMMENT_STAYS: &str = "The comment is in its place, and the settings leave that alone";
const IS_DATA: &str = "This field cannot store text";

/// New texts of items by their key. An item without any goes.
pub(super) type Edits = Vec<(String, Vec<String>)>;

/// One kind of metadata while a save is planned.
struct Work<'a> {
    location: Location,
    before: Option<(TagKind, &'a Items)>,
    usage: Use,
    /// The kind that the file gets.
    kind: TagKind,
    /// What the file has, as a tag of that kind holds it.
    items: Cow<'a, Items>,
    edits: Edits,
}

impl Work<'_> {
    /// What an item has after the edits so far.
    fn texts(&self, key: &str) -> Vec<&str> {
        if self.usage.removes() {
            return Vec::new();
        }
        let mut edits = self.edits.iter();
        let edited = edits.find(|(edited, _)| same_key(self.location, edited, key));
        match edited {
            Some((_, texts)) => texts.iter().map(String::as_str).collect(),
            None => texts(self.kind, &self.items, key),
        }
    }

    fn set(&mut self, key: &str, texts: Vec<String>) {
        let mut edits = self.edits.iter_mut();
        match edits.find(|(edited, _)| same_key(self.location, edited, key)) {
            Some((_, edited)) => *edited = texts,
            None => self.edits.push((key.to_owned(), texts)),
        }
    }

    /// Whether an item gets other texts.
    fn edited(&self, key: &str) -> bool {
        let mut edits = self.edits.iter();
        edits.any(|(edited, _)| names(self.location, edited, key))
    }

    /// Whether a save changes anything of it.
    fn changes(&self) -> bool {
        match self.before {
            Some((before, items)) => {
                // Ogg files keep empty comments, as they need them.
                let empty = self.location == Location::Vorbis && items.is_empty();
                self.usage.removes() && !empty || before != self.kind || !self.edits.is_empty()
            }
            None => !self.edits.is_empty(),
        }
    }

    /// What the file has of it afterwards, if anything.
    fn after(&self) -> Option<(TagKind, Items)> {
        if self.usage.removes() {
            return None;
        }
        // Metadata that a save does not write stays as it is, also with the IDs of an older version
        // in a second ID3v2 tag.
        if !self.changes() {
            return self.before.map(|(kind, items)| (kind, items.clone()));
        }
        if self.edits.is_empty() {
            return Some((self.kind, self.items.clone().into_owned()));
        }
        let stay = self.items.entries().filter(|(key, _, _)| !self.edited(key));
        let new = self.edits.iter().flat_map(|(key, texts)| {
            let texts = texts.iter();
            texts.map(move |text| (key.as_str(), text.as_str(), super::ItemContent::Value))
        });
        let items: Items = stay.chain(new).collect();
        (!items.is_empty()).then_some((self.kind, items))
    }
}

/// What to leave in a file outside the library although it is to be read and removed, as nothing
/// else has a place for it.
#[derive(Default)]
struct Stays {
    locations: BTreeSet<Location>,
    keys: Vec<(Location, String)>,
    /// The tags that have their values there.
    fields: Vec<Field>,
}

struct Planner<'a> {
    file: InFile<'a>,
    stays: Stays,
    /// Binary data that neither a text field nor the library can take.
    data: Vec<Found>,
    works: Vec<Work<'a>>,
    /// Why a field that a save writes does not hold all of the values of a tag.
    reasons: BTreeMap<Field, &'static str>,
}

impl<'a> Planner<'a> {
    fn new(file: InFile<'a>, stays: Stays) -> Self {
        let rules = file.custom.rules();
        let works = Location::ALL.into_iter().filter_map(|location| {
            let before = file.tags.get(location);
            let mut usage = rules.of(file.format, location);
            if usage == Use::Take && stays.locations.contains(&location) {
                usage = Use::Read;
            }
            if before.is_none() && usage != Use::Write {
                return None;
            }
            let (kind, items) = match before {
                Some((kind, items)) if !usage.writes() => (kind, Cow::Borrowed(items)),
                Some((old, items)) => {
                    let kind = file.kind_after(location, Some(old));
                    (kind, converted(items, old, kind))
                }
                None => (file.kind_after(location, None), Cow::default()),
            };
            Some(Work {
                location,
                before,
                usage,
                kind,
                items,
                edits: Vec::new(),
            })
        });
        let mut works: Vec<_> = works.collect();
        // A Lyrics3 tag is only found with the ID3v1 tag behind it.
        let goes = |work: &Work<'_>| work.location == Location::Id3v1 && work.usage.removes();
        if works.iter().any(goes) {
            let mut lyrics = works.iter_mut();
            if let Some(lyrics) = lyrics.find(|work| work.location == Location::Lyrics3) {
                lyrics.usage = Use::Remove;
            }
        }
        Self {
            file,
            stays,
            data: Vec::new(),
            works,
            reasons: BTreeMap::new(),
        }
    }

    fn work(&self, location: Location) -> Option<&Work<'a>> {
        self.works.iter().find(|work| work.location == location)
    }

    /// The values that a tag has in the file after what was planned so far.
    fn values(&self, field: Field) -> Vec<Cow<'_, str>> {
        let stored = |slot: &Slot| {
            let work = self.work(slot.key.location);
            work.map_or_else(Vec::new, |work| {
                text::decode(work.kind, slot, &work.texts(&slot.key.name), |field| {
                    self.values(field)
                })
            })
        };
        first(self.file, field, stored).map_or_else(Vec::new, |(_, values)| values)
    }

    /// Store the values of a tag in each of its fields that a save writes, or with `None` only take
    /// out what is to be removed.
    fn store(&mut self, field: Field, values: Option<&[String]>) {
        for slot in self.file.custom.slots(field) {
            let location = slot.key.location;
            let mut works = self.works.iter_mut();
            let work = works.find(|work| work.location == location && work.usage.writes());
            let Some(work) = work else {
                continue;
            };
            let usage = within(work.usage, slot.key.usage);
            let reason = match (usage, values) {
                (Use::Write | Use::Update, Some(values)) => write(work, field, slot, usage, values),
                (Use::Take, _) if self.stays.has(slot) => None,
                (Use::Take | Use::Remove, _) => {
                    if slot.key.catch_all() {
                        let keys = work
                            .items
                            .iter()
                            .filter(|(key, _)| {
                                self.file.custom.mapped_key(location, key) == slot.key.name
                            })
                            .map(|(key, _)| key.to_owned())
                            .collect::<Vec<_>>();
                        for key in keys {
                            work.set(&key, Vec::new());
                        }
                        continue;
                    }
                    let data = work.items.descriptions(location, &slot.key.name);
                    if !data.is_empty() {
                        if usage == Use::Take {
                            self.data
                                .push(found(work.kind, self.file.custom.name(field), &data));
                        } else {
                            work.set(&slot.key.name, Vec::new());
                        }
                        continue;
                    }
                    let texts = work.texts(&slot.key.name);
                    let without = slot.form == Form::Total && total(&texts).is_empty();
                    if !texts.is_empty() && !without {
                        let mut rest = encode(work.kind, slot, &texts, Vec::new());
                        rest.retain(|text| slot.form == Form::Text || complete(work.kind, text));
                        work.set(&slot.key.name, rest);
                    }
                    None
                }
                _ => None,
            };
            if let Some(reason) = reason {
                self.reasons.entry(field).or_insert(reason);
            }
        }
    }

    /// Store the values of every tag. `asked` are those that the user has edited.
    fn run(&mut self, values: &Values<'_>, fields: &[Field]) {
        let whole = |field: &&Field| field.companion_of().is_none();
        for field in fields.iter().filter(whole) {
            self.store(*field, values.wanted.get(field).map(Vec::as_slice));
        }
        for tag in SPLITTABLE.into_iter().filter(|tag| fields.contains(tag)) {
            self.split(tag, values);
        }
        self.remove_unmapped();
        self.cut_comment();
    }

    /// Take every item that is in the list of no tag out of the metadata that a save writes, if the
    /// user chose so.
    fn remove_unmapped(&mut self) {
        let file = self.file;
        if !file.custom.rules().remove_unmapped {
            return;
        }
        for work in self.works.iter_mut().filter(|work| work.usage.writes()) {
            let keys = work.items.iter().map(|(key, _)| key);
            let unmapped = keys.filter(|key| file.owners(work.kind, key).next().is_none());
            let unmapped: Vec<_> = unmapped.map(str::to_owned).collect();
            for key in unmapped {
                work.set(&key, Vec::new());
            }
        }
    }

    /// Store the split of a tag, if it is one of the text that the file has, and tell other programs
    /// the names in it.
    fn split(&mut self, tag: Field, values: &Values<'_>) {
        let Some(field) = tag.split() else {
            return;
        };
        let none = &[][..];
        let of =
            |fields: &'_ Fields, field| fields.get(&field).map_or(none, Vec::as_slice).to_vec();
        let text = owned(&self.values(tag));
        let (wanted, old) = (of(values.wanted, field), of(values.before, field));
        let fits = |split: &[String]| split::split_of(&text, split).is_some();
        let edited = values.asked(tag) || values.asked(field);
        // The file can have a shorter text than the library, with a split of its own.
        let cleared =
            wanted.is_empty() && (values.asked(field) || values.known.contains_key(&field));
        let new = if fits(&wanted) {
            Some(&wanted)
        } else if fits(&old) && !cleared {
            Some(&old)
        } else {
            None
        };
        // One that fits no text any more only goes with an edit. Another program left it.
        let stale = new.is_none() && !edited && wanted == old;
        self.store(field, new.map(Vec::as_slice).or((!stale).then_some(none)));

        let Some(others) = tag.names() else {
            return;
        };
        let split_after = owned(&self.values(field));
        let (before, text_before) = (of(values.before, field), of(values.before, tag));
        let in_file = Texts {
            before: (&text_before, &before),
            after: (&text, &split_after),
        };
        let (known, known_text) = (of(values.known, field), of(values.known, tag));
        let text_wanted = of(values.wanted, tag);
        let library = Texts {
            before: (&known_text, &known),
            after: (&text_wanted, &wanted),
        };
        let source = self.file.source(others);
        // Those that the app only reads are for one program alone.
        let own = source
            .as_ref()
            .is_some_and(|(key, _)| self.file.usage(key) != Use::Read);
        let stored = source.map_or_else(Vec::new, |(_, values)| owned(&values));
        // An imported split already fits before the save, but can still lack the names.
        let imported = stored.is_empty()
            && !wanted.is_empty()
            && self
                .file
                .source(field)
                .is_some_and(|(key, _)| super::barred(key));
        let names = split::names_after(&stored, own, library, in_file, edited || imported);
        let names = names.or_else(|| own.then_some(stored));
        self.store(others, names.as_deref());
    }

    /// Cut the comment of an `ID3v1` tag where its track begins, or leave out the track if the
    /// comment is to stay as it is.
    fn cut_comment(&mut self) {
        let mut works = self.works.iter_mut();
        let Some(work) = works.find(|work| work.kind == TagKind::Id3v1 && work.usage.writes())
        else {
            return;
        };
        if work.edits.is_empty() || work.texts(id3v1::NUMBER).is_empty() {
            return;
        }
        let comment = work.texts(id3v1::COMMENT);
        let Some(cut) = comment.first().and_then(|text| id3v1::beside_track(text)) else {
            return;
        };
        let custom = self.file.custom;
        let mut slots = custom.fields().flat_map(|field| custom.slots(field));
        if slots
            .any(|Slot { key, .. }| key.is(Location::Id3v1, id3v1::COMMENT) && key.usage.writes())
        {
            work.set(id3v1::COMMENT, vec![cut]);
            return;
        }
        // A tag with a track has no such comment, so that the track is new.
        work.edits.retain(|(key, _)| key != id3v1::NUMBER);
        for field in self.file.owners(TagKind::Id3v1, id3v1::NUMBER) {
            self.reasons.insert(field, COMMENT_STAYS);
        }
    }

    /// Why the file does not have the wanted values of a tag afterwards.
    fn reason(&self, field: Field, wanted: &[String]) -> &'static str {
        if wanted.is_empty() {
            return READ_ONLY;
        }
        if let Some(reason) = self.reasons.get(&field) {
            return reason;
        }
        let rules = self.file.custom.rules();
        let mut slots = self.file.custom.slots(field).iter();
        let written = slots.any(|slot| {
            let metadata = rules.of(self.file.format, slot.key.location);
            metadata.writes() && slot.key.usage.writes()
        });
        if written { NOT_ADDED } else { NO_FIELD }
    }
}

impl Stays {
    fn has(&self, slot: &Slot) -> bool {
        let mut keys = self.keys.iter();
        keys.any(|(location, key)| slot.key.is(*location, key))
    }

    /// Leave what a tag has its value from, if that is to be read and removed. Returns whether that
    /// was not so before.
    fn add(&mut self, file: InFile<'_>, field: Field) -> bool {
        let Some((key, _)) = file.source(field) else {
            return false;
        };
        if file.usage(key) != Use::Take || self.fields.contains(&field) {
            return false;
        }
        self.fields.push(field);
        if file.custom.rules().of(file.format, key.location) == Use::Take {
            self.locations.insert(key.location);
        } else {
            self.keys.push((key.location, key.name.clone()));
        }
        true
    }
}

/// The totals in texts such as `3/12`.
fn total<'a>(texts: &[&'a str]) -> Vec<&'a str> {
    let totals = texts.iter().filter_map(|text| text.split_once('/'));
    totals
        .map(|(_, total)| total)
        .filter(|total| !total.is_empty())
        .collect()
}

/// Whether numbers differ in nothing but zeros at the start.
fn same_numbers(one: &[Cow<'_, str>], other: &[String]) -> bool {
    let bare = |text: &str| text.trim_start_matches('0').to_owned();
    one.iter()
        .map(|text| bare(text))
        .eq(other.iter().map(|text| bare(text)))
}

/// Store values in an item. Returns why it does not hold all of them, if so.
fn write(
    work: &mut Work<'_>,
    field: Field,
    slot: &Slot,
    usage: Use,
    values: &[String],
) -> Option<&'static str> {
    let key = &*slot.key.name;
    let stored = work.texts(key);
    let now = read(work.kind, slot, &stored);
    let same = now == values
        // A total behind its number can be written like that.
        || usage == Use::Update && slot.form == Form::Total && same_numbers(&now, values);
    if same || usage == Use::Update && now.is_empty() {
        return None;
    }
    if !work.items.descriptions(work.location, key).is_empty() || !slot.key.accepts_text() {
        return (!values.is_empty()).then_some(IS_DATA);
    }
    let track = !work.texts(id3v1::NUMBER).is_empty();
    let fit = fit(work.kind, field, slot, values, track);
    let unchanged = match slot.form {
        Form::R128 => stored == fit.values,
        _ => now == fit.values,
    };
    if unchanged {
        return fit.reason;
    }
    let mut texts = encode(work.kind, slot, &stored, fit.values);
    let found = texts.len();
    texts.retain(|text| slot.form == Form::Text || complete(work.kind, text));
    let alone = texts.len() < found && slot.form == Form::Total;
    if !(texts.is_empty() && stored.is_empty()) {
        work.set(key, texts);
    }
    fit.reason.or(alone.then_some(NEEDS_NUMBER))
}

/// What tags have and are to have.
struct Values<'a> {
    /// What the file has.
    before: &'a Fields,
    /// What the library shows, which can have values of its own.
    known: &'a Fields,
    /// What the user wants, with everything that stays as it is.
    wanted: &'a Fields,
    edits: &'a Fields,
}

impl Values<'_> {
    fn asked(&self, field: Field) -> bool {
        self.edits.contains_key(&field)
    }
}

/// A value that a file no longer has after a save, or that stays although it is to be removed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Found {
    /// The metadata that has it.
    pub tag: TagKind,
    /// The name of the tag, or the key of an item that belongs to none.
    pub name: String,
    /// The values or descriptions of binary items.
    pub values: Vec<String>,
}

/// What a save does to one kind of metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Step {
    /// The kind that is written, or that the file has if it is removed.
    pub(super) kind: TagKind,
    /// What changes, or `None` to take all of it out.
    pub(super) edits: Option<Edits>,
}

/// What a save does with a file.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Plan {
    /// What it changes in the file, in this order.
    pub(super) steps: Vec<Step>,
    /// What the file has afterwards.
    pub(super) after: Tags,
    /// What changes in the library.
    pub library: KeptChanges,
    /// Why a value stays in the library, including one kept by an earlier save.
    pub(super) reasons: BTreeMap<Field, &'static str>,
    /// What the file loses, as no tag has it afterwards.
    pub lost: Vec<Found>,
    /// What stays in the file, as nothing else has a place for it.
    pub stays: Vec<Found>,
}

impl Plan {
    /// Whether the save writes the file.
    #[must_use]
    pub fn writes(&self) -> bool {
        !self.steps.is_empty()
    }

    /// What the file has after the save, if that writes it.
    #[must_use]
    pub fn tags(&self) -> Option<&Tags> {
        self.writes().then_some(&self.after)
    }

    /// Whether nothing changes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.library.is_empty()
    }
}

/// Plan a save of a file for which the library has `kept`. Without that it does not have the file,
/// which then has to take all of the edits.
///
/// The file gets what it can hold of a value that only the library can keep, such as the year of a
/// date, and otherwise loses its old one, which the edit has replaced. A value that the library
/// kept goes into the file once the file can hold it.
///
/// The split of a text goes when the text becomes another one and no other split comes with it. The
/// file only gets the split of a text that it has, and also tells other programs the names in that.
///
/// # Errors
/// Returns an error if a value is a mistake, which neither of them takes, or if the library does not
/// have the file and the file cannot hold all of an edit.
pub fn plan(data: &Metadata, edits: &Fields, kept: Option<&Kept>) -> Result<Plan, Error> {
    let file = data.in_file();
    if let Some((field, reason)) = mistakes(file, edits) {
        return Err(Error::invalid(field, reason));
    }
    let none = Kept::default();
    let known = kept.unwrap_or(&none);
    let (shown, forgotten) = known.shown(&data.fields);
    let mut wanted = shown.clone();
    wanted.extend(edits.clone());
    split::follow(file, &mut wanted, edits);
    let values = Values {
        before: &data.fields,
        known: &shown,
        wanted: &wanted,
        edits,
    };
    let fields: Vec<_> = file.custom.fields().collect();
    let mut stays = Stays::default();
    let planner = loop {
        let mut planner = Planner::new(file, stays);
        planner.run(&values, &fields);
        if kept.is_some() || !planner.leave_more(&values) {
            break planner;
        }
        stays = planner.stays;
    };
    if kept.is_none()
        && let Some((field, reason)) = planner.unfit(&values)
    {
        return Err(Error::invalid(field, reason));
    }
    let mut plan = planner.finish(&values);
    if kept.is_some() {
        plan.library
            .extend(forgotten.into_iter().map(|field| (field, None)));
        plan.library
            .extend(planner.kept(&values, known, &mut plan.reasons));
    } else {
        planner.shorten(&values, &mut plan);
    }
    Ok(plan)
}

/// Why edits cannot be saved, if so: a mistake or, for a file outside the library, a value that the
/// file cannot hold.
#[must_use]
pub fn refusal(data: &Metadata, edits: &Fields, in_library: bool) -> Option<&'static str> {
    let file = data.in_file();
    let mistake = mistakes(file, edits);
    if in_library || mistake.is_some() {
        return mistake.map(|(_, reason)| reason);
    }
    let mut wanted = data.fields.clone();
    wanted.extend(edits.clone());
    split::follow(file, &mut wanted, edits);
    let values = Values {
        before: &data.fields,
        known: &data.fields,
        wanted: &wanted,
        edits,
    };
    let mut planner = Planner::new(file, Stays::default());
    planner.run(&values, &beside(edits.keys().copied()));
    planner.unfit(&values).map(|(_, reason)| reason)
}

/// What the file has of a tag after a save of these values, and why that is not all of them. `value`
/// gives those of any tag.
pub(super) fn outcome(
    file: InFile<'_>,
    field: Field,
    value: impl Fn(Field) -> Vec<String>,
) -> (Vec<String>, &'static str) {
    let fields = beside([field].into_iter());
    let companions = |field: &Field| [Some(*field), field.split(), field.names()];
    let all = fields.iter().flat_map(companions).flatten();
    let all: Vec<_> = all.collect();
    let before = all.iter().map(|&field| (field, owned(&file.values(field))));
    let before: Fields = before.collect();
    let wanted: Fields = all.into_iter().map(|field| (field, value(field))).collect();
    let values = Values {
        before: &before,
        known: &before,
        wanted: &wanted,
        edits: &wanted,
    };
    let mut planner = Planner::new(file, Stays::default());
    planner.run(&values, &fields);
    let reason = planner.reason(field, &wanted[&field]);
    (owned(&planner.values(field)), reason)
}

/// Whether a save gives any item of a tag in the file another value, although the tag is not edited.
#[must_use]
pub fn replaces(file: InFile<'_>, field: Field) -> bool {
    let fields = file.fields();
    let values = Values {
        before: &fields,
        known: &fields,
        wanted: &fields,
        edits: &Fields::new(),
    };
    let mut planner = Planner::new(file, Stays::default());
    planner.run(&values, &beside([field].into_iter()));
    let mut slots = file.custom.slots(field).iter();
    slots.any(|slot| {
        let Some(work) = planner.work(slot.key.location) else {
            return false;
        };
        let name = &slot.key.name;
        let before = read(work.kind, slot, &texts(work.kind, &work.items, name));
        let after = read(work.kind, slot, &work.texts(name));
        !before.is_empty() && !after.is_empty() && before != after
    })
}

/// Tags with those that decide about what a file holds of them: the number of a total, and the text
/// of a split.
fn beside(fields: impl Iterator<Item = Field>) -> Vec<Field> {
    let fields = fields.flat_map(|field| {
        let number = pair(field).map(|(number, _)| number);
        [number, field.companion_of().or(Some(field))]
    });
    let fields: BTreeSet<_> = fields.flatten().collect();
    fields.into_iter().collect()
}

/// The first edit with a value that is a mistake in any file, and why.
fn mistakes(file: InFile<'_>, edits: &Fields) -> Option<(Field, &'static str)> {
    let mut values = edits
        .iter()
        .flat_map(|(field, values)| values.iter().map(move |value| (*field, value)));
    values.find_map(|(field, value)| Some((field, mistake(file, field, value)?)))
}

impl Planner<'_> {
    /// Leave what is to be read and removed if the file would lose the value of a tag with it.
    /// Returns whether there is more of that than before.
    fn leave_more(&mut self, values: &Values<'_>) -> bool {
        let mut more = false;
        for field in self.unheld(values) {
            more |= self.stays.add(self.file, field);
        }
        more
    }

    /// The tags without an edit of which the file does not have all afterwards.
    fn unheld(&self, values: &Values<'_>) -> Vec<Field> {
        let wanted = values.wanted.iter().filter(|&(field, wanted)| {
            !values.asked(*field) && !wanted.is_empty() && !same_text(&self.values(*field), wanted)
        });
        wanted.map(|(field, _)| *field).collect()
    }

    /// List what a file outside the library loses of tags that are not to be removed, such as the
    /// month of a date in another version of `ID3v2`.
    fn shorten(&self, values: &Values<'_>, plan: &mut Plan) {
        for field in self.unheld(values) {
            let source = self.file.source(field);
            let Some((kind, _)) = source.and_then(|(key, _)| self.file.tags.get(key.location))
            else {
                continue;
            };
            let name = self.file.custom.name(field);
            plan.stays.retain(|found| found.name != name);
            let values = &values.wanted[&field];
            if plan
                .lost
                .iter()
                .any(|entry| entry.tag == kind && entry.name == name)
            {
                continue;
            }
            plan.lost.push(Found {
                tag: kind,
                name: name.to_owned(),
                values: values.clone(),
            });
        }
        // The issues have those of one kind of metadata together.
        plan.lost.sort_by_key(|found| found.tag.location());
    }

    /// The first edit that the file would not have all of, and why.
    fn unfit(&self, values: &Values<'_>) -> Option<(Field, &'static str)> {
        let mut changed = values.wanted.iter().filter(|(field, wanted)| {
            let before = values.before.get(field).map_or(&[][..], Vec::as_slice);
            !field.is_names() && before != *wanted
        });
        changed.find_map(|(&field, wanted)| {
            let after = self.values(field);
            let fits = match field.companion_of() {
                // One that a save leaves alone can stay, as it is not one of the new text.
                Some(tag) if wanted.is_empty() => {
                    split::split_of(&self.values(tag), &after).is_none()
                }
                _ => same_text(&after, wanted),
            };
            (!fits).then(|| (field, self.reason(field, wanted)))
        })
    }

    /// What changes of the values that only the library has.
    fn kept(
        &self,
        values: &Values<'_>,
        known: &Kept,
        reasons: &mut BTreeMap<Field, &'static str>,
    ) -> KeptChanges {
        let unchanged = values.edits.is_empty() && known.is_empty();
        if unchanged && !self.works.iter().any(Work::changes) {
            return KeptChanges::new();
        }
        let wanted = values.wanted.iter();
        let wanted = wanted.filter(|(field, _)| !field.is_names());
        let kept = wanted.map(|(&field, wanted)| {
            let after = self.values(field);
            let differs = after != *wanted;
            if differs {
                reasons.insert(field, self.reason(field, wanted));
            }
            let value = differs.then(|| KeptValue {
                values: wanted.clone(),
                in_file: owned(&after),
            });
            (field, value)
        });
        kept.filter(|(field, value)| known.get(*field) != value.as_ref())
            .collect()
    }

    fn finish(&self, values: &Values<'_>) -> Plan {
        let stays = self.stays.fields.iter().filter_map(|&field| {
            let (key, values) = self.file.source(field)?;
            let (kind, _) = self.file.tags.get(key.location)?;
            Some(found(kind, self.file.custom.name(field), &values))
        });
        let mut plan = Plan {
            stays: stays.chain(self.data.iter().cloned()).collect(),
            ..Plan::default()
        };
        if !self.works.iter().any(Work::changes) {
            return plan;
        }
        plan.after = self.works.iter().filter_map(Work::after).collect();
        for work in self.works.iter().filter(|work| work.changes()) {
            let removed = work.before.filter(|_| work.usage.removes());
            plan.steps.push(Step {
                kind: removed.map_or(work.kind, |(kind, _)| kind),
                edits: removed.is_none().then(|| work.edits.clone()),
            });
        }
        let lost = self.works.iter();
        plan.lost = lost
            .flat_map(|work| self.lost(work, values, &plan.after))
            .collect();
        plan
    }

    /// What goes with one kind of metadata, and no tag has in the file `after` the save.
    fn lost(&self, work: &Work<'_>, values: &Values<'_>, after: &Tags) -> Vec<Found> {
        let Some((kind, items)) = work.before else {
            return Vec::new();
        };
        let removed = work.usage.removes();
        let mut lost = Vec::new();
        let mut add = |name: &str, texts: &[&str]| {
            if !texts.is_empty() {
                lost.push(found(kind, name, texts));
            }
        };
        for (key, _) in items.iter() {
            let data = items.descriptions(kind.location(), key);
            let mut texts = items.values(key);
            // The key in the file after a save, which can convert the tag to another version.
            let stays = after.get(work.location);
            let now = matched_key(
                key,
                key.len() == 3 || !data.is_empty(),
                kind,
                work.kind,
                items,
                stays.map(|(_, items)| items),
            );
            // Another item can have the same key by then, such as musicians in ID3v2.3 credits. An
            // edit also replaces an older frame, such as `TYER` with `TDRC`.
            let stays = stays.map_or_else(Vec::new, |(kind, items)| text::texts(kind, items, &now));
            texts.retain(|text| !text.is_empty());
            let owners: Vec<_> = self
                .file
                .owners(
                    kind,
                    if key.len() == 3 || !data.is_empty() {
                        &now
                    } else {
                        key
                    },
                )
                .collect();
            if !removed && !work.edited(&now) {
                // A conversion to another version can still shorten a date that no edit replaces,
                // such as one in a field that its tag ignores. A tag with a value keeps it in
                // another way, or has it listed.
                if kind != work.kind && text::id3_timestamp(&now) && texts != stays {
                    let wanted = |field| values.wanted.get(field).is_some_and(|v| !v.is_empty());
                    match owners.first() {
                        None => add(key, &texts),
                        Some(field) if !wanted(field) => add(self.file.custom.name(*field), &texts),
                        Some(_) => {}
                    }
                }
                continue;
            }
            texts.retain(|text| !stays.contains(text));
            if !data.is_empty() {
                let owner = owners.first().map(|&field| self.file.custom.name(field));
                let named =
                    kind.location() == Location::Id3 && super::binary::family(key).is_some();
                add(if named { key } else { owner.unwrap_or(key) }, &data);
            }
            // The catch-all supplies no tag value. A different owner's rating, for
            // example, cannot take the place of this one.
            if self.file.custom.mapped_key(kind.location(), key) != key {
                add(key, &texts);
                continue;
            }
            if owners.is_empty() && !has(after, key, |value| !value.is_empty()) {
                add(key, &texts);
            }
            for field in owners {
                // The split of a text and the names in it follow the text.
                let text = field.companion_of().unwrap_or(field);
                let related = [Some(text), text.split(), Some(field)];
                let mut related = related.into_iter().flatten();
                if related.any(|field| values.asked(field)) {
                    continue;
                }
                // Compare the file before and after the save. The library can have a more
                // precise value, such as a date with a month where the file has only a year.
                let remaining = self.values(field);
                if !remaining.is_empty() {
                    let before = values.before.get(&field).filter(|texts| !texts.is_empty());
                    if !stays.is_empty()
                        || before.is_none_or(|before| same_text(&remaining, before))
                    {
                        continue;
                    }
                }
                let name = self.file.custom.name(field);
                if super::keys::RELEASE.contains(&field) && super::release_key(kind.location(), key)
                {
                    // The value belongs to just one tag. List an unknown number once.
                    let mapped = texts.iter().filter_map(|text| {
                        let (tag, value) =
                            text::release(text).unwrap_or((Field::ReleaseType, text));
                        (tag == field).then_some(value)
                    });
                    add(name, &mapped.collect::<Vec<_>>());
                } else if pair(field).is_some_and(|(_, total)| total == field) {
                    add(name, &self::total(&texts));
                } else {
                    add(name, &texts);
                }
            }
        }
        lost
    }
}

fn found(tag: TagKind, name: &str, values: &[impl AsRef<str>]) -> Found {
    Found {
        tag,
        name: name.to_owned(),
        values: owned(values),
    }
}

/// Whether values are the same as one text.
pub(super) fn same_text(one: &[Cow<'_, str>], other: &[String]) -> bool {
    one == other || one.join(SEPARATOR) == other.join(SEPARATOR)
}

/// Whether a file has a value under a key that another kind of metadata uses for something without a
/// tag, such as `ReplayGain`. `ID3v2` has it as user text.
pub(super) fn has(tags: &Tags, key: &str, matches: impl Fn(&str) -> bool) -> bool {
    let key = key.strip_prefix("TXXX:").unwrap_or(key);
    let mut items = tags.iter().flat_map(|(_, items)| items.entries());
    items.any(|(own, value, kind)| {
        let own = own.strip_prefix("TXXX:").unwrap_or(own);
        own.eq_ignore_ascii_case(key) && kind == super::ItemContent::Value && matches(value)
    })
}

/// Match an original field to its key after conversion or replacement by an edit.
pub(super) fn matched_key<'a>(
    key: &'a str,
    data: bool,
    old: TagKind,
    kind: TagKind,
    before: &Items,
    after: Option<&'a Items>,
) -> Cow<'a, str> {
    let name = converted_key(key, data, old, kind);
    if let Some(after) = after
        && !after.contains(&name)
        && (matches!(kind, TagKind::Ape | TagKind::Riff) || matches!(key, "TYER" | "TORY"))
        && let Some((new, _)) = after
            .iter()
            .find(|(new, _)| !before.contains(new) && names(kind.location(), new, &name))
    {
        return new.into();
    }
    name
}
