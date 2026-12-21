//! One grid record per audio file, filled in as its tags are read.

use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ffi::OsStr,
    mem,
    path::{Path, PathBuf},
    time::Duration,
};

use super::names::Skip;
use crate::{
    grid::{CellId, FieldId, Part, RecordId, Source},
    issues::Issue,
    tags::{
        self, Custom, DatePart, Field, Fields, Found, InFile, Kept, KeptChanges, Location,
        Metadata, Plan, Preview, Split, TagKind, Tags,
    },
};

/// What a column of [`Records`] shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Column {
    /// The file name with its extension.
    FileName,
    /// An editable tag field.
    Tag(Field),
    /// A part of the date in a field, which edits that date.
    DatePart(Field, DatePart),
    /// The container format.
    Format,
    /// The duration in minutes and seconds.
    Duration,
    /// The audio bitrate in kilobits per second.
    Bitrate,
    /// The sample rate in hertz.
    SampleRate,
    /// The number of channels.
    Channels,
    /// The file size in megabytes.
    Size,
    /// The containing folder, relative to the opened folder.
    Folder,
    /// The names of the tags whose values only the library has.
    Kept,
}

impl Column {
    /// Stable settings key, independent of the display title and source order.
    #[must_use]
    pub fn key(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::FileName => "file-name",
            Self::DatePart(date, part) => return part_key(date, part).into(),
            Self::Format => "format",
            Self::Duration => "duration",
            Self::Bitrate => "bitrate",
            Self::SampleRate => "sample-rate",
            Self::Channels => "channels",
            Self::Size => "size",
            Self::Folder => "folder",
            Self::Kept => "only-in-library",
            Self::Tag(field) => return field.key(),
        })
    }

    /// The tag field that the column shows, with the part if it shows one of its date.
    pub(crate) const fn tag(self) -> Option<(Field, Option<DatePart>)> {
        match self {
            Self::Tag(field) => Some((field, None)),
            Self::DatePart(date, part) => Some((date, Some(part))),
            _ => None,
        }
    }
}

/// The stable key of the column for a part of a date.
fn part_key(date: Field, part: DatePart) -> String {
    let part = match part {
        DatePart::Year => "year",
        DatePart::Month => "month",
        DatePart::Day => "day",
    };
    match date {
        Field::Date => part.to_owned(),
        _ => format!("{}-{part}", date.key()),
    }
}

/// The columns every file list has, indexed by field ID. The parts of a date follow it. The
/// columns of custom tags come after all of these, as [`Columns`] describes.
pub static COLUMNS: std::sync::LazyLock<Vec<Column>> = std::sync::LazyLock::new(|| {
    let mut columns = vec![Column::FileName];
    for field in Field::ALL.into_iter().filter(|field| field.has_column()) {
        columns.push(Column::Tag(field));
        if field.is_date() {
            columns.extend(DatePart::ALL.map(|part| Column::DatePart(field, part)));
        }
    }
    let rest = [
        Column::Format,
        Column::Duration,
        Column::Bitrate,
        Column::SampleRate,
        Column::Channels,
        Column::Size,
        Column::Folder,
        Column::Kept,
    ];
    columns.extend(rest);
    columns
});

pub(super) fn field_id(column: Column) -> FieldId {
    FieldId(
        COLUMNS
            .iter()
            .position(|c| *c == column)
            .expect("known column"),
    )
}

/// The columns of a file list: [`COLUMNS`], then one for each custom tag in the order the tags
/// were created.
#[derive(Clone, Debug, Default)]
pub struct Columns {
    custom: Custom,
}

impl Columns {
    /// The columns for a set of custom tags.
    #[must_use]
    pub fn new(custom: Custom) -> Self {
        Self { custom }
    }

    /// The custom tags that have columns.
    #[must_use]
    pub fn custom(&self) -> &Custom {
        &self.custom
    }

    /// The number of columns.
    #[must_use]
    pub fn count(&self) -> usize {
        COLUMNS.len() + self.custom.len()
    }

    /// What a valid field shows.
    ///
    /// # Panics
    ///
    /// Panics if the field is not one of the columns.
    #[must_use]
    pub fn get(&self, field: FieldId) -> Column {
        COLUMNS.get(field.0).copied().unwrap_or_else(|| {
            let tag = self.custom.at(field.0 - COLUMNS.len());
            Column::Tag(Field::Custom(tag.expect("a field of the columns").id))
        })
    }

    /// The field that shows a column, if there is one.
    #[must_use]
    pub fn field(&self, column: Column) -> Option<FieldId> {
        if let Column::Tag(Field::Custom(id)) = column {
            return Some(FieldId(COLUMNS.len() + self.custom.position(id)?));
        }
        COLUMNS.iter().position(|c| *c == column).map(FieldId)
    }

    /// The heading of a valid field.
    #[must_use]
    pub fn title(&self, field: FieldId) -> Cow<'_, str> {
        match self.get(field) {
            Column::Tag(Field::Custom(id)) => self
                .custom
                .get(id)
                .map_or(Cow::Borrowed(""), |tag| Cow::Borrowed(tag.name.as_str())),
            column => column_title(column).into(),
        }
    }

    pub(crate) fn available(&self, field: FieldId) -> bool {
        self.get(field)
            .tag()
            .is_none_or(|(tag, _)| !self.custom.hidden(tag))
    }

    /// Whether a valid field is shown until the user chooses otherwise.
    #[must_use]
    pub fn shown_by_default(&self, field: FieldId) -> bool {
        match self.get(field) {
            Column::Tag(field) => field.shown_by_default(),
            Column::DatePart(..) | Column::Kept => false,
            _ => true,
        }
    }

    /// What a valid field shows a part of, if it does. That of a date leaves out the parts after
    /// one that is not known.
    #[must_use]
    pub fn part(&self, field: FieldId) -> Option<Part> {
        match self.get(field) {
            Column::DatePart(date, part) => Some(Part {
                whole: field_id(Column::Tag(date)),
                read: part.read(),
                write: part.write(),
            }),
            Column::Tag(date) if date.is_date() => Some(Part {
                whole: field,
                read: |date| Some(tags::shown_date(date)),
                write: tags::replace_date,
            }),
            _ => None,
        }
    }

    /// Change to the columns for another set of custom tags. Returns where each previous field is
    /// now, or `None` for the column of a tag that set lacks.
    pub fn set_custom(&mut self, custom: &Custom) -> Vec<Option<FieldId>> {
        let old = std::mem::replace(self, Self::new(custom.clone()));
        (0..old.count())
            .map(|index| self.field(old.get(FieldId(index))))
            .collect()
    }
}

/// Separates the values of a multi-valued field in its cell text.
pub use crate::tags::SEPARATOR;

/// The audio files of a folder as grid records, in the order they were given.
#[derive(Debug)]
pub struct Records {
    root: PathBuf,
    columns: Columns,
    entries: Vec<Entry>,
    progress: Progress,
    /// Why the last save of a file failed, until the file is edited again.
    unsaved: HashMap<RecordId, String>,
    /// Why the last bulk edit skipped a file, until the file is edited.
    skipped: HashMap<RecordId, &'static str>,
    outlook: RefCell<Outlook>,
}

/// What a save would do to the files.
#[derive(Debug, Default)]
struct Outlook {
    /// What they would lose.
    issues: HashMap<RecordId, Vec<Issue>>,
    /// What the info button lists, in record order.
    previews: BTreeMap<RecordId, Preview>,
    /// The number of files with edits.
    edited: usize,
    /// The files without any that it would write.
    others: BTreeSet<RecordId>,
    /// The files that were read, edited or written since this was found.
    stale: HashSet<RecordId>,
}

#[derive(Debug)]
struct Entry {
    path: PathBuf,
    state: State,
    /// The values that only the library has, or `None` if it cannot keep any for the file.
    kept: Option<Kept>,
    /// The inode numbers that the file has had, as each save replaces it.
    inodes: Vec<u64>,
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
    /// two if the file can hold several, although a single value can have it too.
    fn divided(&self, data: &Metadata, field: Field, text: &str) -> (Vec<String>, Vec<String>) {
        let (values, split) = if let Some(split) = field.split().and_then(|_| Split::new(text)) {
            (vec![split.text()], vec![text.to_owned()])
        } else if self.joined(field) == text {
            (self.values(field).to_vec(), Vec::new())
        } else if text.is_empty() {
            Default::default()
        } else if data.in_file().multiple(field) {
            let values = text.split(SEPARATOR).map(str::to_owned);
            (values.collect(), Vec::new())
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
    /// All files.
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
            entries: files
                .into_iter()
                .map(|path| Entry {
                    path,
                    state: State::Loading,
                    kept: None,
                    inodes: Vec::new(),
                })
                .collect(),
            unsaved: HashMap::new(),
            skipped: HashMap::new(),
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
        assert_eq!(kept.len(), self.entries.len(), "one for each record");
        for (entry, kept) in self.entries.iter_mut().zip(kept) {
            entry.kept = kept;
        }
        self
    }

    /// What the library has for a valid record, or `None` if it cannot keep anything for it.
    #[must_use]
    pub fn kept(&self, record: RecordId) -> Option<&Kept> {
        self.entries[record.0 as usize].kept.as_ref()
    }

    /// The inode numbers that the file of a valid record has had since it was read.
    #[must_use]
    pub fn inodes(&self, record: RecordId) -> &[u64] {
        &self.entries[record.0 as usize].inodes
    }

    /// The columns, which depend on the custom tags.
    #[must_use]
    pub fn columns(&self) -> &Columns {
        &self.columns
    }

    /// Show the columns for another set of custom tags, taking their values from what was
    /// already read. Returns where each previous field is now, for
    /// [`Grid::reshape_source`](crate::grid::Grid::reshape_source).
    pub fn set_custom(&mut self, custom: &Custom) -> Vec<Option<FieldId>> {
        let mapping = self.columns.set_custom(custom);
        let records = (0..self.progress.total).map(RecordId);
        self.outlook.get_mut().stale.extend(records);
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
        }
        mapping
    }

    /// The last metadata read for a loaded record.
    #[must_use]
    pub fn metadata(&self, record: RecordId) -> Option<&Metadata> {
        self.entries[record.0 as usize].metadata()
    }

    /// Whether the tags of a valid record are known, or why not.
    pub(super) fn known(&self, record: RecordId) -> Result<(), Skip> {
        match &self.entries[record.0 as usize].state {
            State::Loading => Err(Skip::Loading),
            State::Loaded(_) => Ok(()),
            State::Failed(_) => Err(Skip::Unreadable),
        }
    }

    pub(super) fn same_notes(&self, notes: &HashMap<RecordId, &'static str>) -> bool {
        self.skipped == *notes
    }

    pub(super) fn report_conversion(&mut self, skipped: HashMap<RecordId, &'static str>) {
        self.skipped = skipped;
    }

    /// Take the result of saving the edits of a file: its new tags if they were written, and what
    /// the library keeps, or why the edits could not be saved.
    pub fn saved(
        &mut self,
        record: RecordId,
        tags: Option<Metadata>,
        result: Result<KeptChanges, String>,
    ) {
        self.skipped.remove(&record);
        self.outlook.get_mut().stale.insert(record);
        let entry = &mut self.entries[record.0 as usize];
        if let Some(mut data) = tags {
            data.set_custom(self.columns.custom());
            entry.inodes.push(data.file_id.1);
            entry.state = State::Loaded(Box::new(data));
        }
        match result {
            Ok(changes) => {
                if let Some(kept) = &mut entry.kept {
                    kept.apply(changes);
                }
                self.unsaved.remove(&record);
            }
            Err(error) => {
                self.unsaved.insert(record, error);
            }
        }
    }

    /// The edits that `changes` make to the tags of each file.
    pub fn edits<'a>(
        &self,
        changes: impl Iterator<Item = (CellId, &'a str)>,
    ) -> BTreeMap<RecordId, Fields> {
        let mut edits = BTreeMap::<_, Fields>::new();
        for (cell, text) in changes {
            if let Column::Tag(field) = self.columns.get(cell.field)
                && let Some(data) = self.metadata(cell.record)
            {
                let entry = &self.entries[cell.record.0 as usize];
                let (values, split) = entry.divided(data, field, text);
                let edits = edits.entry(cell.record).or_default();
                edits.insert(field, values);
                let tag = field.split();
                // A text can lose its split and stay the same.
                let tag = tag.filter(|tag| !split.is_empty() || !entry.values(*tag).is_empty());
                edits.extend(tag.map(|tag| (tag, split)));
            }
        }
        edits
    }

    /// The values that a valid cell of a loaded file with this text gives its tag.
    #[must_use]
    pub fn values(&self, record: RecordId, field: Field, text: &str) -> Vec<String> {
        let entry = &self.entries[record.0 as usize];
        let data = entry.metadata();
        data.map_or_else(Vec::new, |data| entry.divided(data, field, text).0)
    }

    /// Plan what a save of a loaded record with these edits does to its file and to what the library
    /// keeps. The file has to take all of them if the library does not have it.
    ///
    /// # Errors
    ///
    /// Returns an error if an edit cannot be saved.
    ///
    /// # Panics
    ///
    /// Panics if the record is not loaded.
    pub fn plan(&self, record: RecordId, edits: &Fields) -> Result<Plan, tags::Error> {
        let entry = &self.entries[record.0 as usize];
        let data = entry.metadata().expect("a loaded record");
        tags::plan(data, edits, entry.kept.as_ref())
    }

    /// Find out what a save of the pending `changes` would do: which [`others`](Self::others) it
    /// would write, and what files would lose, which the [`issues`](Self::issues) then say. This
    /// only looks at files that were read or edited since the last time.
    pub fn review<'a>(&self, changes: impl Iterator<Item = (CellId, &'a str)>) {
        let outlook = &mut *self.outlook.borrow_mut();
        let stale = mem::take(&mut outlook.stale);
        if stale.is_empty() {
            return;
        }
        let mut edited = HashSet::new();
        let changes = changes.filter(|(cell, _)| {
            edited.insert(cell.record);
            stale.contains(&cell.record)
        });
        let mut edits = self.edits(changes);
        outlook.edited = edited.len();
        for record in stale {
            outlook.issues.remove(&record);
            outlook.others.remove(&record);
            outlook.previews.remove(&record);
            let Some(data) = self.metadata(record) else {
                continue;
            };
            let edits = edits.remove(&record).unwrap_or_default();
            let other = edits.is_empty();
            // A save skips unedited files that failed last time and files with invalid edits.
            let skip = other && self.unsaved.contains_key(&record);
            let plan = (!skip).then(|| self.plan(record, &edits).ok()).flatten();
            let preview = Preview::new(data, &edits, self.kept(record), plan.as_ref());
            if !preview.library.is_empty() || !preview.other.is_empty() {
                outlook.previews.insert(record, preview);
            }
            let Some(plan) = plan else {
                continue;
            };
            if other && !plan.writes() {
                continue;
            }
            let found = losses(&self.path(record), data, &plan);
            if !found.is_empty() {
                outlook.issues.insert(record, found);
            }
            if other {
                outlook.others.insert(record);
            }
        }
    }

    /// The number of files with edits, as of the last [`review`](Self::review).
    #[must_use]
    pub fn edited_files(&self) -> usize {
        self.outlook.borrow().edited
    }

    /// The files without an edit that a save writes all the same, as the choices for metadata and
    /// fields change something in them. This is as of the last [`review`](Self::review). A file
    /// that could not be saved is not among them until it is edited.
    #[must_use]
    pub fn others(&self) -> Vec<RecordId> {
        self.outlook.borrow().others.iter().copied().collect()
    }

    /// Number of [`others`](Self::others), without copying the list after every edit.
    #[must_use]
    pub fn other_count(&self) -> usize {
        self.outlook.borrow().others.len()
    }

    /// How many files have library-only values or other changes, counting each file once.
    #[must_use]
    pub fn preview_count(&self) -> usize {
        self.outlook.borrow().previews.len()
    }

    /// The files the info button lists, as of the last [`review`](Self::review).
    #[must_use]
    pub fn previews(&self) -> Vec<(RecordId, PathBuf, Preview)> {
        self.outlook
            .borrow()
            .previews
            .iter()
            .map(|(&record, preview)| (record, self.path(record), preview.clone()))
            .collect()
    }

    /// The number of [`issues`](Self::issues).
    #[must_use]
    pub fn issue_count(&self) -> usize {
        let outlook = self.outlook.borrow();
        let losses: usize = outlook.issues.values().map(Vec::len).sum();
        self.progress.failed as usize + self.unsaved.len() + self.skipped.len() + losses
    }

    /// What went wrong or will be lost, each with the record of its file, in record order: files
    /// that could not be read, that could not be saved, or that a bulk edit skipped, and what a save
    /// removes, as of the last [`review`](Self::review). Editing a file settles the second and the
    /// third.
    #[must_use]
    pub fn issues(&self) -> Vec<(Issue, RecordId)> {
        let outlook = self.outlook.borrow();
        let records = (0..).map(RecordId).zip(&self.entries);
        let issues = records.flat_map(|(record, entry)| {
            let path = || self.root.join(&entry.path);
            let failed = match &entry.state {
                State::Failed(error) => Some(Issue::new(
                    "Failed to read",
                    path(),
                    error.reason(),
                    error.to_string(),
                )),
                _ => None,
            };
            let unsaved = self.unsaved.get(&record);
            let unsaved = unsaved.map(|error| Issue::new("Failed to save", path(), error, error));
            let skipped = self.skipped.get(&record);
            let skipped = skipped.map(|&reason| Issue::new("Skipped", path(), reason, reason));
            let issues = [failed, unsaved, skipped].into_iter().flatten();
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

    /// Return the full path of a valid record's file.
    #[must_use]
    pub fn path(&self, record: RecordId) -> PathBuf {
        self.root.join(&self.entries[record.0 as usize].path)
    }

    /// Return the full paths of all files in record order.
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
    /// for the same record are ignored.
    pub fn set(&mut self, record: RecordId, result: Result<Metadata, tags::Error>) {
        let entry = &mut self.entries[record.0 as usize];
        if !matches!(entry.state, State::Loading) {
            return;
        }
        entry.state = match result {
            Ok(mut metadata) => {
                // The custom tags may have changed since the read started.
                metadata.set_custom(self.columns.custom());
                entry.inodes.push(metadata.file_id.1);
                self.progress.loaded += 1;
                self.outlook.get_mut().stale.insert(record);
                State::Loaded(Box::new(metadata))
            }
            Err(error) => {
                self.progress.failed += 1;
                State::Failed(error)
            }
        };
    }
}

impl Source for Records {
    fn records(&self) -> u32 {
        self.progress.total
    }

    fn has_splits(&self, field: FieldId) -> bool {
        matches!(self.columns.get(field), Column::Tag(field) if field.split().is_some())
    }

    fn tag_field(&self, field: FieldId) -> bool {
        matches!(
            self.columns.get(field),
            Column::Tag(_) | Column::DatePart(..)
        )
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

    fn shown_by_default(&self, field: FieldId) -> bool {
        self.columns.shown_by_default(field)
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let entry = &self.entries[record.0 as usize];
        printable(entry.text(self.columns.get(field), self.columns.custom()))
    }

    fn edited(&mut self, record: RecordId) {
        self.skipped.remove(&record);
        self.unsaved.remove(&record);
        self.outlook.get_mut().stale.insert(record);
    }

    fn read_only_field(&self, field: FieldId) -> bool {
        !self.tag_field(field)
    }

    fn invalid_reason(&self, cell: CellId, text: &str) -> Option<&'static str> {
        let Column::Tag(field) = self.columns.get(cell.field) else {
            return None;
        };
        let entry = &self.entries[cell.record.0 as usize];
        let data = entry.metadata()?;
        let (values, split) = entry.divided(data, field, text);
        let mut edits = Fields::from([(field, values)]);
        edits.extend(field.split().map(|field| (field, split)));
        tags::refusal(data, &edits, entry.kept.is_some())
    }

    fn remark<'a>(
        &'a self,
        cell: CellId,
        edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<Cow<'a, str>> {
        let column = self.columns.get(cell.field).tag()?;
        let entry = &self.entries[cell.record.0 as usize];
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
        let entry = &self.entries[cell.record.0 as usize];
        let Some(metadata) = entry.metadata() else {
            return false;
        };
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
        let reason = format!(
            "ID3v2.2 becomes {}, which can lose data that the app cannot read",
            kind.name()
        );
        issues.push(Issue::new(
            "Save converts the tag",
            path,
            &*reason,
            &*reason,
        ));
    }
    let mut add = |found: &[Found], kind, reason: &dyn Fn(&str) -> String| {
        for found in found.chunk_by(|a, b| a.tag == b.tag) {
            let values = found.iter();
            let values =
                values.map(|found| format!("{}: {}", found.name, found.values.join(SEPARATOR)));
            let values = values.collect::<Vec<_>>().join("\n");
            let reason = reason(found[0].tag.name());
            issues.push(Issue::new(kind, path, reason, values));
        }
    };
    add(&plan.lost, "Save removes values", &|tag| {
        format!("The settings remove these values from the {tag} tag, and nothing else has them")
    });
    add(&plan.stays, "Save leaves values", &|tag| {
        format!("These values stay in {tag} because nothing else has a place for them")
    });
    issues
}

/// The heading of a file column. A custom tag's heading is its name, which [`Columns::title`]
/// knows.
const fn column_title(column: Column) -> &'static str {
    match column {
        Column::FileName => "File name",
        Column::Tag(field) => field.title(),
        Column::DatePart(date, part) => date.part_title(part),
        Column::Format => "Format",
        Column::Duration => "Duration",
        Column::Bitrate => "Bitrate",
        Column::SampleRate => "Sample rate",
        Column::Channels => "Channels",
        Column::Size => "Size",
        Column::Folder => "Folder",
        Column::Kept => "Only in the library",
    }
}

/// What a column of audio properties shows of a file.
fn metadata_text(column: Column, metadata: &Metadata) -> Cow<'_, str> {
    let properties = &metadata.properties;
    match column {
        Column::Format => metadata.format.title().into(),
        Column::Duration => duration(properties.duration()).into(),
        Column::Bitrate => properties
            .audio_bitrate()
            .or_else(|| properties.overall_bitrate())
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} kbps").into()),
        Column::SampleRate => properties
            .sample_rate()
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} Hz").into()),
        Column::Channels => properties
            .channels()
            .map_or(Cow::Borrowed(""), |channels| channels.to_string().into()),
        Column::Size => megabytes(metadata.size).into(),
        Column::FileName
        | Column::Folder
        | Column::Tag(_)
        | Column::DatePart(..)
        | Column::Kept => "".into(),
    }
}

/// Show NUL characters, which GTK text cannot hold, as a visible symbol.
pub(crate) fn printable(text: Cow<'_, str>) -> Cow<'_, str> {
    if text.contains('\0') {
        text.replace('\0', "\u{2400}").into()
    } else {
        text
    }
}

/// The folder of a file as lists show it: from the name of the folder at `root` down.
/// The file's `path` is relative to that folder.
pub(crate) fn folder_text<'a>(root: &'a Path, path: &'a Path) -> Cow<'a, str> {
    let name = root_name(root);
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => Path::new(name)
            .join(parent)
            .to_string_lossy()
            .into_owned()
            .into(),
        _ => name.to_string_lossy(),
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
