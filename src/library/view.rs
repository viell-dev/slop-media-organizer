//! Indexed files as grid records, and the folder tree used to choose which of them to show.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
    rc::Rc,
};

use super::{
    Condition, Entry, FileId, Info, LibraryId, Names, Presence, Root, RootId, Song, Songs,
    SortOrder, browse::deciding,
};
use crate::{
    disc,
    folder::{
        Column, Columns, Computed, SEPARATOR, duration, megabytes, path_key, printable, resolution,
    },
    grid::{Branch, CellId, FieldId, Mark, MarkKind, Part, RecordId, Source, Symbols},
    tags::{Custom, Field},
    tr,
};

/// Which indexed files the file list shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Scope {
    /// Every file of every library.
    All,
    /// Every file of one library.
    Library(LibraryId),
    /// The files that were not found when they were last looked for, of every library.
    Unavailable,
    /// The files in one folder of a library folder.
    Folder {
        /// The library folder.
        root: RootId,
        /// The folder relative to the library folder, empty for the library folder itself.
        path: PathBuf,
        /// Whether files in its subfolders are included.
        subfolders: bool,
        /// Whether only files that were not found are included.
        unavailable: bool,
    },
    /// The files of every library that meet each of these conditions, from the top level of
    /// [`choices`](super::choices) down, such as those of one album of an artist.
    Tagged(Vec<Condition>),
}

impl Scope {
    /// Whether files can enter or leave the scope because the sort order of a name changes, which
    /// other files with that name decide too.
    #[must_use]
    pub fn follows_sort_order(&self) -> bool {
        let Self::Tagged(conditions) = self else {
            return false;
        };
        deciding(conditions).any(|condition| matches!(condition, Condition::Initial(..)))
    }

    /// Return a test of whether the scope includes a file among `entries`, which are all files, or one
    /// of the `songs` within them. The library folders `roots` tell which library a file belongs to. `order` learns what it
    /// needs from the files.
    pub fn filter<'a>(
        &'a self,
        roots: &[Root],
        entries: &[Rc<Entry>],
        songs: &Songs,
        order: &'a mut SortOrder,
    ) -> impl Fn(&Entry) -> bool + 'a {
        let mut members = HashSet::new();
        let mut conditions = Vec::new();
        match self {
            Self::Library(library) => {
                let roots = roots.iter().filter(|root| root.library == *library);
                members.extend(roots.map(|root| root.id));
            }
            Self::Tagged(all) => {
                conditions.extend(deciding(all));
                for condition in &conditions {
                    if let Condition::Initial(field, _) = condition {
                        order.learn(*field, songs.among(entries));
                    }
                }
            }
            Self::All | Self::Unavailable | Self::Folder { .. } => {}
        }
        let order = &*order;
        move |entry| match self {
            Self::All => true,
            Self::Library(_) => members.contains(&entry.root),
            Self::Unavailable => entry.presence != Presence::Found,
            Self::Tagged(_) => {
                conditions.is_empty()
                    || order.facts(entry).is_some_and(|mut file| {
                        let mut conditions = conditions.iter();
                        conditions.all(|condition| condition.holds(&mut file))
                    })
            }
            Self::Folder {
                root,
                path,
                subfolders,
                unavailable,
            } => {
                let parent = entry.path.parent().unwrap_or(Path::new(""));
                let disc = disc::folder(&entry.path);
                entry.root == *root
                    && !(*unavailable && entry.presence == Presence::Found)
                    && if *subfolders {
                        parent.starts_with(path)
                    } else {
                        parent == path || disc.is_some_and(|disc| disc == path)
                    }
            }
        }
    }
}

/// Indexed files as read-only grid records with the file columns.
///
/// Records keep the order they were added in. Entries are shared with the caller's own copy of
/// the index, so showing a subset costs no tag data.
pub struct Files {
    columns: Columns,
    roots: HashMap<RootId, Rc<Path>>,
    names: Names,
    entries: Vec<Rc<Entry>>,
    records: HashMap<FileId, RecordId>,
    playing: Option<Playing>,
    /// Whether the songs within a file are below it, rather than among the files.
    below: bool,
    /// How many of the entries are such songs.
    songs: u32,
    /// The files with songs below them, and where they are in there.
    branches: Vec<Branch>,
    branch_of: HashMap<RecordId, usize>,
}

/// The file that is played, or that playing was paused in.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Playing {
    /// Its full path.
    pub path: PathBuf,
    /// Which song of the file it is, if it is not all of it.
    pub number: Option<u32>,
    /// Whether the playlist has it.
    pub listed: bool,
}

impl Playing {
    /// The mark beside the song in the file list and the tag editor.
    #[must_use]
    pub fn mark(&self) -> Mark {
        Mark {
            kind: MarkKind::Current,
            meaning: tr!("current song"),
            highlighted: self.listed,
        }
    }
}

impl Files {
    /// The tags that these files have columns for, with what they say of the files.
    #[must_use]
    pub fn custom(&self) -> &Custom {
        self.columns.custom()
    }

    /// Show `entries` of the library folders `roots` in these columns, or in the usual ones and those
    /// of custom tags. Entries of other folders are left out, as their paths are unknown.
    ///
    /// # Panics
    ///
    /// Panics if there are more entries than fit in a `u32`.
    #[must_use]
    pub fn new(
        roots: &[Root],
        entries: impl IntoIterator<Item = Rc<Entry>>,
        columns: impl Into<Columns>,
    ) -> Self {
        Self::with(roots, entries, columns.into(), false)
    }

    /// The same with the songs within a file below it, where they can be opened. They have to come
    /// after the file, in the order in which they are heard.
    ///
    /// # Panics
    ///
    /// Panics if there are more entries than fit in a `u32`.
    #[must_use]
    pub fn with_songs_below(
        roots: &[Root],
        entries: impl IntoIterator<Item = Rc<Entry>>,
        columns: impl Into<Columns>,
    ) -> Self {
        Self::with(roots, entries, columns.into(), true)
    }

    fn with(
        roots: &[Root],
        entries: impl IntoIterator<Item = Rc<Entry>>,
        columns: Columns,
        below: bool,
    ) -> Self {
        let entries = entries.into_iter();
        let (expected, _) = entries.size_hint();
        let mut files = Self {
            columns,
            roots: roots
                .iter()
                .map(|root| (root.id, root.path.as_path().into()))
                .collect(),
            names: Names::new(roots),
            entries: Vec::with_capacity(expected),
            records: HashMap::with_capacity(expected),
            playing: None,
            below,
            songs: 0,
            branches: Vec::new(),
            branch_of: HashMap::new(),
        };
        for entry in entries {
            files.push(entry);
        }
        files
    }

    /// The columns, which depend on the custom tags and on the computed ones.
    #[must_use]
    pub fn columns(&self) -> &Columns {
        &self.columns
    }

    /// Show the columns for another set of custom tags. Their values come from the items the
    /// index already holds. Returns where each previous field is now, for
    /// [`Grid::reshape_source`](crate::grid::Grid::reshape_source).
    pub fn set_custom(&mut self, custom: &Custom) -> Vec<Option<FieldId>> {
        self.columns.set_custom(custom)
    }

    /// Show these computed columns, and return the same as [`set_custom`](Self::set_custom).
    pub fn set_computed(&mut self, computed: &Rc<[Computed]>) -> Vec<Option<FieldId>> {
        self.columns.set_computed(computed)
    }

    /// Learn a library folder added since, so that its files can be shown.
    pub fn add_root(&mut self, root: &Root) {
        self.roots.insert(root.id, root.path.as_path().into());
    }

    /// Call library folders by these names. Return whether any of them is another one.
    pub fn set_names(&mut self, names: Names) -> bool {
        let changed = self.names != names;
        self.names = names;
        changed
    }

    /// Mark the file that is played, and no other. It need not be one of these.
    pub fn set_playing(&mut self, playing: Option<Playing>) {
        self.playing = playing;
    }

    /// Return the entry shown by a valid record.
    #[must_use]
    pub fn entry(&self, record: RecordId) -> &Entry {
        &self.entries[record.0 as usize]
    }

    /// Return the record showing a file, if it is shown.
    #[must_use]
    pub fn record(&self, id: FileId) -> Option<RecordId> {
        self.records.get(&id).copied()
    }

    /// Return the full path of a valid record's file.
    #[must_use]
    pub fn path(&self, record: RecordId) -> PathBuf {
        let entry = self.entry(record);
        self.roots[&entry.root].join(&entry.path)
    }

    /// Return a valid record's file as a song for a playlist.
    #[must_use]
    pub fn song(&self, record: RecordId) -> Song {
        let entry = &self.entries[record.0 as usize];
        Song {
            folder: Rc::clone(&self.roots[&entry.root]),
            entry: Rc::clone(entry),
        }
    }

    /// Add a file as the last record and return the record, or `None` without adding it when its
    /// library folder is unknown.
    ///
    /// # Panics
    ///
    /// Panics if the file is already shown or there would be more records than fit in a `u32`.
    pub fn push(&mut self, entry: Rc<Entry>) -> Option<RecordId> {
        if !self.roots.contains_key(&entry.root) {
            return None;
        }
        let record = RecordId(u32::try_from(self.entries.len()).expect("file count fits u32"));
        assert!(
            self.records.insert(entry.id, record).is_none(),
            "a file is shown once"
        );
        if let Some(number) = entry.number() {
            self.songs += 1;
            let file = self.record(entry.id.file()).filter(|_| self.below);
            if let Some(parent) = file {
                let branch = *self.branch_of.entry(parent).or_insert_with(|| {
                    self.branches.push(Branch {
                        key: entry.id.file().0,
                        parent,
                        children: Vec::new(),
                    });
                    self.branches.len() - 1
                });
                self.branches[branch].children.push((record, number));
            }
        }
        self.entries.push(entry);
        Some(record)
    }

    /// How many of the records are songs within a file.
    #[must_use]
    pub fn songs(&self) -> u32 {
        self.songs
    }

    /// Show the new state of a file, if it is shown, and return whether it is.
    pub fn replace(&mut self, entry: Rc<Entry>) -> bool {
        let Some(record) = self.record(entry.id) else {
            return false;
        };
        self.entries[record.0 as usize] = entry;
        true
    }
}

impl Source for Files {
    fn records(&self) -> u32 {
        u32::try_from(self.entries.len()).expect("file count fits u32")
    }

    fn branches(&self) -> &[Branch] {
        &self.branches
    }

    fn subdued(&self, record: RecordId, field: FieldId) -> bool {
        let entry = self.entry(record);
        let column = self.columns.get(field);
        entry.within.is_some() && column.of_file(|tag| !entry.inherits(tag))
    }

    fn fields(&self) -> usize {
        self.columns.count()
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        self.columns.title(field)
    }

    fn formula(&self, field: FieldId) -> Option<Cow<'_, str>> {
        self.columns.formula(field)
    }

    fn field_key(&self, field: FieldId) -> Option<Cow<'_, str>> {
        Some(self.columns.get(field).key())
    }

    fn available(&self, field: FieldId) -> bool {
        self.columns.available(field)
    }

    fn symbols(&self, field: FieldId) -> Option<Symbols> {
        self.columns.symbols(field)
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

    fn part(&self, field: FieldId) -> Option<Part> {
        self.columns.part(field)
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let entry = self.entry(record);
        let root = &self.roots[&entry.root];
        file_text(&self.columns, &self.names, root, entry, field)
    }

    fn stand_in(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let entry = self.entry(record);
        file_stand_in(&self.columns, &self.roots[&entry.root], entry, field)
    }

    fn detail(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let note = self.entry(record).note()?;
        (self.columns.get(field) == Column::FileName).then(|| printable(note))
    }

    fn remark<'a>(
        &'a self,
        cell: CellId,
        _edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<Cow<'a, str>> {
        file_remark(&self.columns, self.entry(cell.record), cell.field)
    }

    fn mark(&self, record: RecordId) -> Option<Mark> {
        let playing = self.playing.as_ref()?;
        let entry = self.entry(record);
        let path = playing.path.strip_prefix(&self.roots[&entry.root]);
        // A file has the mark too while one of its songs is played, as those can be out of sight.
        let plays = entry.within.is_none() || entry.number() == playing.number;
        (path == Ok(&entry.path) && plays).then(|| playing.mark())
    }

    fn editable(&self, _cell: CellId) -> bool {
        false
    }
}

/// What a file has in a column. Its path is relative to the folder at `root`.
pub(super) fn file_text<'a>(
    columns: &Columns,
    names: &'a Names,
    root: &'a Path,
    entry: &'a Entry,
    field: FieldId,
) -> Cow<'a, str> {
    let custom = columns.custom();
    let text: Cow<'_, str> = match columns.get(field) {
        Column::FileName => name(entry),
        Column::Folder => names.folder_of(root, &entry.path),
        Column::Tag(Field::Pictures) => entry
            .content
            .info()
            .map_or(Cow::Borrowed(""), |info| info.tags.picture_text()),
        Column::Tag(field) => entry.values(field, custom).join(SEPARATOR).into(),
        Column::Kept => entry.kept_names(custom).into(),
        Column::Computed(_) => {
            let computed = columns.computed(field).expect("the column of this field");
            computed.text(entry, custom).into()
        }
        Column::Duration => entry
            .length()
            .map_or(Cow::Borrowed(""), |length| duration(length).into()),
        // That of the file says nothing about one song in it.
        Column::Size if entry.within.is_some() => "".into(),
        column => entry
            .content
            .info()
            .map_or(Cow::Borrowed(""), |info| info_text(column, info)),
    };
    printable(text)
}

fn name(entry: &Entry) -> Cow<'_, str> {
    let name = entry.path.file_name();
    name.map_or(Cow::Borrowed(""), OsStr::to_string_lossy)
}

/// What a file shows in a column that it has nothing for. Many videos have no tags at all, and are
/// only told apart by their names.
pub(super) fn file_stand_in<'a>(
    columns: &Columns,
    root: &Path,
    entry: &'a Entry,
    field: FieldId,
) -> Option<Cow<'a, str>> {
    let title = columns.get(field) == Column::Tag(Field::Title);
    title.then(|| {
        if let Some(within) = &entry.within {
            return tr!("Subtrack {number}", number = within.song.number).into();
        }
        let path = root.join(&entry.path);
        if disc::folder(&path).is_none() {
            return printable(name(entry));
        }
        let name = disc::name(&path).to_string_lossy();
        printable(name.into_owned().into())
    })
}

/// What to know about the value that a file has in a column.
pub(super) fn file_remark<'a>(
    columns: &Columns,
    entry: &Entry,
    field: FieldId,
) -> Option<Cow<'a, str>> {
    let column = columns.get(field).tag()?;
    Some(entry.remark(column, columns.custom())?.into())
}

fn info_text(column: Column, info: &Info) -> Cow<'_, str> {
    match column {
        Column::Format => Cow::Borrowed(info.format.label()),
        Column::Bitrate => info
            .bitrate_kbps
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} kbit/s").into()),
        Column::SampleRate => info
            .sample_rate
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} Hz").into()),
        Column::Channels => info
            .channels
            .map_or(Cow::Borrowed(""), |channels| channels.to_string().into()),
        Column::Resolution => resolution(info.resolution).into(),
        Column::Size => megabytes(info.size).into(),
        Column::FileName
        | Column::Folder
        | Column::Duration
        | Column::Tag(_)
        | Column::DatePart(..)
        | Column::Kept
        | Column::Computed(_) => "".into(),
    }
}

/// A folder in the navigation tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Folder {
    /// The library folder it belongs to.
    pub root: RootId,
    /// The path relative to the library folder, empty for the library folder itself.
    pub path: PathBuf,
    /// The name to show.
    pub name: String,
    /// Subfolders containing indexed files, in natural order.
    pub children: Vec<Folder>,
}

/// Build the tree of each library folder's subfolders that contain indexed files, missing ones
/// included. A disc is in the folder that it goes by. Library folders keep their order; subfolders are
/// in natural order.
#[must_use]
pub fn folders<'a>(roots: &[Root], entries: impl IntoIterator<Item = &'a Entry>) -> Vec<Folder> {
    let mut children = HashMap::<(RootId, &Path), Vec<&Path>>::new();
    let mut known = HashSet::<(RootId, &Path)>::new();
    let mut last = None;
    for entry in entries {
        let folder = disc::folder(&entry.path).or(entry.path.parent());
        let mut folder = folder.unwrap_or(Path::new(""));
        // Mostly, files of the same folder come one after the other.
        if last.replace((entry.root, folder)) == Some((entry.root, folder)) {
            continue;
        }
        // Stop at a folder already seen: its ancestors are already in the tree.
        while !folder.as_os_str().is_empty() && known.insert((entry.root, folder)) {
            let parent = folder.parent().unwrap_or(Path::new(""));
            children
                .entry((entry.root, parent))
                .or_default()
                .push(folder);
            folder = parent;
        }
    }
    let names = Names::new(roots);
    roots
        .iter()
        .map(|root| Folder {
            root: root.id,
            path: PathBuf::new(),
            name: names.of(&root.path).into_owned(),
            children: subfolders(&children, root.id, Path::new("")),
        })
        .collect()
}

/// Build the trees that [`folders`] builds, of only the library folders and subfolders that
/// contain files that were not found when they were last looked for.
#[must_use]
pub fn unavailable_folders(roots: &[Root], entries: &[Rc<Entry>]) -> Vec<Folder> {
    let entries = entries.iter().map(AsRef::as_ref);
    let gone = entries.filter(|entry: &&Entry| entry.presence != Presence::Found);
    let known: HashSet<_> = gone.clone().map(|entry| entry.root).collect();
    let mut folders = folders(roots, gone);
    folders.retain(|folder| known.contains(&folder.root));
    folders
}

fn subfolders(
    children: &HashMap<(RootId, &Path), Vec<&Path>>,
    root: RootId,
    path: &Path,
) -> Vec<Folder> {
    let Some(paths) = children.get(&(root, path)) else {
        return Vec::new();
    };
    let mut folders: Vec<_> = paths
        .iter()
        .map(|&path| Folder {
            root,
            path: path.to_owned(),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            children: subfolders(children, root, path),
        })
        .collect();
    folders.sort_by_cached_key(|folder| path_key(&folder.path));
    folders
}
