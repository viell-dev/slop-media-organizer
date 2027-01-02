//! What a save makes of a file: what it writes to each kind of metadata and takes out of it, and
//! what the library has to keep, as the file has no place for it.

mod images;

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use super::{
    Error, Field, Fields, Format, InFile, Items, Kept, KeptChanges, KeptValue, Location, Metadata,
    NativeKey, SEPARATOR, TagKind, Tags, Use,
    custom::{Form, Slot},
    id3v1,
    keys::same_key,
    musicians::{self, LIST},
    pictures,
    split::{self, SPLITTABLE, Texts},
    text::{self, Fit, converted, converted_key, encode, fit, mistake, names, read, texts},
    values::{first, get, owned, within},
};
use crate::{
    subtracks::{self, Key, chapters},
    tr_mark,
};
pub use images::Stuck;

/// Why clearing a tag leaves a value in a file.
const READ_ONLY: &str = tr_mark!("The file still has a value in a field that a save leaves alone");
const NO_FIELD: &str =
    tr_mark!("The settings give this tag no field that a save writes in such files");
const NOT_ADDED: &str =
    tr_mark!("A save only updates the fields of this tag, and the file has none of them");
const COMMENT_STAYS: &str =
    tr_mark!("The comment is in its place, and the settings leave that alone");
const IS_DATA: &str = tr_mark!("This field cannot store text");
const IS_VIDEO: &str = tr_mark!("The app cannot write tags to this kind of video");
const IS_CD: &str = tr_mark!("Nothing can be saved on a CD");

/// New texts of items by their key. An item without any goes.
pub(super) type Edits = Vec<(String, Vec<String>)>;

/// One kind of metadata while a save is planned.
struct Work<'a> {
    before: Option<(TagKind, &'a Items)>,
    usage: Use,
    /// The kind that the file gets.
    kind: TagKind,
    /// What the file has, as a tag of that kind holds it.
    items: Cow<'a, Items>,
    edits: Edits,
    chapters: Option<chapters::Write>,
    pictures: Option<pictures::List>,
}

impl Work<'_> {
    /// An attached picture has a label in the index, but is outside the tags that a save writes.
    fn attached(&self, key: &str) -> bool {
        self.kind.location().is_matroska() && key.eq_ignore_ascii_case(super::matroska::PICTURE)
    }

    /// What an item has after the edits so far.
    fn texts(&self, key: &str) -> Vec<&str> {
        if self.usage.removes() {
            return Vec::new();
        }
        let mut edits = self.edits.iter();
        let edited = edits.find(|(edited, _)| same_key(self.kind.location(), edited, key));
        match edited {
            Some((_, texts)) => self.replaced(key, texts).collect(),
            None => texts(self.kind, &self.items, key),
        }
    }

    /// An edit of a comment or lyric replaces the first language. An empty list removes all languages
    /// on Tag Mapping. An empty first text clears only the one shown.
    fn replaced<'a>(&'a self, key: &str, edited: &'a [String]) -> impl Iterator<Item = &'a str> {
        let translated = self.kind.location() == Location::Id3 && text::translated(key);
        let later = (translated && !edited.is_empty()).then(|| self.items.values(key));
        edited
            .iter()
            .map(String::as_str)
            .filter(move |text| !translated || !text.is_empty())
            .chain(later.into_iter().flatten().skip(1))
    }

    fn set(&mut self, key: &str, texts: Vec<String>) {
        if self.attached(key) {
            return;
        }
        let mut edits = self.edits.iter_mut();
        match edits.find(|(edited, _)| same_key(self.kind.location(), edited, key)) {
            Some((_, edited)) => *edited = texts,
            None => self.edits.push((key.to_owned(), texts)),
        }
    }

    /// Remove entire items, including any earlier edits to them.
    fn remove_keys(&mut self, keys: Vec<String>) {
        for key in keys {
            self.set(&key, Vec::new());
        }
    }

    /// The kind that tells what a field can hold. A list of musicians that goes into the credits is
    /// still one of the former tag until then.
    fn kind_for(&self, key: &str) -> TagKind {
        match self.before {
            Some((before, items))
                if musicians::merge(key, before, self.kind) && items.contains(key) =>
            {
                before
            }
            _ => self.kind,
        }
    }

    /// Whether there is a list of musicians that the tag cannot have any more.
    fn loses_list(&self) -> bool {
        self.kind_for(LIST) != self.kind
    }

    /// Whether an item gets other texts.
    fn edited(&self, key: &str) -> bool {
        let mut edits = self.edits.iter();
        edits.any(|(edited, _)| names(self.kind.location(), edited, key))
    }

    /// Whether a conversion to another version shortens a date with these `texts` that no edit replaces,
    /// or leaves out an old part of one.
    fn shortens(
        &self,
        key: &str,
        texts: &[&str],
        saved: &Items,
        owner: Option<Field>,
        values: &Values<'_>,
    ) -> bool {
        if self.before.is_none_or(|(kind, _)| kind == self.kind) {
            return false;
        }
        let stays = text::texts(self.kind, saved, key);
        if text::part_of_date(key) {
            let date = saved.values("TDRC").first().copied().unwrap_or_default();
            let is_there = texts.iter().all(|part| text::has_part(date, key, part));
            return stays.is_empty() && !is_there;
        }
        if !text::id3_timestamp(key) || texts == stays {
            return false;
        }
        // A tag with a value keeps it in another way, or has it listed. A date can also be in a field
        // that its tag ignores.
        let wanted = |field| values.wanted.get(&field).is_some_and(|v| !v.is_empty());
        !owner.is_some_and(wanted)
    }

    /// Whether a save changes anything of it.
    fn changes(&self) -> bool {
        if self.chapters.is_some() || self.pictures.is_some() {
            return true;
        }
        match self.before {
            Some((before, items)) => {
                // Ogg files keep empty comments, as they need them, and Matroska files tags that
                // are not about the whole file.
                let stays = [
                    Location::Vorbis,
                    Location::MatroskaAudio,
                    Location::MatroskaVideo,
                ];
                let empty = stays.contains(&self.kind.location())
                    && items.keys().all(|key| self.attached(key));
                self.usage.removes() && !empty || before != self.kind || !self.edits.is_empty()
            }
            None => !self.edits.is_empty(),
        }
    }

    /// What the file has of it afterwards, if anything.
    fn after(&self) -> Option<(TagKind, Items)> {
        if self.usage.removes() {
            if !self.kind.location().is_matroska() {
                return None;
            }
            let stay: Items = self
                .items
                .entries()
                .filter(|(key, ..)| self.attached(key))
                .collect();
            return (!stay.is_empty()).then_some((self.kind, stay));
        }
        // Metadata that a save does not write stays as it is, also with the IDs of an older version
        // in a second ID3v2 tag.
        if !self.changes() {
            return self.before.map(|(kind, items)| (kind, items.clone()));
        }
        if self.edits.is_empty() && self.pictures.is_none() {
            return Some((self.kind, self.items.clone().into_owned()));
        }
        let stay = self.items.entries().filter(|(key, _, _)| !self.edited(key));
        let new = self.edits.iter().flat_map(|(key, texts)| {
            self.replaced(key, texts)
                .map(move |text| (key.as_str(), text, super::ItemContent::Value))
        });
        let items: Items = stay.chain(new).collect();
        (!items.is_empty()).then_some((self.kind, items))
    }
}

/// What to leave in a file although it is to be read and removed, as nothing else has a place for it.
#[derive(Default)]
struct Stays {
    locations: BTreeSet<Location>,
    keys: Vec<(Location, String)>,
    /// The tags that have their values there. The library can take those.
    fields: Vec<Field>,
    /// The lists of subtracks there, which nothing else has.
    lists: Vec<Found>,
    pictures: Vec<Stuck>,
    /// Whether the user has edited the file.
    edited: bool,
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
                // Without this, other programs could still show what an edit has replaced.
                usage = if stays.edited && file.format.writes(location) {
                    Use::Update
                } else {
                    Use::Read
                };
            }
            let attaches = location.is_matroska() && file.format.writes(location);
            if before.is_none() && usage != Use::Write && !attaches {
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
                before,
                usage,
                kind,
                items,
                edits: Vec::new(),
                chapters: None,
                pictures: None,
            })
        });
        let mut works: Vec<_> = works.collect();
        // A Lyrics3 tag is only found with the ID3v1 tag behind it.
        let goes = |work: &Work<'_>| work.kind == TagKind::Id3v1 && work.usage.removes();
        if works.iter().any(goes) {
            let mut lyrics = works.iter_mut();
            if let Some(lyrics) = lyrics.find(|work| work.kind == TagKind::Lyrics3) {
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
        self.works
            .iter()
            .find(|work| work.kind.location() == location)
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
    /// out what is to be removed. Whether the user has `edited` them says if they are apart.
    fn store(&mut self, field: Field, values: Option<&[String]>, edited: bool) {
        if field == Field::Subtracks {
            self.remove_lists();
            return;
        }
        let slots = self.file.custom.slots(field);
        let listed = slots
            .iter()
            .any(|slot| slot.form == Form::Musicians && slot.key.usage.reads());
        for slot in slots {
            let location = slot.key.location;
            let mut works = self.works.iter_mut();
            let work = works.find(|work| work.kind.location() == location && work.usage.writes());
            let Some(work) = work else {
                continue;
            };
            let usage = match within(work.usage, slot.key.usage) {
                // The tag is in this kind of metadata already, but only the text field stays.
                Use::Update if listed && work.loses_list() => slot.key.usage,
                usage => usage,
            };
            let reason = match (usage, values) {
                (Use::Write | Use::Update, Some(values))
                    if field == Field::License && location == Location::Id3 =>
                {
                    write_license(work, slots, slot, usage, values, edited)
                }
                (Use::Write | Use::Update, Some(values)) => {
                    // A cell gives a list one value for each musician, unless the tag loses it.
                    let divides = slot.form == Form::Musicians && (!edited || work.loses_list());
                    let stored = || work.texts(&slot.key.name);
                    let apart = divides.then(|| musicians::apart(&stored(), values));
                    write(work, field, slot, usage, apart.as_deref().unwrap_or(values))
                }
                (Use::Take, _) if self.stays.has(slot) => None,
                (Use::Take | Use::Remove, _) => {
                    if slot.key.catch_all() {
                        let keys = self.file.custom.covered(&work.items, &slot.key);
                        work.remove_keys(keys.map(str::to_owned).collect());
                        continue;
                    }
                    let data = work.items.descriptions(location, &slot.key.name);
                    if !data.is_empty() {
                        if usage == Use::Take {
                            self.data.push(found(
                                work.kind,
                                Some(field),
                                self.file.custom.display_name(field),
                                &data,
                            ));
                        } else {
                            work.set(&slot.key.name, Vec::new());
                        }
                        continue;
                    }
                    let texts = work.texts(&slot.key.name);
                    let without = slot.form == Form::Total && total(&texts).is_empty();
                    if !texts.is_empty() && !without {
                        let rest = encode(work.kind, slot, &texts, Fit::default());
                        work.set(&slot.key.name, rest.values);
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

    /// Plan the whole save: every tag, what goes as no tag has it, and the comment of an `ID3v1`
    /// tag. A split comes after its text, as it has to fit what the file will hold of that.
    fn run(&mut self, values: &Values<'_>, fields: &[Field]) {
        let whole = |field: &&Field| field.companion_of().is_none();
        for field in fields.iter().filter(whole) {
            let edited = values.asked(*field);
            self.store(*field, values.for_save(self.file, *field), edited);
        }
        for tag in SPLITTABLE.into_iter().filter(|tag| fields.contains(tag)) {
            self.split(tag, values);
        }
        self.remove_unmapped();
        self.merge_musicians();
        self.cut_comment();
    }

    /// Put the musicians into the list of all people if the tag becomes one of `ID3v2.3`, which only
    /// has that. If their role there is a tag, it keeps the people that the tag has. No tag has the
    /// others there, so that a save which removes such items only leaves those that no text has.
    fn merge_musicians(&mut self) {
        let custom = self.file.custom;
        let Some(at) = self.works.iter().position(Work::loses_list) else {
            return;
        };
        let work = &mut self.works[at];
        let kind = work.kind;
        let list = owned(&work.texts(LIST));
        work.set(LIST, Vec::new());
        let musicians: Vec<_> = list.iter().map(String::as_str).collect();
        let mut in_text = Vec::new();
        for (field, _) in custom.owners(kind, LIST) {
            self.reasons.entry(field).or_insert(musicians::NO_LIST);
            if custom.rules().remove_unmapped {
                in_text.extend(musicians::apart(&musicians, &owned(&self.values(field))));
            }
        }
        let work = &mut self.works[at];
        for musician in musicians {
            let (key, name) = musicians::credit(musician);
            let mut owners = custom.owners(kind, &key);
            let has_tag = owners.any(|(_, slot)| slot.key.usage != Use::Ignore);
            if name.is_empty() || has_tag || in_text.contains(&musicians::text(musician).into()) {
                continue;
            }
            let mut names = owned(&work.texts(&key));
            names.push(name.to_owned());
            work.set(&key, names);
        }
    }

    /// Take every item that is in the list of no tag out of the metadata that a save writes, if the
    /// user chose so.
    fn remove_unmapped(&mut self) {
        let file = self.file;
        if !file.custom.rules().remove_unmapped {
            return;
        }
        for work in self.works.iter_mut().filter(|work| work.usage.writes()) {
            let keys = work.items.keys().filter(|key| {
                // No tag has the chapters of a recording, but the app uses them.
                file.custom.owners(work.kind, key).next().is_none()
                    && !subtracks::is_source(work.kind.location(), key)
            });
            work.remove_keys(keys.map(str::to_owned).collect());
        }
    }

    /// Store this list of the songs in the recording as the first text under a key, where others
    /// stay, or take out all that are there.
    fn list_songs(&mut self, key: &Key, text: Option<&str>) {
        let usage = self.file.list_use(key.location, &key.name);
        if !(usage.writes() || usage == Use::Take && text.is_none()) {
            return;
        }
        let mut works = self.works.iter_mut();
        let work = works.find(|work| work.kind.location() == key.location && work.usage.writes());
        if let Some(work) = work {
            let others = owned(&work.texts(&key.name)).into_iter().skip(1);
            let first = text.map(str::to_owned).into_iter();
            let texts = first.chain(others.filter(|_| text.is_some()));
            work.set(&key.name, texts.collect());
        }
    }

    /// Some programs read only ID3 once a WAV file has that tag. Give it the XML list in
    /// RIFF INFO too, but never start a save or create a tag just for this.
    fn copy_wav_list(&mut self) -> Option<[(TagKind, &'static str); 2]> {
        const LIST: &str = "SBTR";
        const MIX: &str = "TXXX:#Helium2 MixTag";
        if !matches!(self.file.format, Format::Wav | Format::Rf64 | Format::Bw64) {
            return None;
        }
        let updates = |location, name| {
            self.file.list_use(location, name) == Use::Update
                && self
                    .file
                    .custom
                    .keys(Field::Subtracks)
                    .any(|key| key.is(location, name) && key.usage == Use::Update)
        };
        if !updates(Location::Riff, LIST) || !updates(Location::Id3, MIX) {
            return None;
        }
        let riff = self.work(Location::Riff)?;
        let &text = riff.texts(LIST).first()?;
        subtracks::read_helium(text)?;
        let text = text.to_owned();
        let id3 = self
            .works
            .iter_mut()
            .find(|work| work.kind.location() == Location::Id3)?;
        if !id3.usage.writes()
            || id3.items.keys().any(|key| key.eq_ignore_ascii_case(MIX))
            || id3.edited(MIX)
            || id3.after().is_none()
        {
            return None;
        }
        id3.set(MIX, vec![text]);
        Some([(TagKind::Riff, LIST), (id3.kind, MIX)])
    }

    /// Take out the lists of subtracks that are to be removed. Those that are to be read as well only
    /// go once their songs are listed elsewhere.
    fn remove_lists(&mut self) {
        for stored in subtracks::all_keys(self.file) {
            let mut works = self.works.iter_mut();
            let key = stored.source.key().filter(|_| stored.usage == Use::Remove);
            if let Some(key) = key
                && let Some(work) = works.find(|work| work.kind.location() == key.location)
                && work.usage.writes()
            {
                work.set(&key.name, Vec::new());
            }
        }
    }

    /// Store texts under keys that belong to no tag.
    fn add_items(&mut self, items: &[(NativeKey, Vec<String>)]) {
        for (key, texts) in items {
            let mut works = self.works.iter_mut();
            let work = works.find(|work| work.kind.location() == key.location);
            if let Some(work) = work.filter(|work| work.usage.writes()) {
                work.set(&key.name, texts.clone());
            }
        }
    }

    fn chapters(&mut self, change: &chapters::Change) {
        let location = change.kind.location();
        let work = self
            .works
            .iter_mut()
            .find(|work| work.kind.location() == location);
        let Some(work) = work.filter(|work| work.usage.writes()) else {
            return;
        };
        match &change.write {
            chapters::Write::Comments(items) => {
                for (key, texts) in items {
                    work.set(key, texts.clone());
                }
            }
            chapters::Write::Id3(list) => {
                let mut frames = Vec::new();
                if let Some(list) = list {
                    let description = super::ItemContent::Description;
                    frames.push(("CTOC", super::binary::data(list.table.len()), description));
                    frames.extend(
                        list.frames
                            .iter()
                            .map(|frame| ("CHAP", super::binary::data(frame.len()), description)),
                    );
                }
                let items = work
                    .items
                    .entries()
                    .filter(|(key, _, _)| !matches!(*key, "CHAP" | "CTOC"));
                let frames = frames
                    .iter()
                    .map(|(key, value, content)| (*key, value.as_str(), *content));
                work.items = Cow::Owned(items.chain(frames).collect());
                work.chapters = Some(change.write.clone());
            }
            write => work.chapters = Some(write.clone()),
        }
    }

    /// Store the split of a tag, if it is one of the text that the file has, and tell other
    /// programs the names in it.
    fn split(&mut self, tag: Field, values: &Values<'_>) {
        let Some(field) = tag.split() else {
            return;
        };
        let text = owned(&self.values(tag));
        let (wanted, old) = (get(values.wanted, field), get(values.before, field));
        let fits = |split: &[String]| split::split_of(&text, split).is_some();
        let edited = values.asked(tag) || values.asked(field);
        // The file can have a shorter text than the library, with a split of its own.
        let cleared =
            wanted.is_empty() && (values.asked(field) || values.known.contains_key(&field));
        let new = if fits(wanted) {
            Some(wanted)
        } else if fits(old) && !cleared {
            Some(old)
        } else {
            None
        };
        // One that fits no text any more only goes with an edit. Another program left it.
        let stale = new.is_none() && !edited && wanted == old;
        self.store(field, new.or((!stale).then_some(&[])), edited);

        let Some(others) = tag.names() else {
            return;
        };
        let split_after = owned(&self.values(field));
        let in_file = Texts {
            before: (get(values.before, tag), old),
            after: (&text, &split_after),
        };
        let library = Texts {
            before: (get(values.known, tag), get(values.known, field)),
            after: (get(values.wanted, tag), wanted),
        };
        let source = self.file.source(others);
        // Those that the app only reads are for one program alone.
        let own = source
            .as_ref()
            .is_some_and(|(slot, _)| self.file.usage(&slot.key) != Use::Read);
        let stored = source.map_or_else(Vec::new, |(_, values)| owned(&values));
        // An imported split already fits before the save, but can still lack the names.
        let imported = stored.is_empty()
            && !wanted.is_empty()
            && self
                .file
                .source(field)
                .is_some_and(|(slot, _)| slot.form == Form::Bars);
        let names = split::names_after(&stored, own, library, in_file, edited || imported);
        let names = names.or_else(|| own.then_some(stored));
        self.store(others, names.as_deref(), edited);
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
        if custom
            .owners(work.kind, id3v1::COMMENT)
            .any(|(_, slot)| slot.key.usage.writes())
        {
            work.set(id3v1::COMMENT, vec![cut]);
            return;
        }
        // A tag with a track has no such comment, so that the track is new.
        work.edits.retain(|(key, _)| key != id3v1::NUMBER);
        for (field, _) in custom.owners(work.kind, id3v1::NUMBER) {
            self.reasons.insert(field, COMMENT_STAYS);
        }
    }

    /// Why the file does not have the wanted values of a tag afterwards.
    fn reason(&self, field: Field, wanted: &[String]) -> &'static str {
        match self.file.format {
            Format::Cd => return IS_CD,
            format if !format.metadata().iter().any(|own| format.writes(own.0)) => {
                return IS_VIDEO;
            }
            _ => {}
        }
        if wanted.is_empty() {
            return READ_ONLY;
        }
        if let Some(reason) = self.reasons.get(&field) {
            return reason;
        }
        let written = self
            .file
            .custom
            .keys(field)
            .any(|key| self.file.usage(key).writes());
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
        let Some((Slot { key, .. }, _)) = file.source(field) else {
            return false;
        };
        if file.usage(key) != Use::Take || self.fields.contains(&field) {
            return false;
        }
        self.fields.push(field);
        self.keys.push((key.location, key.name.clone()));
        if file.custom.rules().of(file.format, key.location) == Use::Take {
            self.locations.insert(key.location);
        }
        true
    }

    /// Leave the lists of subtracks that are to be read and removed, except for these, whose songs
    /// are listed elsewhere by then.
    fn keep_lists(&mut self, file: InFile<'_>, songs: &[(&Key, Option<&str>)]) {
        for stored in subtracks::all_keys(file) {
            let is_taken = stored.usage == Use::Take;
            let Some(key) = stored.source.key() else {
                continue;
            };
            if !is_taken && !file.custom.leaves_lists() {
                continue;
            }
            let lines = subtracks::lines(&stored, file.custom);
            let moves = songs
                .iter()
                .any(|(moved, text)| *moved == key && text.is_none());
            let Some((kind, _)) = file.tags.get(key.location) else {
                continue;
            };
            if moves || lines.is_empty() {
                continue;
            }
            if file.custom.rules().of(file.format, key.location) == Use::Take {
                self.locations.insert(key.location);
            }
            if is_taken {
                let name = stored.source.heading();
                let list = found(kind, Some(Field::Subtracks), &name, &lines);
                self.lists.push(list);
            }
        }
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

/// Picard reads both ID3 license fields as separate values. With the default mapping, keep a
/// single address in an existing link and use the text field for everything else.
fn write_license(
    work: &mut Work<'_>,
    slots: &[Slot],
    slot: &Slot,
    usage: Use,
    values: &[String],
    edited: bool,
) -> Option<&'static str> {
    use gtk::glib::{Uri, UriFlags};

    let address = |url: &str| {
        url.bytes().all(|byte| byte.is_ascii_graphic())
            && Uri::parse(url, UriFlags::NONE)
                .is_ok_and(|uri| uri.host().is_some_and(|host| !host.is_empty()))
    };
    let link = matches!(values, [url] if address(url));
    let has_link = || {
        work.texts("WCOP")
            .first()
            .is_some_and(|url| !url.is_empty())
    };
    if slot.key.name == "WCOP" && !link && !values.is_empty() {
        // The text can name the license that the link points to.
        if !edited || usage == Use::Update && !has_link() {
            return None;
        }
        write(work, Field::License, slot, usage, &[]);
        return Some(tr_mark!("WCOP holds one web address"));
    }
    let redundant = link
        && slot.key.default
        && slot.key.name == "TXXX:LICENSE"
        && slots
            .iter()
            .any(|slot| slot.key.default && slot.key.is(Location::Id3, "WCOP"))
        && has_link();
    let values = if redundant { &[] } else { values };
    write(work, Field::License, slot, usage, values)
}

/// Whether numbers differ in nothing but zeros at the start.
fn same_numbers(one: &[Cow<'_, str>], other: &[String]) -> bool {
    one.iter()
        .map(|text| text.trim_start_matches('0'))
        .eq(other.iter().map(|text| text.trim_start_matches('0')))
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
    let kind = work.kind_for(key);
    let stored = work.texts(key);
    let now = read(kind, slot, &stored);
    let same = now == values
        // A total behind its number can be written like that.
        || usage == Use::Update && slot.form == Form::Total && same_numbers(&now, values);
    let as_written = text::as_written(slot, &stored);
    if same && as_written || usage == Use::Update && !text::has_value(kind, slot, &stored) {
        return None;
    }
    let data = work.items.descriptions(slot.key.location, key);
    if !data.is_empty() || !slot.key.accepts_text() {
        return (!values.is_empty()).then_some(IS_DATA);
    }
    // Never truncate an identifier or join several into one. Keep an existing frame intact.
    if slot.key.is(Location::Id3, super::binary::MUSICBRAINZ)
        && !values.is_empty()
        && !matches!(values, [id] if (1..=64).contains(&id.len()) && id.bytes().all(|b| (32..=126).contains(&b)))
    {
        return Some(tr_mark!(
            "A MusicBrainz UFID holds one ID of up to 64 printable ASCII characters"
        ));
    }
    let track = work.kind == TagKind::Id3v1 && !work.texts(id3v1::NUMBER).is_empty();
    let fit = fit(kind, field, slot, values, track);
    let unchanged = match slot.form {
        Form::R128 => stored == fit.values,
        // The encoded text decides.
        Form::Rating(_) => false,
        _ => now == fit.values && as_written,
    };
    if unchanged {
        return fit.reason;
    }
    let mut encoded = encode(kind, slot, &stored, fit);
    if slot.key.location == Location::Id3
        && text::translated(key)
        && encoded.values.is_empty()
        && stored.len() > 1
    {
        encoded.values.push(String::new());
    }
    let same = matches!(slot.form, Form::Rating(_)) && stored == encoded.values;
    if !(same || encoded.values.is_empty() && stored.is_empty()) {
        work.set(key, encoded.values);
    }
    encoded.reason
}

/// The displayed values with the edits, and the splits that follow from them. A save without edits
/// wants the displayed values, including any that only the library has.
fn wanted<'a>(file: InFile<'_>, shown: &'a Fields, edits: &Fields) -> Cow<'a, Fields> {
    if edits.is_empty() {
        return Cow::Borrowed(shown);
    }
    let mut wanted = shown.clone();
    wanted.extend(edits.clone());
    split::follow(file, &mut wanted, edits);
    Cow::Owned(wanted)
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
    fn for_save(&self, file: InFile<'_>, field: Field) -> Option<&[String]> {
        let wanted = self.wanted.get(&field)?.as_slice();
        if self.asked(field) {
            return Some(wanted);
        }
        // A cleared cell kept in the library must not clear the next language on every save.
        if wanted.is_empty() && file.can_hide_translation(field) {
            return None;
        }
        // Do not copy a fallback to the main field on an unrelated save. Earlier edits kept
        // in the library and fields the user chose to move or write still count.
        if field == Field::Lyrics && self.before.get(&field).is_some_and(|old| old == wanted) {
            let chosen = file.custom.keys(field).any(|key| {
                let usage = file.usage(key);
                usage == Use::Take || !key.default && usage.writes()
            });
            if !chosen {
                return None;
            }
        }
        Some(wanted)
    }

    fn asked(&self, field: Field) -> bool {
        self.edits.contains_key(&field)
    }
}

/// A value that a file no longer has after a save, or that stays although it is to be removed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Found {
    /// The metadata that has it.
    pub tag: TagKind,
    /// The tag, if mapped. Different tags can share a translated name.
    pub field: Option<Field>,
    /// The label of the tag, or the original key of an unmapped item.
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
    pub(super) chapters: Option<chapters::Write>,
    pub(super) pictures: Option<pictures::List>,
}

/// What a save does with a file.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Plan {
    /// What it changes in the file, in this order.
    pub(super) steps: Vec<Step>,
    /// What the file has afterwards.
    pub(super) after: Tags,
    /// The two fields to name in **Info** when a save copies a list of subtracks.
    pub(super) copied_list: Option<[(TagKind, &'static str); 2]>,
    /// Its pictures before and after the save, for each kind of metadata in which that matters.
    pub(super) pictures: pictures::Edit,
    /// What changes in the library.
    pub library: KeptChanges,
    /// Why a value stays in the library, including one kept by an earlier save.
    pub(super) reasons: BTreeMap<Field, &'static str>,
    /// What the file loses, as no tag has it afterwards.
    pub lost: Vec<Found>,
    /// What stays in the file, as nothing else has a place for it.
    pub stays: Vec<Found>,
    /// The pictures that stay in the file, each with its own reason.
    pub stuck: Vec<Stuck>,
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
/// Returns an error if a value is a mistake, which neither of them takes, or if the library does
/// not have the file and the file cannot hold all of an edit.
pub fn plan(data: &Metadata, edits: &Fields, kept: Option<&Kept>) -> Result<Plan, Error> {
    plan_with(data, edits, kept, &Others::default())
}

/// What a save changes besides the values of tags.
#[derive(Clone, Copy, Default)]
pub(crate) struct Others<'a> {
    /// Other texts for the lists of the songs in the recording, which are under these keys. The file
    /// only gets one if the settings let a save write this kind of metadata.
    pub(crate) songs: &'a [(&'a Key, Option<&'a str>)],
    pub(crate) chapters: Option<&'a chapters::Change>,
    pub(crate) pictures: Option<&'a pictures::Edit>,
    /// Texts under keys that belong to no tag.
    pub(crate) items: &'a [(NativeKey, Vec<String>)],
}

/// The same with other changes.
///
/// # Errors
/// Returns the errors of [`plan`], and one if the settings no longer let a save change the pictures.
pub(crate) fn plan_with(
    data: &Metadata,
    edits: &Fields,
    kept: Option<&Kept>,
    others: &Others<'_>,
) -> Result<Plan, Error> {
    let file = data.in_file();
    if let Some((field, reason)) = mistakes(file, edits) {
        return Err(Error::invalid(field, reason));
    }
    let none = Kept::default();
    let known = kept.unwrap_or(&none);
    let (shown, forgotten) = known.shown(&data.fields);
    let wanted = wanted(file, &shown, edits);
    let values = Values {
        before: &data.fields,
        known: &shown,
        wanted: &wanted,
        edits,
    };
    let fields: Vec<_> = file.custom.fields().collect();
    let mut stays = Stays {
        edited: !edits.is_empty() || others.pictures.is_some(),
        ..Stays::default()
    };
    stays.keep_lists(file, others.songs);
    let (mut planner, lists) = loop {
        let mut planner = Planner::new(file, stays);
        planner.run(&values, &fields);
        for (key, text) in others.songs {
            planner.list_songs(key, *text);
        }
        if let Some(change) = others.chapters {
            planner.chapters(change);
        }
        planner.add_items(others.items);
        let lists = others.pictures.map(|edit| planner.edit_pictures(edit));
        let lists = lists.transpose();
        let lists = lists.map_err(|reason| Error::invalid(Field::Pictures, reason))?;
        let mut lists = lists.unwrap_or_default();
        planner
            .attached_pictures(data.pictures.as_deref(), &mut lists)
            .map_err(|reason| Error::invalid(Field::Pictures, reason))?;
        let mut more = planner.move_pictures(data.pictures.as_deref(), &mut lists);
        more |= kept.is_none() && planner.leave_more(&values);
        if !more {
            break (planner, lists);
        }
        stays = planner.stays;
    };
    if kept.is_none()
        && let Some((field, reason)) = planner.unfit(&values).next()
    {
        return Err(Error::invalid(field, reason));
    }
    let mut plan = planner.finish(&values);
    plan.pictures = pictures::Edit { lists };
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

/// Why the edit of a tag cannot be saved, if so: a mistake or, for a file outside the library, a value
/// that the file cannot hold. The number of a total decides about that too, so `edits` has to have
/// one for it if there is any.
#[must_use]
pub fn refusal(
    data: &Metadata,
    field: Field,
    edits: &Fields,
    in_library: bool,
) -> Option<&'static str> {
    let file = data.in_file();
    let is_own = |of: Field| of == field || of.companion_of() == Some(field);
    let (own, others): (Fields, Fields) = edits
        .iter()
        .map(|(field, values)| (*field, values.clone()))
        .partition(|(of, _)| is_own(*of));
    let mistake = mistakes(file, &own);
    if in_library || mistake.is_some() {
        return mistake.map(|(_, reason)| reason);
    }
    let edits = if mistakes(file, &others).is_some() {
        &own
    } else {
        edits
    };
    let wanted = wanted(file, &data.fields, edits);
    let values = Values {
        before: &data.fields,
        known: &data.fields,
        wanted: &wanted,
        edits,
    };
    let mut planner = Planner::new(file, Stays::default());
    planner.run(&values, &beside(edits.keys().copied()));
    let mut unfit = planner.unfit(&values).filter(|(of, _)| is_own(*of));
    unfit.next().map(|(_, reason)| reason)
}

/// Why a save cannot make an edit of the pictures of a file, if so, such as after a change of the
/// settings.
pub(crate) fn pictures_refusal(data: &Metadata, edit: &pictures::Edit) -> Option<&'static str> {
    let others = Others {
        pictures: Some(edit),
        ..Others::default()
    };
    match plan_with(data, &Fields::new(), Some(&Kept::default()), &others) {
        Err(Error::InvalidValue { reason, .. }) => Some(reason),
        _ => None,
    }
}

/// What the file has of a tag after a save of these values, and why that is not all of them.
/// `value` gives those of any tag.
pub(super) fn outcome(
    file: InFile<'_>,
    field: Field,
    value: impl Fn(Field) -> Vec<String>,
) -> (Vec<String>, &'static str) {
    let fields = beside([field].into_iter());
    let all = fields.iter().copied().flat_map(Field::panels);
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

/// Whether a save gives any item of a tag in the file another value, although the tag is not
/// edited.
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
        let stored = texts(work.kind, &work.items, name);
        let before = read(work.kind, slot, &stored);
        let after = read(work.kind, slot, &work.texts(name));
        let written = !before.is_empty() && !after.is_empty();
        written && (before != after || !text::as_written(slot, &stored))
    })
}

/// Tags with those that decide about what a file holds of them: the number of a total, and the text
/// of a split.
fn beside(fields: impl Iterator<Item = Field>) -> Vec<Field> {
    let fields = fields.flat_map(|field| [field.number(), field.companion_of().or(Some(field))]);
    let fields: BTreeSet<_> = fields.flatten().collect();
    fields.into_iter().collect()
}

/// The first edit with a value that is a mistake in any file, and why.
pub(crate) fn mistakes(file: InFile<'_>, edits: &Fields) -> Option<(Field, &'static str)> {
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
            let Some((kind, _)) =
                source.and_then(|(slot, _)| self.file.tags.get(slot.key.location))
            else {
                continue;
            };
            plan.stays.retain(|found| found.field != Some(field));
            let values = &values.wanted[&field];
            if plan
                .lost
                .iter()
                .any(|entry| entry.tag == kind && entry.field == Some(field))
            {
                continue;
            }
            plan.lost.push(Found {
                tag: kind,
                field: Some(field),
                name: self.file.custom.display_name(field).to_owned(),
                values: values.clone(),
            });
        }
        // The issues have those of one kind of metadata together.
        plan.lost.sort_by_key(|found| found.tag.location());
    }

    /// The edits that the file would not have all of, and why.
    fn unfit(&self, values: &Values<'_>) -> impl Iterator<Item = (Field, &'static str)> {
        let changed = values.wanted.iter().filter(|(field, wanted)| {
            let before = get(values.before, **field);
            !field.is_names() && before != *wanted
        });
        changed.filter_map(|(&field, wanted)| {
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

    fn finish(&mut self, values: &Values<'_>) -> Plan {
        let stays = self.stays.fields.iter().filter_map(|&field| {
            let (slot, values) = self.file.source(field)?;
            let (kind, _) = self.file.tags.get(slot.key.location)?;
            Some(found(
                kind,
                Some(field),
                self.file.custom.display_name(field),
                &values,
            ))
        });
        let mut plan = Plan {
            stays: stays
                .chain(self.data.iter().cloned())
                .chain(self.stays.lists.iter().cloned())
                .collect(),
            stuck: self.stays.pictures.clone(),
            ..Plan::default()
        };
        if !self.works.iter().any(Work::changes) {
            return plan;
        }
        plan.copied_list = self.copy_wav_list();
        plan.after = self.works.iter().filter_map(Work::after).collect();
        plan.after.chapters.clone_from(&self.file.tags.chapters);
        for work in self.works.iter().filter(|work| work.changes()) {
            let removed = work.before.filter(|_| work.usage.removes());
            let chapters = &mut plan.after.chapters;
            if work.kind.location() == Location::Id3
                && let Some(list) = chapters
                && list.kind == subtracks::ChapterKind::Id3
            {
                if removed.is_some() {
                    *chapters = None;
                } else if work.before.is_some_and(|(before, _)| before != work.kind) {
                    *list = super::id3::chapters::converted(list, work.kind).into();
                }
            }
            if let Some(write) = &work.chapters {
                *chapters = write.after(chapters.as_deref(), work.kind);
            }
            plan.steps.push(Step {
                chapters: work.chapters.clone(),
                pictures: work.pictures.clone(),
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
        let saved = after.get(work.kind.location());
        for key in items.keys() {
            let mut add = |field: Option<Field>, texts: &[&str]| {
                if !texts.is_empty() {
                    let name = field.map_or(key, |field| self.file.custom.display_name(field));
                    lost.push(found(kind, field, name, texts));
                }
            };
            if work.attached(key)
                && pictures::attached_use(self.file, kind.location()) != Use::Remove
            {
                continue;
            }
            let mut texts = items.values(key);
            // The key in the file after a save, which can convert the tag to another version.
            let now = matched_key(key, kind, work.kind, items, saved.map(|(_, items)| items));
            // Another item can have the same key by then, such as musicians in ID3v2.3 credits. An
            // edit also replaces an older frame, such as `TYER` with `TDRC`.
            let stays = saved.map_or_else(Vec::new, |(kind, items)| text::texts(kind, items, &now));
            texts.retain(|text| !text.is_empty());
            let original = converted_key(key, kind);
            let mut owners = self.file.custom.owners(kind, &original).peekable();
            // What compares the lists after the save says what goes with one.
            if self.file.list_of_subtracks(kind, key).is_some() {
                continue;
            }
            // Musicians can go into the credits, and from there with another edit.
            let merged = musicians::merge(key, kind, work.kind);
            if !removed && !merged && !work.edited(&now) && !work.attached(key) {
                let owner = owners.peek().map(|(field, _)| *field);
                if let Some((_, items)) = saved
                    && work.shortens(&now, &texts, items, owner, values)
                {
                    add(owner.filter(|_| !text::part_of_date(&now)), &texts);
                }
                continue;
            }
            texts.retain(|text| !stays.contains(text));
            if merged && let Some((_, credits)) = saved {
                texts.retain(|text| !musicians::credited(credits, text));
            }
            let shown = musicians::shown(key, &texts);
            let mut texts: Vec<_> = shown.iter().map(|text| &**text).collect();
            let data = items.descriptions(kind.location(), key);
            // Pictures have moved by then.
            let moved = work.usage == Use::Take
                && pictures::pictured(kind.location(), key)
                && pictures::chosen(self.file, kind, key).reads();
            if !data.is_empty() && !moved {
                let owner = owners.peek().map(|(field, _)| *field);
                let named =
                    kind.location() == Location::Id3 && super::binary::family(key).is_some();
                add(if named { None } else { owner }, &data);
            }
            // The catch-all supplies no tag value. A different owner's rating, for
            // example, cannot take the place of this one.
            if self.file.custom.mapped_key(kind.location(), key) != key {
                add(None, &texts);
                continue;
            }
            if owners.peek().is_none() && !has(after, key, |value| !value.is_empty()) {
                add(None, &texts);
            }
            for (field, slot) in owners {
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
                        // Such a tag has its value from the first of several texts.
                        if matches!(slot.form, Form::R128 | Form::Rating(_)) {
                            let first = items.values(key).first().copied();
                            texts.retain(|text| Some(*text) != first);
                            add(Some(field), &texts);
                        }
                        continue;
                    }
                }
                if let Form::Release(_) = slot.form {
                    // The value belongs to just one tag. List an unknown number once.
                    let mapped = texts.iter().filter_map(|text| {
                        let (tag, value) =
                            text::release(text).unwrap_or((Field::ReleaseType, text));
                        (tag == field).then_some(value)
                    });
                    add(Some(field), &mapped.collect::<Vec<_>>());
                } else if field.number().is_some() {
                    add(Some(field), &self::total(&texts));
                } else {
                    add(Some(field), &texts);
                }
            }
        }
        lost
    }
}

fn found(tag: TagKind, field: Option<Field>, name: &str, values: &[impl AsRef<str>]) -> Found {
    Found {
        tag,
        field,
        name: name.to_owned(),
        values: owned(values),
    }
}

/// Whether values are the same as one text.
pub(super) fn same_text(one: &[Cow<'_, str>], other: &[String]) -> bool {
    one == other || one.join(SEPARATOR) == other.join(SEPARATOR)
}

/// Whether a file has a value under a key that another kind of metadata uses for something without
/// a tag, such as `ReplayGain`. `ID3v2` has it as user text.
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
    old: TagKind,
    kind: TagKind,
    before: &Items,
    after: Option<&'a Items>,
) -> Cow<'a, str> {
    let name = converted_key(key, old);
    if let Some(after) = after
        && !after.contains(&name)
        && (matches!(kind, TagKind::Ape | TagKind::Riff) || text::date_frame(key).is_some())
        && let Some(new) = after
            .keys()
            .find(|new| !before.contains(new) && names(kind.location(), new, &name))
    {
        return new.into();
    }
    name
}
