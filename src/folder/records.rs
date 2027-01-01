//! One grid record per audio file, filled in as its tags are read, and one per song within them.

mod recovery;
mod songs;

pub use recovery::{Blocked, Unavailable};

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ffi::OsStr,
    mem,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use super::{Album, Column, Columns, names::Skip};
use crate::{
    grid::{self, Branch, CellId, FieldId, Mark, NO_VALUE, Part, RecordId, Source, Symbols},
    issues::Issue,
    subtracks::{Beside, KeptSong, Late, is_none},
    tags::{
        self, Custom, Field, Fields, Found, InFile, Kept, KeptChanges, Location, Metadata, Plan,
        Preview, SaveChange, Split, Stuck, TagKind, Tags, ValueChange, Version, pictures,
    },
    tr, tr_in, translation,
};

/// Separates the values of a multi-valued field in its cell text.
pub use crate::tags::SEPARATOR;
pub use songs::{FileEdits, Opened, Planned, SongPlan};
use songs::{OpenSong, SongList};

/// The audio files of a folder as grid records, in the order they were given. The songs within them
/// can have records too.
#[derive(Debug)]
pub struct Records {
    root: PathBuf,
    columns: Columns,
    /// The files, each once.
    entries: Vec<Entry>,
    /// What each record shows. Those of one file are together, with that first.
    rows: Vec<Row>,
    branches: Vec<Branch>,
    playing: Option<(RecordId, Mark)>,
    progress: Progress,
    /// Why the last save of a file failed, until the file is edited again.
    unsaved: HashMap<RecordId, String>,
    /// The files that the next save tries again without an edit. Those that could not be saved are among
    /// them until their edits are discarded, and those of which only the songs were saved, with what the
    /// other lists of them in the tags still lack.
    due: HashMap<usize, Late>,
    /// What a failed save found, including for edits that Undo can bring back.
    blocked: HashMap<usize, Blocked>,
    /// Why the last bulk edit skipped a file, until the file is edited.
    skipped: HashMap<RecordId, Cow<'static, str>>,
    /// Calculated tempos in this editor only, even when the column is hidden.
    pub(super) tempos: HashMap<RecordId, crate::tempo::Tempo>,
    /// The edits of the pictures in each file, with those that an undo can bring back. The grid has
    /// their numbers.
    pictures: HashMap<RecordId, Vec<Arc<pictures::Edit>>>,
    /// Whether a list of subtracks that a save takes out of the tags rather goes beside the file.
    subtracks_beside: bool,
    outlook: RefCell<Outlook>,
}

/// What a save would do to the files.
#[derive(Debug, Default)]
struct Outlook {
    /// What they would lose.
    issues: HashMap<RecordId, Vec<Issue>>,
    /// Why the edits of these files cannot be saved.
    refused: HashMap<usize, Refused>,
    /// What the info button lists, in record order.
    previews: BTreeMap<RecordId, Preview>,
    /// The number of files with edits that it would write.
    edited: usize,
    /// The same for the songs within files.
    edited_songs: usize,
    /// The files without any that it would write.
    others: BTreeSet<RecordId>,
    /// The files that were read, edited or written since this was found.
    stale: HashSet<usize>,
}

/// Why a save would refuse the edits of one file, such as a date that does not exist.
#[derive(Debug)]
struct Refused {
    /// Those of the file itself.
    file: Option<String>,
    /// Those of the songs in it.
    songs: Option<String>,
}

/// What a save does to a record that its cells do not show.
#[derive(Clone, Debug)]
pub struct Changed {
    /// The record.
    pub record: RecordId,
    /// The full path of its file.
    pub path: PathBuf,
    /// The number of the song within that, if it is one.
    pub song: Option<u32>,
    /// What happens to it.
    pub preview: Preview,
}

/// What one record shows.
#[derive(Debug)]
struct Row {
    /// Its file, among the entries.
    file: usize,
    /// The song within that, if it is not the file itself.
    song: Option<OpenSong>,
}

#[derive(Debug)]
struct Entry {
    path: PathBuf,
    state: State,
    /// The values that only the library has, or `None` if it cannot keep any for the file.
    kept: Option<Kept>,
    /// The album that the library has the file in.
    album: Option<Album>,
    /// The versions that the file has had, as each save replaces it.
    versions: Vec<Version>,
    /// The first record of the file.
    row: RecordId,
    /// The CUE sheet beside the file.
    sheet: Option<Beside>,
    /// The songs in it, once it is read.
    songs: Option<Box<SongList>>,
}

impl Entry {
    fn metadata(&self) -> Option<&Metadata> {
        match &self.state {
            State::Loaded(data) => Some(data),
            _ => None,
        }
    }

    /// The values of a field in the file.
    fn in_file(&self, field: Field) -> &[String] {
        let values = self.metadata().and_then(|data| data.fields.get(&field));
        values.map_or(&[], Vec::as_slice)
    }

    /// The values of a field. Those that only the library has take the place of the file's.
    fn values(&self, field: Field) -> &[String] {
        let in_file = self.in_file(field);
        let kept = self.kept.as_ref().filter(|_| self.metadata().is_some());
        kept.and_then(|kept| kept.values(field, in_file))
            .unwrap_or(in_file)
    }

    /// The values of a field as one text, without its split.
    fn joined(&self, field: Field) -> Cow<'_, str> {
        match self.values(field) {
            [] => Cow::Borrowed(""),
            [value] => Cow::Borrowed(value.as_str()),
            values => values.join(SEPARATOR).into(),
        }
    }

    /// The values that a cell with this text gives its tag, and the split that it has, if the text
    /// is one.
    ///
    /// The text that the tag has stands for its own values. In another one, the separator is between
    /// two if the tag is one with a [list](super::values::is_list) of them, or has several now. In the
    /// text of an artist or a title, it is a part of that.
    fn divided(&self, data: &Metadata, field: Field, text: &str) -> (Vec<String>, Vec<String>) {
        // Even where the file can only take one text, a library can index the values separately.
        let in_file = data.in_file().multiple(field);
        let several = self.kept.is_some() || in_file;
        if let Some(values) = super::values::edited(text, || several) {
            return (values, Vec::new());
        }
        let is_list = several && super::values::is_list(field);
        let (values, split) = if let Some(split) = field.split().and_then(|_| Split::new(text)) {
            (vec![split.text()], vec![text.to_owned()])
        } else if self.joined(field) == text {
            (self.values(field).to_vec(), Vec::new())
        } else if text.is_empty() {
            Default::default()
        } else if (is_list || in_file && self.values(field).len() > 1)
            && !data.in_file().lyrics(field)
        {
            (super::values::typed(text), Vec::new())
        } else {
            (vec![text.to_owned()], Vec::new())
        };
        (values, split)
    }

    fn text(&self, column: Column, custom: &Custom) -> Cow<'_, str> {
        match (column, self.metadata()) {
            (Column::FileName, _) => self
                .path
                .file_name()
                .map_or(Cow::Borrowed(""), |name| name.to_string_lossy()),
            (Column::Folder, _) => self
                .path
                .parent()
                .map_or(Cow::Borrowed(""), |folder| folder.to_string_lossy()),
            (_, None) => "".into(),
            (Column::Tag(Field::Pictures), Some(data)) => data.tags.picture_text(),
            (Column::Tag(field), _) => {
                let split = field.split().map_or(&[][..], |split| self.values(split));
                let split = tags::split_of(self.values(field), split);
                split.map_or_else(|| self.joined(field), Cow::Borrowed)
            }
            (Column::Kept, _) => {
                let in_file = |field| self.in_file(field).to_vec();
                let kept = self.kept.as_ref();
                kept.map_or(Cow::Borrowed(""), |kept| kept.names(in_file, custom).into())
            }
            (column, Some(metadata)) => metadata_text(column, metadata),
        }
    }
}

#[derive(Debug)]
enum State {
    Loading,
    Loaded(Box<Metadata>),
    Failed(tags::Error),
}

/// How many files have been read.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Progress {
    /// Files whose tags were read.
    pub loaded: u32,
    /// Files that could not be read.
    pub failed: u32,
    /// Entire collection.
    pub total: u32,
}

impl Progress {
    /// Return whether every file has been read or has failed.
    #[must_use]
    pub const fn done(self) -> bool {
        self.loaded + self.failed == self.total
    }
}

impl Records {
    /// Show files, given relative to `root`, as records that are still loading. Each custom
    /// tag in `custom` gets a column after the fixed ones.
    ///
    /// # Panics
    ///
    /// Panics if there are more files than fit in a `u32`.
    #[must_use]
    pub fn new(root: PathBuf, files: Vec<PathBuf>, custom: Custom) -> Self {
        let total = u32::try_from(files.len()).expect("file count fits u32");
        Self {
            root,
            columns: Columns::new(custom),
            entries: (0..)
                .zip(files)
                .map(|(row, path)| Entry {
                    path,
                    state: State::Loading,
                    kept: None,
                    album: None,
                    versions: Vec::new(),
                    row: RecordId(row),
                    sheet: None,
                    songs: None,
                })
                .collect(),
            rows: (0..total as usize)
                .map(|file| Row { file, song: None })
                .collect(),
            branches: Vec::new(),
            playing: None,
            unsaved: HashMap::new(),
            due: HashMap::new(),
            blocked: HashMap::new(),
            skipped: HashMap::new(),
            tempos: HashMap::new(),
            pictures: HashMap::new(),
            subtracks_beside: false,
            outlook: RefCell::default(),
            progress: Progress {
                total,
                ..Progress::default()
            },
        }
    }

    /// Let the library keep what the files cannot hold. `kept` says what it has for each record
    /// so far, or `None` for a file that it does not know.
    ///
    /// # Panics
    ///
    /// Panics if that is not the number of records.
    #[must_use]
    pub fn with_library(mut self, kept: Vec<Option<Kept>>) -> Self {
        assert_eq!(kept.len(), self.entries.len(), "one for each file");
        for (entry, kept) in self.entries.iter_mut().zip(kept) {
            entry.kept = kept;
        }
        self
    }

    /// Set the versions that the files had before they are read.
    ///
    /// # Panics
    ///
    /// Panics if that is not the number of records.
    #[must_use]
    pub(crate) fn with_versions(mut self, versions: Vec<Vec<Version>>) -> Self {
        assert_eq!(versions.len(), self.entries.len(), "one for each file");
        for (entry, versions) in self.entries.iter_mut().zip(versions) {
            entry.versions = versions;
        }
        self
    }

    /// Have a new list of subtracks go into a CUE sheet beside the file, rather than into its tags.
    #[must_use]
    pub fn with_subtracks_beside(mut self, beside: bool) -> Self {
        self.subtracks_beside = beside;
        self
    }

    /// Set the albums that the library has the files in, for those that cannot be read.
    ///
    /// # Panics
    ///
    /// Panics if that is not the number of records.
    #[must_use]
    pub fn with_albums(mut self, albums: Vec<Option<Album>>) -> Self {
        assert_eq!(albums.len(), self.entries.len(), "one for each file");
        for (entry, album) in self.entries.iter_mut().zip(albums) {
            entry.album = album;
        }
        self
    }

    /// The album that the library has the file of a valid record in, if it could not be read.
    pub(super) fn lost_album(&self, record: RecordId) -> Option<&Album> {
        let entry = self.entry(record);
        let failed = matches!(entry.state, State::Failed(_));
        entry.album.as_ref().filter(|_| failed)
    }

    /// The file of a valid record.
    fn entry(&self, record: RecordId) -> &Entry {
        &self.entries[self.rows[record.0 as usize].file]
    }

    /// What the library has for the file of a valid record, or `None` if it cannot keep anything for
    /// it.
    #[must_use]
    pub fn kept(&self, record: RecordId) -> Option<&Kept> {
        self.entry(record).kept.as_ref()
    }

    /// The versions that the file of a valid record has had, the one of now last.
    #[must_use]
    pub fn versions(&self, record: RecordId) -> &[Version] {
        &self.entry(record).versions
    }

    /// The columns, which depend on the custom tags.
    #[must_use]
    pub fn columns(&self) -> &Columns {
        &self.columns
    }

    /// Whether this editor has calculated any tempos, even if an edit has hidden their marks.
    #[must_use]
    pub fn has_tempos(&self) -> bool {
        !self.tempos.is_empty()
    }

    /// Show the columns for another set of custom tags, taking their values from what was
    /// already read. Returns where each previous field is now, for
    /// [`Grid::reshape_source`](crate::grid::Grid::reshape_source).
    pub fn set_custom(&mut self, custom: &Custom) -> Vec<Option<FieldId>> {
        let mapping = self.columns.set_custom(custom);
        self.outlook.get_mut().stale.extend(0..self.entries.len());
        for entry in &mut self.entries {
            if let State::Loaded(metadata) = &mut entry.state {
                let before = metadata.custom.clone();
                metadata.set_custom(custom);
                if let Some(kept) = &mut entry.kept {
                    let after = metadata.in_file();
                    let before = InFile {
                        custom: &before,
                        ..after
                    };
                    kept.follow(before, after);
                }
            }
            entry.find_songs(self.subtracks_beside);
        }
        mapping
    }

    /// The last metadata read for the file of a loaded record.
    #[must_use]
    pub fn metadata(&self, record: RecordId) -> Option<&Metadata> {
        self.entry(record).metadata()
    }

    /// Whether the tags of a valid record are known, or why not.
    pub(super) fn known(&self, record: RecordId) -> Result<(), Skip> {
        match &self.entry(record).state {
            State::Loading => Err(Skip::Loading),
            State::Loaded(_) => Ok(()),
            State::Failed(_) => Err(Skip::Unreadable),
        }
    }

    pub(super) fn same_notes(&self, notes: &HashMap<RecordId, Cow<'static, str>>) -> bool {
        self.skipped == *notes
    }

    /// Say for the last bulk edit why it skipped these files.
    pub(super) fn report_skipped(&mut self, skipped: HashMap<RecordId, Cow<'static, str>>) {
        self.skipped = skipped;
    }

    /// Whether a save can store a value of a tag in the file of a valid record, once that is read.
    pub(super) fn has_place(&self, record: RecordId, field: Field) -> bool {
        if self.is_song(record) {
            return self.song(record).is_some_and(|song| song.has_place(field));
        }
        let metadata = self.metadata(record);
        metadata.is_some_and(|metadata| metadata.in_file().has_place(field))
    }

    /// Take the result of saving the edits of a file: its new tags if they were written, and what
    /// the library keeps, or why the edits could not be saved. `record` is any of the file.
    pub fn saved(
        &mut self,
        record: RecordId,
        tags: Option<Metadata>,
        result: Result<KeptChanges, String>,
    ) {
        let file = self.rows[record.0 as usize].file;
        if result.is_ok() {
            self.blocked.remove(&file);
            self.due.remove(&file);
        } else if !self.is_song(self.entries[file].row) {
            self.due.entry(file).or_default();
        }
        if let Some(data) = tags {
            self.replace_tags(file, data, result.is_err());
        }
        let entry = &mut self.entries[file];
        let result = result.map(|changes| {
            if let Some(kept) = &mut entry.kept {
                kept.apply(changes);
            }
        });
        let row = entry.row;
        self.settle(row, result);
        self.find_songs(file);
    }

    /// Take the result of saving the songs in the file of a valid record: what the library keeps for
    /// them, or why their edits could not be saved. `sheet` is the one beside the file by then, and
    /// `late` is what other lists in the tags of the file lack if that could not be saved.
    pub fn saved_songs(
        &mut self,
        record: RecordId,
        (sheet, late): (Option<Beside>, Late),
        result: Result<Vec<KeptSong>, String>,
    ) {
        let file = self.rows[record.0 as usize].file;
        let entry = &mut self.entries[file];
        entry.sheet = sheet;
        let result = result.map(|songs| {
            if let Some(kept) = &mut entry.kept {
                kept.set_songs(songs);
            }
        });
        let row = entry.row;
        let known = self.unsaved.get(&row).cloned();
        let first = self.songs_beside(record).into_iter().next();
        match result {
            Ok(()) => {
                if let Some(first) = first {
                    self.settle(first, Ok(()));
                }
                // The first song can stand for the file, of which the tags are still to do.
                if let Some(reason) = known {
                    self.unsaved.insert(row, reason);
                    self.due.insert(file, late);
                }
            }
            // One reason is enough if they are saved together with the file.
            Err(reason) if known.as_ref() == Some(&reason) => {}
            Err(reason) => self.settle(first.unwrap_or(record), Err(reason)),
        }
        self.find_songs(file);
    }

    /// Say why a file or its songs were not saved, which the first record of them stands for.
    fn settle(&mut self, record: RecordId, result: Result<(), String>) {
        self.outdate(record);
        if let Err(error) = result {
            self.unsaved.insert(record, error);
        }
    }

    /// Forget what was found about a file before its values or edits changed.
    fn outdate(&mut self, record: RecordId) {
        self.skipped.remove(&record);
        self.unsaved.remove(&record);
        if self.is_song(record) {
            // The songs of a file are saved together.
            for song in self.songs_beside(record) {
                self.unsaved.remove(&song);
            }
        }
        let file = self.rows[record.0 as usize].file;
        self.outlook.get_mut().stale.insert(file);
    }

    /// The edits that `changes` make to the tags of each file and song.
    pub fn edits<'a>(
        &self,
        changes: impl Iterator<Item = (CellId, &'a str)>,
    ) -> BTreeMap<RecordId, Fields> {
        let mut edits = BTreeMap::<_, Fields>::new();
        for (cell, text) in changes {
            if let Column::Tag(field) = self.columns.get(cell.field)
                && field != Field::Pictures
                && let Some((values, split)) = self.divided(cell.record, field, text)
            {
                let edits = edits.entry(cell.record).or_default();
                edits.insert(field, values);
                // A text can lose its split and stay the same.
                let had = |tag: &Field| !self.values_of(cell.record, *tag).is_empty();
                let tag = field.split().filter(|tag| !split.is_empty() || had(tag));
                edits.extend(tag.map(|tag| (tag, split)));
            }
        }
        edits
    }

    /// All edits that `changes` make to each file, by the first record of it.
    pub fn file_edits<'a>(
        &self,
        changes: impl Iterator<Item = (CellId, &'a str)>,
    ) -> BTreeMap<RecordId, FileEdits> {
        let mut pictures = Vec::new();
        let changes = changes.inspect(|(cell, text)| {
            let edit = self.picture_edit(cell.record, text);
            pictures.extend(edit.map(|edit| (cell.record, Arc::clone(edit))));
        });
        let mut files = self.by_file(self.edits(changes));
        for (record, edit) in pictures {
            files.entry(record).or_default().pictures = Some(edit);
        }
        files
    }

    /// Keep an edit of the pictures in the file of a record, and return its number for the grid.
    pub(super) fn keep_pictures(&mut self, record: RecordId, edit: pictures::Edit) -> usize {
        let edits = self.pictures.entry(record).or_default();
        edits.push(Arc::new(edit));
        edits.len() - 1
    }

    /// The edit of the pictures in the file of a record that has this number.
    pub(super) fn kept_pictures(
        &self,
        record: RecordId,
        number: usize,
    ) -> Option<&Arc<pictures::Edit>> {
        self.pictures.get(&record)?.get(number)
    }

    /// The edit of pictures that the text of a cell stands for.
    fn picture_edit(&self, record: RecordId, text: &str) -> Option<&Arc<pictures::Edit>> {
        let (number, _) = grid::numbered(text)?;
        self.kept_pictures(record, number)
    }

    /// The values that a valid cell of a loaded file with this text gives its tag.
    #[must_use]
    pub fn values(&self, record: RecordId, field: Field, text: &str) -> Vec<String> {
        let divided = self.divided(record, field, text);
        divided.map_or_else(Vec::new, |(values, _)| values)
    }

    /// The values and the split that a cell with this text gives its tag, once the file is read.
    fn divided(
        &self,
        record: RecordId,
        field: Field,
        text: &str,
    ) -> Option<(Vec<String>, Vec<String>)> {
        let entry = self.entry(record);
        let data = entry.metadata()?;
        if !self.is_song(record) {
            return Some(entry.divided(data, field, text));
        }
        // An edit of a song that is gone counts all the same, so that a save can say so.
        let song = self.song(record);
        let gone = || (vec![text.to_owned()], Vec::new());
        Some(song.map_or_else(gone, |song| song.divided(field, text)))
    }

    /// The values that a record has for a field, once the file is read.
    pub(super) fn values_of(&self, record: RecordId, field: Field) -> Vec<String> {
        if self.is_song(record) {
            let song = self.song(record);
            return song.map_or_else(Vec::new, |song| song.values(field));
        }
        self.entry(record).values(field).to_vec()
    }

    /// Find out what a save of the pending `changes` would do: which [`others`](Self::others) it
    /// would write, and what files would lose or why it would refuse them, which the
    /// [`issues`](Self::issues) then say. This only looks at files that were read or edited since the
    /// last time.
    pub fn review<'a>(&self, changes: impl Iterator<Item = (CellId, &'a str)>) {
        let outlook = &mut *self.outlook.borrow_mut();
        let stale = mem::take(&mut outlook.stale);
        if stale.is_empty() {
            return;
        }
        let mut edited = HashSet::new();
        let mut joined = Vec::new();
        let changes = changes.filter(|(cell, text)| {
            edited.insert(cell.record);
            let review = stale.contains(&self.rows[cell.record.0 as usize].file);
            if review
                && grid::numbered(text).is_none()
                && let Some(values) = super::values::joined(self, *cell, text)
            {
                joined.push((cell.record, values));
            }
            review
        });
        let mut edits = self.file_edits(changes);
        for file in stale {
            let entry = &self.entries[file];
            outlook.issues.remove(&entry.row);
            outlook.refused.remove(&file);
            outlook.others.remove(&entry.row);
            for record in self.rows_of(file) {
                outlook.previews.remove(&record);
            }
            if let Some(data) = entry.metadata() {
                let edits = edits.remove(&entry.row).unwrap_or_default();
                self.review_file(outlook, file, data, &edits);
            }
        }
        edited.retain(|record| !self.is_refused(outlook, *record));
        let songs = edited.iter().filter(|record| self.is_song(**record));
        outlook.edited_songs = songs.count();
        outlook.edited = edited.len() - outlook.edited_songs;
        joined.retain(|(record, _)| edited.contains(record));
        for (record, values) in joined {
            outlook
                .previews
                .entry(record)
                .or_default()
                .joined
                .push(values);
        }
    }

    /// Whether a save would refuse the edits of a record.
    fn is_refused(&self, outlook: &Outlook, record: RecordId) -> bool {
        let refused = outlook.refused.get(&self.rows[record.0 as usize].file);
        refused.is_some_and(|refused| {
            if self.is_song(record) {
                refused.songs.is_some()
            } else {
                refused.file.is_some()
            }
        })
    }

    /// Why a save would refuse edits, by the record that says so after one: that of the file, or of
    /// the first song in it. A save that has failed already says it itself.
    fn refusals<'a>(&self, outlook: &'a Outlook) -> HashMap<RecordId, &'a String> {
        let refused = outlook.refused.iter().flat_map(|(&file, refused)| {
            let row = self.entries[file].row;
            let of_file = refused.file.as_ref().map(|reason| (row, reason));
            // One reason is enough if they are saved together with the file.
            let songs = refused.songs.as_ref();
            let songs = songs.filter(|songs| refused.file.as_ref() != Some(songs));
            let first = || self.songs_beside(row).first().copied().unwrap_or(row);
            of_file
                .into_iter()
                .chain(songs.map(|reason| (first(), reason)))
        });
        let refused = refused.filter(|(record, _)| !self.unsaved.contains_key(record));
        refused.collect()
    }

    fn review_file(&self, outlook: &mut Outlook, file: usize, data: &Metadata, edits: &FileEdits) {
        let record = self.entries[file].row;
        let Planned { file: plan, songs } = self.plan_all(record, edits);
        if !edits.is_empty() {
            let refused = Refused {
                file: plan.as_ref().and_then(|plan| plan.as_ref().err().cloned()),
                songs: songs
                    .as_ref()
                    .and_then(|songs| songs.as_ref().err().cloned()),
            };
            if refused.file.is_some() || refused.songs.is_some() {
                outlook.refused.insert(file, refused);
            }
        }
        let (plan, songs) = (plan.and_then(Result::ok), songs.and_then(Result::ok));
        // A list can also move without an edit of the songs in it.
        let of_songs = songs.as_ref().filter(|_| !edits.songs.is_empty());
        let edited = edits.of_file() || of_songs.is_some_and(SongPlan::needs_tags);
        for (record, library) in self.library_values(file, songs.as_ref()) {
            let preview = Preview {
                library,
                ..Preview::default()
            };
            outlook.previews.insert(record, preview);
        }
        if !self.is_song(record) || plan.is_some() {
            let preview = Preview::new(data, &edits.tags, self.kept(record), plan.as_ref());
            let changes = [&preview.pictures, &preview.other];
            if !preview.library.is_empty() || changes.iter().any(|changes| !changes.is_empty()) {
                let known = outlook.previews.entry(record).or_default();
                known.library.extend(preview.library);
                known.pictures = preview.pictures;
                known.other = preview.other;
            }
        }
        if let Some(songs) = songs.filter(songs::SongPlan::changes_others) {
            let known = outlook.previews.entry(record).or_default();
            let moved = songs.moved.into_iter();
            let moved = moved.map(|[from, to]| SaveChange::MoveSubtracks { from, to });
            known.other.extend(moved);
            if !songs.also.is_empty() {
                known.other.push(SaveChange::Subtracks(songs.also));
            }
        }
        let Some(plan) = plan else {
            return;
        };
        let is_saved = edited || plan.writes();
        // A picture or a list of subtracks can be the only reason why a save leaves a file as it is.
        let of_list = |found: &Found| found.field == Some(Field::Subtracks);
        if is_saved || !plan.stuck.is_empty() || plan.stays.iter().any(of_list) {
            let found = losses(&self.path(record), data, &plan);
            if !found.is_empty() {
                outlook.issues.insert(record, found);
            }
        }
        if is_saved && !edited {
            outlook.others.insert(record);
        }
    }

    /// The number of files with edits that a save would write, as of the last
    /// [`review`](Self::review).
    #[must_use]
    pub fn edited_files(&self) -> usize {
        self.outlook.borrow().edited
    }

    /// The number of songs within files with edits that a save would write, as of the last
    /// [`review`](Self::review).
    #[must_use]
    pub fn edited_songs(&self) -> usize {
        self.outlook.borrow().edited_songs
    }

    /// The files without an edit that a save writes all the same, as the choices for metadata and
    /// fields change something in them. This is as of the last [`review`](Self::review). One that
    /// could not be saved stays among them.
    #[must_use]
    pub fn others(&self) -> Vec<RecordId> {
        self.outlook.borrow().others.iter().copied().collect()
    }

    /// Number of [`others`](Self::others), without copying the list after every edit.
    #[must_use]
    pub fn other_count(&self) -> usize {
        self.outlook.borrow().others.len()
    }

    /// How many files the info button lists, each once with the songs in it, given the changes that no
    /// column shows.
    #[must_use]
    pub fn preview_count<'a>(&self, unseen: impl Iterator<Item = (CellId, &'a str)>) -> usize {
        let outlook = &*self.outlook.borrow();
        // The pictures are among those of the last review, also with the column.
        let others = unseen.filter(|(_, text)| grid::numbered(text).is_none());
        let others = others.map(|(cell, _)| cell.record);
        let others = others.filter(|record| !self.is_refused(outlook, *record));
        let records = outlook.previews.keys().copied().chain(others);
        records
            .map(|record| self.place(record))
            .collect::<HashSet<_>>()
            .len()
    }

    /// The files the info button lists, as of the last [`review`](Self::review), given the changes
    /// that no column shows.
    #[must_use]
    pub fn previews<'a>(&self, unseen: impl Iterator<Item = (CellId, &'a str)>) -> Vec<Changed> {
        let outlook = &*self.outlook.borrow();
        let mut previews = outlook.previews.clone();
        let unseen = unseen.filter(|(cell, _)| !self.is_refused(outlook, cell.record));
        for (record, edits) in self.edits(unseen) {
            let changes = edits.into_iter().map(|(field, after)| ValueChange {
                field,
                tag: self.columns.custom().display_name(field).to_owned(),
                before: self.values_of(record, field),
                after: if is_none(&after) { Vec::new() } else { after },
            });
            // Of a text and how it is split, one can stay as it was.
            let changes = changes.filter(|change| change.before != change.after);
            previews.entry(record).or_default().hidden = changes.collect();
        }
        let previews = previews.into_iter();
        let previews = previews.map(|(record, preview)| Changed {
            record,
            path: self.path(record),
            song: self.rows[record.0 as usize]
                .song
                .as_ref()
                .map(OpenSong::number),
            preview,
        });
        previews.collect()
    }

    /// The number of [`issues`](Self::issues).
    #[must_use]
    pub fn issue_count(&self) -> usize {
        let outlook = self.outlook.borrow();
        let losses: usize = outlook.issues.values().map(Vec::len).sum();
        let refused = self.refusals(&outlook).len();
        self.progress.failed as usize + self.unsaved.len() + refused + self.skipped.len() + losses
    }

    /// What went wrong or will be lost, each with the record of its file, in record order: files
    /// that could not be read, that could not be saved, or that a bulk edit skipped, and what a save
    /// refuses or removes, as of the last [`review`](Self::review). Editing a file settles the second
    /// and the third.
    #[must_use]
    pub fn issues(&self) -> Vec<(Issue, RecordId)> {
        let outlook = self.outlook.borrow();
        let refused = self.refusals(&outlook);
        let records = (0..).map(RecordId).zip(&self.rows);
        let issues = records.flat_map(|(record, row)| {
            let entry = &self.entries[row.file];
            let path = || self.root.join(&entry.path);
            let failed = match &entry.state {
                State::Failed(error) if entry.row == record => {
                    let reason = error.english_reason();
                    let detail = error.to_string();
                    let (reason, detail) = tags::read_problem(&reason, &detail);
                    Some(Issue::new(tr!("Failed to read"), path(), reason, detail))
                }
                _ => None,
            };
            let unsaved = self.unsaved.get(&record);
            let unsaved =
                unsaved.map(|error| Issue::new(tr!("Failed to save"), path(), error, error));
            let refused = refused.get(&record);
            let refused =
                refused.map(|&reason| Issue::new(tr!("Cannot save"), path(), reason, reason));
            let skipped = self.skipped.get(&record);
            let skipped = skipped.map(|reason| {
                Issue::new(
                    tr_in!("file issue", "Skipped"),
                    path(),
                    &**reason,
                    &**reason,
                )
            });
            let song = row.song.as_ref().map(OpenSong::number);
            let issues = [failed, unsaved, refused, skipped].into_iter().flatten();
            let issues = issues.map(move |issue| issue.of_song(song));
            let losses = outlook.issues.get(&record).into_iter().flatten().cloned();
            issues.chain(losses).map(move |issue| (issue, record))
        });
        issues.collect()
    }

    /// Return the folder the files are relative to.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Mark the song that is playing, including while it is paused.
    pub fn set_playing(&mut self, playing: Option<(RecordId, Mark)>) {
        self.playing = playing;
    }

    /// Return the full path of a valid record's file.
    #[must_use]
    pub fn path(&self, record: RecordId) -> PathBuf {
        self.root.join(&self.entry(record).path)
    }

    /// Return the full paths of all files, each once, in the order they were given.
    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .map(|entry| self.root.join(&entry.path))
            .collect()
    }

    /// Return how many files have been read.
    #[must_use]
    pub const fn progress(&self) -> Progress {
        self.progress
    }

    /// Record the outcome of reading a valid record's file. A file is read once; later outcomes
    /// for the same file are ignored.
    pub fn set(&mut self, record: RecordId, result: Result<Metadata, tags::Error>) {
        let file = self.rows[record.0 as usize].file;
        let entry = &mut self.entries[file];
        if !matches!(entry.state, State::Loading) {
            return;
        }
        entry.state = match result {
            Ok(mut metadata) => {
                // The custom tags may have changed since the read started.
                metadata.set_custom(self.columns.custom());
                entry.versions.push(metadata.version);
                self.progress.loaded += 1;
                self.outlook.get_mut().stale.insert(file);
                State::Loaded(Box::new(metadata))
            }
            Err(error) => {
                self.progress.failed += 1;
                State::Failed(error)
            }
        };
        self.find_songs(file);
    }
}

impl Source for Records {
    fn records(&self) -> u32 {
        u32::try_from(self.rows.len()).expect("row count fits u32")
    }

    fn branches(&self) -> &[Branch] {
        &self.branches
    }

    fn mark(&self, record: RecordId) -> Option<Mark> {
        let (song, mark) = self.playing?;
        // The file keeps the mark when the songs within it are out of sight.
        let file = !self.is_song(record) && self.place(record) == self.place(song);
        (song == record || file).then_some(mark)
    }

    fn subdued(&self, record: RecordId, field: FieldId) -> bool {
        let column = self.columns.get(field);
        self.song(record).is_some_and(|song| song.subdued(column))
    }

    fn inherited(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let Column::Tag(field) = self.columns.get(field) else {
            return None;
        };
        let text = self.song(record)?.without_value(field)?;
        Some(printable(text.into()))
    }

    fn keeps_empty(&self, record: RecordId, field: FieldId) -> bool {
        let Column::Tag(field) = self.columns.get(field) else {
            return false;
        };
        let song = self.song(record);
        song.is_some_and(|song| song.keeps_empty(field))
    }

    fn has_splits(&self, field: FieldId) -> bool {
        matches!(self.columns.get(field), Column::Tag(field) if field.split().is_some())
    }

    fn list_values(&self, cell: CellId, text: &str, from: Option<&str>) -> Option<Vec<String>> {
        let Column::Tag(field) = self.columns.get(cell.field) else {
            return None;
        };
        let file = self.metadata(cell.record)?.in_file();
        if !field.has_text_column() || file.lyrics(field) {
            return None;
        }
        // A file may already have several titles or artists even though typing gives it one.
        if let Some(key) = from
            && (!super::values::separate(self, cell, field)
                || field.key() != key && !super::values::is_list(field))
        {
            return None;
        }
        Some(self.values(cell.record, field, text))
    }

    fn tag_field(&self, field: FieldId) -> bool {
        match self.columns.get(field) {
            Column::Tag(tag) => tag.has_text_column(),
            Column::DatePart(..) => true,
            _ => false,
        }
    }

    fn part(&self, field: FieldId) -> Option<Part> {
        self.columns.part(field)
    }

    fn fields(&self) -> usize {
        self.columns.count()
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        self.columns.title(field)
    }

    fn field_key(&self, field: FieldId) -> Option<Cow<'_, str>> {
        Some(self.columns.get(field).key())
    }

    fn available(&self, field: FieldId) -> bool {
        self.columns.available(field)
    }

    fn symbols(&self, field: FieldId) -> Option<Symbols> {
        // The number of stars can be edited, and be any between those of half stars.
        let symbols = self.columns.symbols(field);
        symbols.filter(|symbols| *symbols != Symbols::Stars)
    }

    fn has_lines(&self, field: FieldId) -> bool {
        self.columns.has_lines(field)
    }

    fn decimal(&self, field: FieldId) -> bool {
        self.columns.decimal(field)
    }

    fn width_sample(&self, field: FieldId) -> Option<&'static str> {
        self.columns.width_sample(field)
    }

    fn shown_by_default(&self, field: FieldId) -> bool {
        self.columns.shown_by_default(field)
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let (column, custom) = (self.columns.get(field), self.columns.custom());
        let song = self.song(record).and_then(|song| song.text(column, custom));
        let is_unknown = self.is_song(record) && column.tag().is_some();
        match song.or_else(|| is_unknown.then_some(Cow::Borrowed(""))) {
            Some(text) if text == NO_VALUE => text,
            Some(text) => printable(text),
            None => printable(self.entry(record).text(column, custom)),
        }
    }

    fn stand_in(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let song = self.rows[record.0 as usize].song.as_ref()?;
        let title = self.columns.get(field) == Column::Tag(Field::Title);
        title.then(|| tr!("Subtrack {number}", number = song.number()).into())
    }

    fn edited(&mut self, record: RecordId) {
        self.outdate(record);
        if self.is_unavailable(record) {
            // A save goes on without the file if this has discarded its edits, unless its tags still
            // lack some that are saved elsewhere.
            let file = self.place(record);
            self.due
                .retain(|due, late| *due != file || !late.is_empty());
        }
    }

    fn settled(&mut self, record: RecordId) {
        self.pictures.remove(&record);
    }

    fn read_only_field(&self, field: FieldId) -> bool {
        !self.tag_field(field) && self.columns.get(field) != Column::Tag(Field::Pictures)
    }

    fn invalid_reason<'a>(
        &'a self,
        cell: CellId,
        text: &'a str,
        edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<&'static str> {
        let Column::Tag(field) = self.columns.get(cell.field) else {
            return None;
        };
        let entry = self.entry(cell.record);
        let data = entry.metadata()?;
        let reason = if self.is_song(cell.record) {
            self.song(cell.record)?.refusal(field, text)
        } else if field == Field::Pictures {
            let edit = self.picture_edit(cell.record, text)?;
            tags::pictures_refusal(data, edit)
        } else {
            let (values, split) = entry.divided(data, field, text);
            let mut own = Fields::from([(field, values)]);
            own.extend(field.split().map(|field| (field, split)));
            let number = field.number().and_then(|field| {
                let text = edits(self.columns.field(Column::Tag(field))?)?;
                Some((field, entry.divided(data, field, text).0))
            });
            own.extend(number);
            tags::refusal(data, field, &own, entry.kept.is_some())
        };
        reason.map(translation::find)
    }

    fn remark<'a>(
        &'a self,
        cell: CellId,
        edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<Cow<'a, str>> {
        let column = self.columns.get(cell.field).tag()?;
        if column.0 == Field::Pictures {
            return None;
        }
        if self.is_song(cell.record) {
            let edit = edits(self.columns.field(Column::Tag(column.0))?);
            return Some(self.song(cell.record)?.remark(column.0, edit)?.into());
        }
        let entry = self.entry(cell.record);
        let (kept, metadata) = (entry.kept.as_ref()?, entry.metadata()?);
        let edit = |field| edits(self.columns.field(Column::Tag(field))?);
        // A split changes with the text of its tag.
        let shown = |field: Field| field.companion_of().unwrap_or(field);
        let after = |field| {
            let Some(text) = edit(shown(field)) else {
                return entry.values(field).to_vec();
            };
            let (values, split) = entry.divided(metadata, shown(field), text);
            if field.is_split() { split } else { values }
        };
        let remark = |column @ (field, _): (Field, _)| {
            let mut decisive = [Some(field), field.number()].into_iter().flatten();
            if decisive.any(|field| edit(shown(field)).is_some()) {
                tags::remark_on_edit(column, after, metadata.in_file())
            } else {
                kept.remark(column, metadata.in_file())
            }
        };
        let of_split = || {
            let (field, _) = column;
            let split = field.split()?;
            tags::split_of(&after(field), &after(split))?;
            remark((split, None))
        };
        Some(remark(column).or_else(of_split)?.into())
    }

    fn editable(&self, cell: CellId) -> bool {
        let Column::Tag(field) = self.columns.get(cell.field) else {
            return false;
        };
        if self.is_song(cell.record) {
            return self
                .song(cell.record)
                .is_some_and(|song| song.editable(field));
        }
        let entry = self.entry(cell.record);
        let Some(metadata) = entry.metadata() else {
            return false;
        };
        if field == Field::Pictures {
            return false;
        }
        // A value with NUL characters cannot be shown in a text field, so editing it would
        // replace a value the user never saw.
        (entry.kept.is_some() || metadata.in_file().has_place(field))
            && !entry
                .in_file(field)
                .iter()
                .any(|value| value.contains('\0'))
    }
}

/// What the file at `path` loses in a save, and what that leaves in it although it is to go.
fn losses(path: &Path, data: &Metadata, plan: &Plan) -> Vec<Issue> {
    let mut issues = Vec::new();
    let id3 = |tags: &Tags| tags.get(Location::Id3).map(|(kind, _)| kind);
    if id3(&data.tags) == Some(TagKind::Id3v22)
        && let Some(kind) = plan.tags().and_then(id3)
        && kind != TagKind::Id3v22
    {
        let reason = tr!(
            "ID3v2.2 becomes {version}, which can lose data that the app cannot read",
            version = kind.name()
        );
        issues.push(Issue::new(
            tr!("Save converts the tag"),
            path,
            &*reason,
            &*reason,
        ));
    }
    let mut add = |found: &[Found], kind, reason: &dyn Fn(&str) -> String| {
        for found in found.chunk_by(|a, b| a.tag == b.tag) {
            let values = found.iter().map(|found| {
                tr!(
                    "{tag}: {values}",
                    tag = found.name,
                    values = found.values.join(SEPARATOR)
                )
            });
            let values = values.collect::<Vec<_>>().join("\n");
            let reason = reason(found[0].tag.name());
            issues.push(Issue::new(kind, path, reason, values));
        }
    };
    add(&plan.lost, tr!("Save removes values"), &|tag| {
        tr!(
            // Translators: {tag} is a kind of metadata such as ID3v1.
            "The settings remove these values from the {tag} tag, and nothing else has them",
            tag
        )
    });
    let leaves = tr!("Save leaves values");
    add(&plan.stays, leaves, &|tag| {
        tr!(
            // Translators: {tag} is a kind of metadata such as ID3v1.
            "These values stay in {tag} because nothing else has a place for them",
            tag
        )
    });
    let same = |a: &Stuck, b: &Stuck| (a.tag, a.reason) == (b.tag, b.reason);
    for stuck in plan.stuck.chunk_by(same) {
        let Stuck { tag, reason, .. } = &stuck[0];
        let names: Vec<_> = stuck.iter().map(|stuck| stuck.name.as_str()).collect();
        let name = data.custom.display_name(Field::Pictures);
        issues.push(Issue::new(
            leaves,
            path,
            tr!(
                // Translators: {reason} explains why a picture cannot move, {tag} is the
                // kind of metadata containing it, such as APEv2.
                "{reason}. All of the {tag} tag stays",
                reason = translation::find(reason),
                tag = tag.name()
            ),
            tr!(
                "{tag}: {values}",
                tag = name,
                values = names.join(SEPARATOR)
            ),
        ));
    }
    issues
}

/// How the width and height of a video are shown.
pub(crate) fn resolution(size: Option<(u32, u32)>) -> String {
    size.map_or_else(String::new, |(width, height)| format!("{width}×{height}"))
}

/// What a column of properties shows of a file.
fn metadata_text(column: Column, metadata: &Metadata) -> Cow<'_, str> {
    let properties = &metadata.properties;
    match column {
        Column::Format => metadata.format.label().into(),
        Column::Duration => duration(properties.duration()).into(),
        Column::Bitrate => properties
            .audio_bitrate()
            .or_else(|| properties.overall_bitrate())
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} kbit/s").into()),
        Column::SampleRate => properties
            .sample_rate()
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} Hz").into()),
        Column::Channels => properties
            .channels()
            .map_or(Cow::Borrowed(""), |channels| channels.to_string().into()),
        Column::Resolution => resolution(metadata.resolution).into(),
        Column::Size => megabytes(metadata.size).into(),
        Column::FileName
        | Column::Folder
        | Column::Tag(_)
        | Column::DatePart(..)
        | Column::Kept
        | Column::Computed(_) => "".into(),
    }
}

/// Show NUL characters, which GTK text cannot hold, as a visible symbol.
#[must_use]
pub fn printable_string(text: &str) -> String {
    text.replace('\0', "\u{2400}")
}

/// Keep borrowed text borrowed when it is already printable.
pub(crate) fn printable(text: Cow<'_, str>) -> Cow<'_, str> {
    if text.contains('\0') {
        printable_string(&text).into()
    } else {
        text
    }
}

/// The name shown for a folder: its last component, or the whole path for `/`.
pub(crate) fn root_name(path: &Path) -> &OsStr {
    path.file_name().unwrap_or(path.as_os_str())
}

/// Format a duration as whole minutes and seconds, so that natural sorting orders it by length.
pub(crate) fn duration(duration: Duration) -> String {
    if duration.is_zero() {
        return String::new();
    }
    clock(duration.as_secs())
}

/// Format seconds as whole minutes and seconds.
#[must_use]
pub fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Format a size in decimal megabytes with one decimal place, so that natural sorting orders it
/// by size.
pub(crate) fn megabytes(bytes: u64) -> String {
    let tenths = bytes.saturating_add(50_000) / 100_000;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}
