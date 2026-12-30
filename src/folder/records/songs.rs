//! The songs within the open files, each with a row of its own.

use std::{borrow::Cow, collections::BTreeMap, iter, sync::Arc, time::Duration};

use super::{Entry, Records, Row, State};
use crate::{
    folder::{Column, SEPARATOR, duration},
    grid::{Branch, NO_VALUE, RecordId},
    subtracks::{
        self, Beside, KeptSong, KeptSongs, Listed, Rewritten, SongEdits, Source, is_none,
        kept_after, same_songs,
    },
    tags::{
        self, Custom, Error, Field, Fields, Kept, LibraryValue, Metadata, Plan, Split, pictures,
    },
    tr_mark, translation,
};

const NOT_WRITTEN: &str =
    tr_mark!("The settings do not let a save write the list of subtracks in this file");
const NOT_YET: &str =
    tr_mark!("The list of subtracks can hold it by now, and gets it once it is edited");
/// Why the library has to know that a song has no value.
const EMPTY: &str =
    tr_mark!("A list of subtracks cannot say that one has no value where its file has one");
/// The number under which edits are for a song that the file does not have any more.
const GONE_SONG: u32 = 0;
/// Why those cannot be saved.
const GONE: &str =
    tr_mark!("Another program has changed the list of subtracks. This one is not in it any more");

/// What to open of a file.
#[derive(Clone, Debug, Default)]
pub struct Opened {
    /// Whether it has a row of its own.
    pub file: bool,
    /// The songs within it that have one.
    pub songs: Vec<Listed>,
    /// Whether those are shown at first if the file has a row.
    pub expanded: bool,
}

/// A song that has a row.
#[derive(Debug)]
pub(super) struct OpenSong {
    /// The song as it was last seen.
    seen: Listed,
    /// Which of the songs of its file this is, once that has been read, unless it is gone.
    place: Option<usize>,
}

/// The songs that a file has.
#[derive(Debug)]
pub(super) struct SongList {
    source: Source,
    /// Whether a save can write what lists them.
    writable: bool,
    songs: Vec<(Listed, Kept)>,
}

/// One song of a file that was read.
#[derive(Clone, Copy)]
pub(super) struct Song<'a> {
    entry: &'a Entry,
    list: &'a SongList,
    listed: &'a Listed,
    kept: &'a Kept,
}

/// The pending edits of one file.
#[derive(Clone, Debug, Default)]
pub struct FileEdits {
    /// Those of its own tags.
    pub tags: Fields,
    /// Those of the songs in it.
    pub songs: SongEdits,
    /// That of its pictures.
    pub pictures: Option<Arc<pictures::Edit>>,
}

impl FileEdits {
    /// Whether any is for the file itself.
    pub(super) fn of_file(&self) -> bool {
        !self.tags.is_empty() || self.pictures.is_some()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.of_file() && self.songs.is_empty()
    }
}

/// What a save does with a file and with the songs in it, or why it cannot. One can fail without the
/// other if they are not stored in the same place.
#[derive(Debug)]
pub struct Planned {
    /// What becomes of the file, unless it is left alone.
    pub file: Option<Result<Plan, String>>,
    /// What becomes of its songs, if any has edits.
    pub songs: Option<Result<SongPlan, String>>,
}

/// What a save does with the songs in a file.
#[derive(Clone, Debug)]
pub struct SongPlan {
    /// What the sheet beside the file gets, if that lists the songs and changes. Songs that are
    /// listed in the tags of the file are part of the plan for those.
    pub sheet: Option<Rewritten>,
    /// Whether they are listed in the tags of the file.
    pub in_tags: bool,
    /// The other lists of the same songs in the tags of the file, which change with the one that
    /// counts. They are part of the plan for those.
    pub also: Vec<&'static str>,
    /// What the library has for them, which it cannot have for a file that it does not know.
    pub kept: KeptSongs,
}

impl SongPlan {
    /// Whether the save of the songs changes the tags of the file.
    #[must_use]
    pub fn needs_tags(&self) -> bool {
        self.in_tags || !self.also.is_empty()
    }
}

impl Entry {
    /// Find the songs of a file that was read or has changed.
    pub(super) fn find_songs(&mut self) {
        self.songs = self.list_songs().map(Box::new);
    }

    fn list_songs(&self) -> Option<SongList> {
        let data = self.metadata()?;
        let (beside, length) = (self.sheet.as_ref(), data.properties.duration());
        let source = subtracks::find(&data.tags, beside, length).next()?.source;
        let listed = subtracks::list(&data.tags, beside, length);
        let kept = self.kept.as_ref().map_or(&[][..], Kept::songs);
        let (kept, _) = subtracks::of_songs(kept, &listed);
        Some(SongList {
            writable: source
                .location()
                .is_none_or(|location| subtracks::is_writable(data, location)),
            source,
            songs: listed.into_iter().zip(kept).collect(),
        })
    }

    pub(super) fn song(&self, place: usize) -> Option<Song<'_>> {
        let list = self.songs.as_deref()?;
        let (listed, kept) = list.songs.get(place)?;
        Some(Song {
            entry: self,
            list,
            listed,
            kept,
        })
    }

    /// Plan what a save of these edits does. The file itself is left alone without any for it if
    /// `leave` is set.
    fn plan_with_songs(&self, edits: &FileEdits, leave: bool) -> Planned {
        let data = self.metadata().expect("a loaded file");
        let describe = |error: Error| error.describe(&data.custom);
        let alone = || {
            let others = tags::Others {
                pictures: edits.pictures.as_deref(),
                ..tags::Others::default()
            };
            let plan = || tags::plan_with(data, &edits.tags, self.kept.as_ref(), &others);
            (!leave || edits.of_file()).then(|| plan().map_err(describe))
        };
        if edits.songs.is_empty() {
            return Planned {
                file: alone(),
                songs: None,
            };
        }
        match self.plan_songs(data, edits) {
            Ok((file, songs)) => Planned {
                file: file.map(Ok).or_else(alone),
                songs: Some(Ok(songs)),
            },
            Err(error) => {
                let error = describe(error);
                let in_tags = self
                    .songs
                    .as_ref()
                    .is_some_and(|list| list.source.location().is_some());
                Planned {
                    // Its new tags would lack the edits of the songs.
                    file: if in_tags {
                        Some(Err(error.clone()))
                    } else {
                        alone()
                    },
                    songs: Some(Err(error)),
                }
            }
        }
    }

    /// What becomes of the songs, and of the file if they are listed in there.
    fn plan_songs(
        &self,
        data: &Metadata,
        edits: &FileEdits,
    ) -> Result<(Option<Plan>, SongPlan), Error> {
        let songs = &edits.songs;
        for edits in songs.values() {
            if let Some((field, reason)) = tags::mistakes(data.in_file(), &with_values(edits)) {
                return Err(Error::invalid(field, reason));
            }
        }
        let gone = || Error::invalid(Field::Title, GONE);
        if songs.contains_key(&GONE_SONG) {
            return Err(gone());
        }
        let (beside, length) = (self.sheet.as_ref(), data.properties.duration());
        let list = self.songs.as_deref().ok_or_else(gone)?;
        let new = Rewritten::new(&data.tags, beside, length, songs).ok_or_else(gone)?;
        let others = Rewritten::others(data, beside, songs);
        let in_tags = new.source.location().is_some();
        let plan = if in_tags || !others.is_empty() {
            let lists = iter::once(&new).filter(|_| in_tags).chain(&others);
            let texts = lists.clone().filter(|list| list.changes());
            let texts = texts.filter_map(|list| Some((list.source.key()?, Some(&*list.after))));
            let others = tags::Others {
                songs: &texts.collect::<Vec<_>>(),
                chapters: lists.clone().find_map(|list| list.chapters.as_ref()),
                pictures: edits.pictures.as_deref(),
                items: &[],
            };
            let plan = tags::plan_with(data, &edits.tags, self.kept.as_ref(), &others);
            Some(plan?)
        } else {
            None
        };
        let after = {
            let written = plan.as_ref().and_then(Plan::tags);
            let sheet = beside.map(|beside| {
                if in_tags {
                    beside.clone()
                } else {
                    Beside::planned(&new.after)
                }
            });
            subtracks::list(written.unwrap_or(&data.tags), sheet.as_ref(), length)
        };
        let before: Vec<_> = list
            .songs
            .iter()
            .map(|(listed, _)| listed.clone())
            .collect();
        let kept = self.kept.as_ref().map_or(&[][..], Kept::songs);
        let kept = kept_after(&before, &after, kept, songs);
        if self.kept.is_none()
            && let Some((field, value)) = kept.after.iter().find_map(|song| song.kept.iter().next())
        {
            return Err(Error::invalid(field, list.reason(field, &value.values)));
        }
        let sheet = (!in_tags && new.changes()).then_some(new);
        Ok((
            plan,
            SongPlan {
                sheet,
                in_tags,
                also: others.iter().map(|list| list.source.name()).collect(),
                kept,
            },
        ))
    }
}

impl SongList {
    /// Why it does not hold a value of a song, if so.
    fn misfit(&self, field: Field, value: &str) -> Option<&'static str> {
        let unwritable = (!self.writable).then_some(NOT_WRITTEN);
        unwritable.or_else(|| self.source.misfit(field, value))
    }

    /// Why only the library has these values of a song.
    fn reason(&self, field: Field, values: &[String]) -> &'static str {
        if values.is_empty() {
            return EMPTY;
        }
        let reason = self.misfit(field, &values.join(SEPARATOR));
        reason.unwrap_or(NOT_YET)
    }
}

/// The edits that give a song a value.
fn with_values(edits: &Fields) -> Fields {
    let edits = edits.iter().filter(|(_, values)| !is_none(values));
    edits
        .map(|(field, values)| (*field, values.clone()))
        .collect()
}

impl<'a> Song<'a> {
    /// The values that are stored for this song or that only the library has for it.
    fn own(&self, field: Field) -> &'a [String] {
        let listed = self.listed.own(field);
        self.kept.values(field, listed).unwrap_or(listed)
    }

    /// The values of a field, which are those of the file where the song has none.
    pub(super) fn values(&self, field: Field) -> Vec<String> {
        if self.listed.has(field, self.kept) {
            return self.own(field).to_vec();
        }
        self.inherited(field)
    }

    fn inherited(&self, field: Field) -> Vec<String> {
        let of_file = || {
            let values = self.entry.values(field).iter();
            values.map(|value| value.as_str().into()).collect()
        };
        let values = self.listed.inherited(field, self.kept, of_file);
        values.into_iter().map(Cow::into_owned).collect()
    }

    /// The text of a field as its cell shows it.
    fn shown(field: Field, values: impl Fn(Field) -> Vec<String>) -> String {
        let text = values(field);
        let split = field.split().map_or_else(Vec::new, &values);
        match tags::split_of(&text, &split) {
            Some(split) => split.to_owned(),
            None => text.join(SEPARATOR),
        }
    }

    pub(super) fn text(&self, column: Column, custom: &Custom) -> Option<Cow<'a, str>> {
        Some(match column {
            Column::Tag(Field::Pictures) => return None,
            Column::Tag(field) if self.is_kept_empty(field) => NO_VALUE.into(),
            Column::Tag(field) => Self::shown(field, |field| self.values(field)).into(),
            Column::Duration => self
                .length()
                .map_or(Cow::Borrowed(""), |length| duration(length).into()),
            Column::Kept => {
                let in_list = |field| self.listed.own(field).to_vec();
                self.kept.names(in_list, custom).into()
            }
            // That of the file says nothing about one song in it.
            Column::Size => "".into(),
            _ => return None,
        })
    }

    pub(super) fn length(&self) -> Option<Duration> {
        let whole = self.entry.metadata()?.properties.duration();
        self.listed.part.length(Some(whole))
    }

    /// Whether a column shows what the file has.
    pub(super) fn subdued(&self, column: Column) -> bool {
        column.of_file(|field| self.listed.has(field, self.kept))
    }

    /// Whether it has no value although it would have that of the file.
    fn is_kept_empty(&self, field: Field) -> bool {
        self.listed.has(field, self.kept)
            && self.own(field).is_empty()
            && self.listed.follows(field, self.kept)
    }

    /// Whether it can be.
    pub(super) fn keeps_empty(&self, field: Field) -> bool {
        self.entry.kept.is_some() && self.listed.follows(field, self.kept)
    }

    /// What the cell of a field shows without a value of its own, if that is what the file has.
    pub(super) fn without_value(&self, field: Field) -> Option<String> {
        // Those of the recording are only in its own row.
        if field == Field::Pictures {
            return None;
        }
        let follows = self.listed.follows(field, self.kept);
        follows.then(|| Self::shown(field, |field| self.inherited(field)))
    }

    /// The values that a cell with this text gives its tag, and the split that it has, if the text
    /// is one. The list has one text for each field.
    pub(super) fn divided(&self, field: Field, text: &str) -> (Vec<String>, Vec<String>) {
        if let Some(values) = crate::folder::values::edited(text, || false) {
            return (values, Vec::new());
        }
        if let Some(split) = field.split().and_then(|_| Split::new(text)) {
            return (vec![split.text()], vec![text.to_owned()]);
        }
        if text == NO_VALUE {
            return (vec![String::new()], Vec::new());
        }
        let values = self.values(field);
        if text.is_empty() || values.join(SEPARATOR) != text {
            let text = Some(text.to_owned()).filter(|text| !text.is_empty());
            return (text.into_iter().collect(), Vec::new());
        }
        (values, Vec::new())
    }

    /// Why an edit cannot be saved, if so.
    pub(super) fn refusal(&self, field: Field, text: &str) -> Option<&'static str> {
        let data = self.entry.metadata()?;
        let (values, split) = self.divided(field, text);
        if is_none(&values) {
            return self.entry.kept.is_none().then_some(EMPTY);
        }
        let mut edits = Fields::from([(field, values)]);
        edits.extend(field.split().map(|field| (field, split)));
        if let Some((_, reason)) = tags::mistakes(data.in_file(), &edits) {
            return Some(reason);
        }
        if self.entry.kept.is_some() {
            return None;
        }
        let mut values = edits.iter().filter(|(_, values)| !values.is_empty());
        values.find_map(|(field, values)| self.list.misfit(*field, &values.join(SEPARATOR)))
    }

    /// What to know about the value of a field, if only the library has it, or is to have it once
    /// this text is saved.
    pub(super) fn remark(&self, field: Field, edit: Option<&str>) -> Option<String> {
        self.entry.kept.as_ref()?;
        let reason = match edit {
            Some("") => return None,
            Some(NO_VALUE) => EMPTY,
            Some(text) => {
                let (values, _) = self.divided(field, text);
                self.list.misfit(field, &values.join(SEPARATOR))?
            }
            None => {
                let listed = self.listed.own(field);
                let kept = self.kept.values(field, listed)?;
                if !kept.is_empty() && kept.join(SEPARATOR) == listed.join(SEPARATOR) {
                    return None;
                }
                self.list.reason(field, kept)
            }
        };
        Some(tags::only_kept(field, reason))
    }

    pub(super) fn has_place(&self, field: Field) -> bool {
        self.list.writable && self.list.source.has_place(field)
    }

    pub(super) fn editable(&self, field: Field) -> bool {
        let hidden = |value: &String| value.contains('\0');
        field != Field::Pictures
            && (self.entry.kept.is_some() || self.has_place(field))
            && !self.listed.own(field).iter().any(hidden)
    }
}

impl OpenSong {
    fn new(seen: Listed) -> Self {
        Self { seen, place: None }
    }

    pub(super) const fn place(&self) -> Option<usize> {
        self.place
    }

    pub(super) const fn number(&self) -> u32 {
        self.seen.number
    }
}

impl Records {
    /// Give the songs within the files rows too, each after its file.
    ///
    /// # Panics
    ///
    /// Panics if there is not one for each file, or if there are more rows than fit in a `u32`.
    #[must_use]
    pub fn with_songs(mut self, opened: Vec<Opened>) -> Self {
        assert_eq!(opened.len(), self.entries.len(), "one for each file");
        self.rows.clear();
        self.branches.clear();
        for (file, opened) in opened.into_iter().enumerate() {
            let next =
                |rows: &Vec<Row>| RecordId(u32::try_from(rows.len()).expect("row count fits u32"));
            let first = next(&self.rows);
            self.entries[file].row = first;
            if opened.file {
                self.rows.push(Row { file, song: None });
            }
            let mut children = Vec::new();
            for song in opened.songs {
                children.push((next(&self.rows), song.number));
                let song = Some(OpenSong::new(song));
                self.rows.push(Row { file, song });
            }
            if opened.file && !children.is_empty() {
                self.branches.push(Branch {
                    key: i64::from(first.0),
                    parent: first,
                    children,
                });
            }
        }
        self
    }

    /// Whether a valid record is a song within a file.
    #[must_use]
    pub fn is_song(&self, record: RecordId) -> bool {
        self.rows[record.0 as usize].song.is_some()
    }

    /// What part of its recording a song covers now. Files and songs that are gone have none.
    #[must_use]
    pub fn song_part(&self, record: RecordId) -> Option<crate::player::Part> {
        Some(self.song(record)?.listed.part)
    }

    /// Whether any song has a row.
    #[must_use]
    pub fn has_songs(&self) -> bool {
        self.rows.iter().any(|row| row.song.is_some())
    }

    /// The first record of each file, in the order in which the files were given.
    #[must_use]
    pub fn files(&self) -> Vec<RecordId> {
        self.entries.iter().map(|entry| entry.row).collect()
    }

    /// Which of the files that were given a valid record is of.
    #[must_use]
    pub fn place(&self, record: RecordId) -> usize {
        self.rows[record.0 as usize].file
    }

    /// The records of the songs in the file of a valid record, as far as they have some.
    #[must_use]
    pub fn songs_beside(&self, record: RecordId) -> Vec<RecordId> {
        self.rows_of(self.rows[record.0 as usize].file)
            .filter(|record| self.is_song(*record))
            .collect()
    }

    /// The records of a file.
    pub(super) fn rows_of(&self, file: usize) -> impl Iterator<Item = RecordId> + use<'_> {
        let first = self.entries[file].row;
        let rows = (first.0..).zip(&self.rows[first.0 as usize..]);
        rows.take_while(move |(_, row)| row.file == file)
            .map(|(record, _)| RecordId(record))
    }

    /// The song that a valid record shows, once its file has been read.
    pub(super) fn song(&self, record: RecordId) -> Option<Song<'_>> {
        let row = &self.rows[record.0 as usize];
        let place = row.song.as_ref()?.place()?;
        self.entries[row.file].song(place)
    }

    /// The CUE sheet beside the file of a valid record.
    #[must_use]
    pub fn sheet(&self, record: RecordId) -> Option<&Beside> {
        self.entry(record).sheet.as_ref()
    }

    /// Have the sheet beside the file of a valid record as it is now.
    pub fn set_sheet(&mut self, record: RecordId, sheet: Option<Beside>) {
        let file = self.rows[record.0 as usize].file;
        self.entries[file].sheet = sheet;
        self.find_songs(file);
    }

    /// Find the songs that have rows among those that a file has now.
    pub(super) fn find_songs(&mut self, file: usize) {
        let rows: Vec<_> = self
            .rows_of(file)
            .filter(|record| self.is_song(*record))
            .collect();
        let entry = &mut self.entries[file];
        entry.find_songs();
        if rows.is_empty() || matches!(entry.state, State::Loading) {
            return;
        }
        let songs = entry.songs.as_deref().map_or(&[][..], |list| &list.songs);
        let now: Vec<_> = songs.iter().map(|(listed, _)| listed).collect();
        let open = |record: &RecordId| self.rows[record.0 as usize].song.as_ref();
        let before: Vec<_> = rows.iter().filter_map(open).collect();
        // A save gives songs new titles, but leaves all of them where they are.
        let there = |song: &&OpenSong| {
            let now = song.place.and_then(|place| now.get(place));
            now.is_some_and(|now| now.part == song.seen.part)
        };
        let places = if before.iter().all(there) {
            before.iter().map(|song| song.place).collect()
        } else {
            let before = before.iter().map(|song| song.seen.identity());
            let now = now.iter().map(|song| song.identity());
            same_songs(&before.collect::<Vec<_>>(), &now.collect::<Vec<_>>())
        };
        let seen: Vec<_> = places
            .into_iter()
            .map(|place| (place, place.map(|place| now[place].clone())))
            .collect();
        for (record, (place, now)) in rows.into_iter().zip(seen) {
            if let Some(song) = &mut self.rows[record.0 as usize].song {
                song.place = place;
                song.seen = now.unwrap_or_else(|| song.seen.clone());
            }
        }
    }

    /// Edits of files and songs by the first record of each file.
    #[must_use]
    pub fn by_file(&self, edits: BTreeMap<RecordId, Fields>) -> BTreeMap<RecordId, FileEdits> {
        let mut files = BTreeMap::<_, FileEdits>::new();
        for (record, edits) in edits {
            let row = &self.rows[record.0 as usize];
            let file = files.entry(self.entries[row.file].row).or_default();
            match &row.song {
                None => file.tags = edits,
                Some(song) => {
                    let gone = song.place().is_none();
                    let number = if gone { GONE_SONG } else { song.number() };
                    file.songs.insert(number, edits);
                }
            }
        }
        files
    }

    /// Plan what a save of a loaded file with these edits does to it, to its songs and to what the
    /// library keeps. `record` is the first of the file. Without edits, a save leaves a file alone
    /// that failed last time, and one of which only songs are open.
    ///
    /// # Panics
    ///
    /// Panics if the file is not loaded.
    #[must_use]
    pub fn plan_all(&self, record: RecordId, edits: &FileEdits) -> Planned {
        let leave = self.is_song(record)
            || self.unsaved.contains_key(&record)
            || self
                .blocked(record)
                .is_some_and(|block| block.unavailable.is_some());
        self.entry(record).plan_with_songs(edits, leave)
    }

    /// The values that only the library has for each song with a row, once these edits are saved.
    pub(super) fn library_values(
        &self,
        file: usize,
        planned: Option<&SongPlan>,
    ) -> Vec<(RecordId, Vec<LibraryValue>)> {
        let custom = self.columns.custom();
        let rows = self.rows_of(file).filter_map(|record| {
            let song = self.song(record)?;
            let planned = planned.map(|plan| {
                let of_song = |kept: &&KeptSong| kept.part == song.listed.part;
                plan.kept.after.iter().find(of_song).map(|kept| &kept.kept)
            });
            let kept = planned.unwrap_or(Some(song.kept))?;
            let values = kept.iter().filter_map(|(field, value)| {
                let values = kept.values(field, &value.in_file)?;
                Some(LibraryValue {
                    field,
                    tag: custom.display_name(field).to_owned(),
                    values: values.to_vec(),
                    in_file: value.in_file.clone(),
                    reason: translation::find(song.list.reason(field, values)),
                })
            });
            Some((record, values.collect()))
        });
        rows.filter(|(_, values): &(_, Vec<_>)| !values.is_empty())
            .collect()
    }
}
