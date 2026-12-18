//! Indexed files as grid records, and the folder tree used to choose which of them to show.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use super::{Content, Entry, FileId, Info, LibraryId, Root, RootId, browse};
use crate::{
    folder::{Column, Columns, SEPARATOR, duration, megabytes, path_key},
    grid::{FieldId, RecordId, Source},
    tags::{Custom, Field},
};

/// Which indexed files the file list shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Scope {
    /// Every file of one library.
    Library(LibraryId),
    /// The files in one folder of a library folder.
    Folder {
        /// The library folder.
        root: RootId,
        /// The folder relative to the library folder, empty for the library folder itself.
        path: PathBuf,
        /// Whether files in its subfolders are included.
        subfolders: bool,
    },
    /// The files of one library that have each of these values in these standard fields, such
    /// as those of one album of an artist. `None` stands for files read without a value.
    Values {
        /// The library.
        library: LibraryId,
        /// The fields and the value of each.
        values: Vec<(Field, Option<String>)>,
    },
}

impl Scope {
    /// Return a test of whether the scope includes a file. The library folders `roots` tell
    /// which library a file belongs to.
    pub fn filter(&self, roots: &[Root]) -> impl Fn(&Entry) -> bool + '_ {
        let members: HashSet<_> = match self {
            Self::Library(library) | Self::Values { library, .. } => roots
                .iter()
                .filter(|root| root.library == *library)
                .map(|root| root.id)
                .collect(),
            Self::Folder { .. } => HashSet::new(),
        };
        move |entry| match self {
            Self::Library(_) => members.contains(&entry.root),
            Self::Values { values, .. } => {
                members.contains(&entry.root)
                    && values
                        .iter()
                        .all(|(field, value)| browse::has(entry, *field, value.as_deref()))
            }
            Self::Folder {
                root,
                path,
                subfolders,
            } => {
                let parent = entry.path.parent().unwrap_or(Path::new(""));
                entry.root == *root
                    && if *subfolders {
                        parent.starts_with(path)
                    } else {
                        parent == path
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
    roots: HashMap<RootId, PathBuf>,
    entries: Vec<Rc<Entry>>,
    records: HashMap<FileId, RecordId>,
}

impl Files {
    /// Show `entries` of the library folders `roots`, with a column for each custom tag in
    /// `custom` after the fixed ones. Entries of other folders are left out, as their paths are
    /// unknown.
    ///
    /// # Panics
    ///
    /// Panics if there are more entries than fit in a `u32`.
    #[must_use]
    pub fn new(
        roots: &[Root],
        entries: impl IntoIterator<Item = Rc<Entry>>,
        custom: Custom,
    ) -> Self {
        let mut files = Self {
            columns: Columns::new(custom),
            roots: roots
                .iter()
                .map(|root| (root.id, root.path.clone()))
                .collect(),
            entries: Vec::new(),
            records: HashMap::new(),
        };
        for entry in entries {
            files.push(entry);
        }
        files
    }

    /// The columns, which depend on the custom tags.
    #[must_use]
    pub fn columns(&self) -> &Columns {
        &self.columns
    }

    /// Show the columns for another set of custom tags. Their values come from the items the
    /// index already holds. Returns where each previous field is now, for
    /// [`Grid::reshape_source`](crate::grid::Grid::reshape_source).
    pub fn set_custom(&mut self, custom: &Custom) -> Vec<Option<FieldId>> {
        let columns = Columns::new(custom.clone());
        let mapping = self.columns.mapping(&columns);
        self.columns = columns;
        mapping
    }

    /// Learn a library folder added since, so that its files can be shown.
    pub fn add_root(&mut self, root: &Root) {
        self.roots.insert(root.id, root.path.clone());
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
        self.entries.push(entry);
        Some(record)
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

/// The folder of a file as lists show it: from the name of its library folder at `root` down.
pub(super) fn folder_text<'a>(root: &'a Path, entry: &'a Entry) -> Cow<'a, str> {
    let name = root_name(root);
    match entry.path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => Path::new(name)
            .join(parent)
            .to_string_lossy()
            .into_owned()
            .into(),
        _ => name.to_string_lossy(),
    }
}

/// Show NUL characters, which GTK text cannot hold, as a visible symbol.
fn printable(text: Cow<'_, str>) -> Cow<'_, str> {
    if text.contains('\0') {
        text.replace('\0', "\u{2400}").into()
    } else {
        text
    }
}

impl Source for Files {
    fn records(&self) -> u32 {
        u32::try_from(self.entries.len()).expect("file count fits u32")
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

    fn shown_by_default(&self, field: FieldId) -> bool {
        self.columns.shown_by_default(field)
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let entry = self.entry(record);
        let text: Cow<'_, str> = match (self.columns.get(field), &entry.content) {
            (Column::FileName, _) => entry
                .path
                .file_name()
                .map_or(Cow::Borrowed(""), OsStr::to_string_lossy),
            (Column::Folder, _) => folder_text(&self.roots[&entry.root], entry),
            (Column::Status, Content::Unread) if !entry.missing => "Not read yet".into(),
            (Column::Status, _) => entry.problem().map_or("", |(reason, _)| reason).into(),
            (column, Content::Readable(info)) => info_text(column, info, self.columns.custom()),
            _ => "".into(),
        };
        printable(text)
    }

    fn detail(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let (_, detail) = self.entry(record).problem()?;
        (self.columns.get(field) == Column::Status).then(|| printable(detail.into()))
    }

    fn editable(&self, _cell: crate::grid::CellId) -> bool {
        false
    }
}

fn info_text<'a>(column: Column, info: &'a Info, custom: &Custom) -> Cow<'a, str> {
    match column {
        Column::Tag(field) => info.field(field, custom).join(SEPARATOR).into(),
        Column::Format => Cow::Borrowed(&info.format),
        Column::Duration => duration(Duration::from_millis(info.duration_ms)).into(),
        Column::Bitrate => info
            .bitrate_kbps
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} kbps").into()),
        Column::SampleRate => info
            .sample_rate
            .map_or(Cow::Borrowed(""), |rate| format!("{rate} Hz").into()),
        Column::Channels => info
            .channels
            .map_or(Cow::Borrowed(""), |channels| channels.to_string().into()),
        Column::Size => megabytes(info.size).into(),
        Column::FileName | Column::Folder | Column::Status => "".into(),
    }
}

/// The files that are missing or could not be read, as read-only grid records with each file's
/// name, its folder and the short reason. The reason's [detail](Source::detail) is the full
/// message, and the folder's is its full path.
pub struct Problems {
    rows: Vec<Problem>,
}

struct Problem {
    id: FileId,
    name: String,
    folder: String,
    path: String,
    reason: String,
    detail: String,
}

impl Problems {
    /// The column with the file's name.
    pub const FILE_NAME: FieldId = FieldId(0);
    /// The column with the file's folder.
    pub const FOLDER: FieldId = FieldId(1);
    /// The column with the short reason.
    pub const REASON: FieldId = FieldId(2);
    const TITLES: [&str; 3] = ["File name", "Folder", "Reason"];

    /// List the files among `entries` that have a [problem](Entry::problem), in their order.
    /// Entries of folders not in `roots` are left out, as their paths are unknown.
    #[must_use]
    pub fn new<'a>(roots: &[Root], entries: impl IntoIterator<Item = &'a Entry>) -> Self {
        let roots: HashMap<_, _> = roots.iter().map(|root| (root.id, &root.path)).collect();
        let rows = entries
            .into_iter()
            .filter_map(|entry| {
                let (reason, detail) = entry.problem()?;
                let root = roots.get(&entry.root)?;
                let name = entry.path.file_name().unwrap_or_default();
                let path = root.join(&entry.path);
                let folder = path.parent().unwrap_or(root);
                Some(Problem {
                    id: entry.id,
                    name: name.to_string_lossy().into_owned(),
                    folder: folder_text(root, entry).into_owned(),
                    path: folder.to_string_lossy().into_owned(),
                    reason: reason.to_owned(),
                    detail: detail.to_owned(),
                })
            })
            .collect();
        Self { rows }
    }

    /// Return the file a valid record lists.
    #[must_use]
    pub fn file(&self, record: RecordId) -> FileId {
        self.rows[record.0 as usize].id
    }
}

impl Source for Problems {
    fn records(&self) -> u32 {
        u32::try_from(self.rows.len()).expect("file count fits u32")
    }

    fn fields(&self) -> usize {
        Self::TITLES.len()
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        Self::TITLES[field.0].into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let row = &self.rows[record.0 as usize];
        printable(Cow::Borrowed(match field {
            Self::FILE_NAME => &row.name,
            Self::FOLDER => &row.folder,
            _ => &row.reason,
        }))
    }

    fn detail(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let row = &self.rows[record.0 as usize];
        match field {
            Self::FILE_NAME => None,
            Self::FOLDER => Some(printable(Cow::Borrowed(&row.path))),
            _ => Some(printable(Cow::Borrowed(&row.detail))),
        }
    }

    fn editable(&self, _cell: crate::grid::CellId) -> bool {
        false
    }
}

/// The name shown for a library folder: its last component, or the whole path for `/`.
#[must_use]
pub fn root_name(path: &Path) -> &OsStr {
    path.file_name().unwrap_or(path.as_os_str())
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
/// included. Library folders keep their order; subfolders are in natural order.
#[must_use]
pub fn folders<'a>(roots: &[Root], entries: impl IntoIterator<Item = &'a Entry>) -> Vec<Folder> {
    let mut children = HashMap::<(RootId, &Path), Vec<&Path>>::new();
    let mut known = HashSet::<(RootId, &Path)>::new();
    for entry in entries {
        let mut folder = entry.path.parent().unwrap_or(Path::new(""));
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
    roots
        .iter()
        .map(|root| Folder {
            root: root.id,
            path: PathBuf::new(),
            name: root_name(&root.path).to_string_lossy().into_owned(),
            children: subfolders(&children, root.id, Path::new("")),
        })
        .collect()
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
