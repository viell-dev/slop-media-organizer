//! The computed columns, which the files and the playlist share, and the file that keeps them.

pub(super) mod dialog;

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::glib;
use media_organizer::{
    folder::{Computed, ComputedId},
    grid::{FieldId, Grid, Position, RecordId, Source},
    library::{Entry, Files, Playlist},
    rename::{Level, text},
    tags::Custom,
};

use super::key_file;

/// The part of the file that is there once the user has changed a column. The columns that come with
/// the app are in the file then, so that they can be deleted.
const GENERAL: &str = "Computed Columns";
/// The number for the next column, so that none ever gets that of a deleted one. Layouts and presets
/// know the columns by them.
const NEXT: &str = "next";

/// How the parts of the file with a column each start.
const COLUMN: &str = "Column ";
const NAME: &str = "name";
const SHOWS: &str = "shows";

/// A list of files that can have computed columns.
pub(super) trait Listing: Source {
    fn custom(&self) -> &Custom;

    /// Have these columns, and return where each field is now.
    fn set_computed(&mut self, computed: &Rc<[Computed]>) -> Vec<Option<FieldId>>;

    fn entry(&self, record: RecordId) -> Rc<Entry>;
}

impl Listing for Files {
    fn custom(&self) -> &Custom {
        self.columns().custom()
    }

    fn set_computed(&mut self, computed: &Rc<[Computed]>) -> Vec<Option<FieldId>> {
        self.set_computed(computed)
    }

    fn entry(&self, record: RecordId) -> Rc<Entry> {
        self.song(record).entry
    }
}

impl Listing for Playlist {
    fn custom(&self) -> &Custom {
        self.custom()
    }

    fn set_computed(&mut self, computed: &Rc<[Computed]>) -> Vec<Option<FieldId>> {
        self.set_computed(computed)
    }

    fn entry(&self, record: RecordId) -> Rc<Entry> {
        Rc::clone(&self.song(record).entry)
    }
}

/// What the window for a column has to know about the list that it was opened from.
pub(super) struct Sample {
    custom: Custom,
    /// Some of its files, to show what the column has for them.
    files: Vec<Rc<Entry>>,
}

/// The most files that are shown there.
const SAMPLES: u32 = 100;

impl Sample {
    /// The files of a list from the focused one on, if it is a `T`.
    pub(super) fn of<T: Listing>(grid: &Grid) -> Option<Self> {
        let list = grid.source::<T>()?;
        let rows = grid.rows();
        let first = grid.cursor().map_or(0, |cursor| cursor.row);
        let first = first.min(rows.saturating_sub(SAMPLES));
        let files = (first..rows).take(SAMPLES as usize);
        let files = files.map(|row| list.entry(grid.cell(Position { row, column: 0 }).record));
        Some(Self {
            custom: list.custom().clone(),
            files: files.collect(),
        })
    }
}

type Listener = Box<dyn Fn(&Rc<[Computed]>) -> bool>;

pub(super) struct ComputedColumns {
    path: PathBuf,
    current: RefCell<Rc<[Computed]>>,
    listeners: RefCell<Vec<Listener>>,
}

impl ComputedColumns {
    /// The columns in the file at `path`, or those that come with the app if there is none.
    pub(super) fn load(path: PathBuf) -> Rc<Self> {
        Rc::new(Self {
            current: RefCell::new(read(&path)),
            path,
            listeners: RefCell::default(),
        })
    }

    pub(super) fn current(&self) -> Rc<[Computed]> {
        Rc::clone(&self.current.borrow())
    }

    /// Call `changed` with the columns after each change, until it returns `false`.
    pub(super) fn connect(&self, changed: impl Fn(&Rc<[Computed]>) -> bool + 'static) {
        self.listeners.borrow_mut().push(Box::new(changed));
    }

    /// Whether another column than this one has a name. The case makes no difference.
    pub(super) fn is_taken(&self, name: &str, id: Option<ComputedId>) -> bool {
        let name = name.trim().to_lowercase();
        let current = self.current.borrow();
        let mut others = current.iter().filter(|column| Some(column.id) != id);
        others.any(|other| {
            let mut names = [&other.name, other.display_name()].into_iter();
            names.any(|other| other.to_lowercase() == name)
        })
    }

    /// Keep a column in place of the one with this ID, or as a new one, and return its ID.
    pub(super) fn keep(
        &self,
        id: Option<ComputedId>,
        name: &str,
        parts: Level,
    ) -> Result<ComputedId, String> {
        // A name that comes with the app stays the English one if the user leaves it as shown.
        let current = self.current();
        let mut same = current.iter().filter(|column| Some(column.id) == id);
        let same = same.find(|column| column.display_name() == name);
        let name = same.map_or(name, |column| &column.name);
        let mut kept = ComputedId(0);
        self.change(|file| {
            kept = id.unwrap_or_else(|| next(file));
            let column = Computed {
                id: kept,
                name: name.to_owned(),
                parts,
            };
            write(file, &column);
        })?;
        Ok(kept)
    }

    pub(super) fn delete(&self, id: ComputedId) -> Result<(), String> {
        self.change(|file| {
            let _ = file.remove_group(&group(id));
        })
    }

    fn change(&self, change: impl FnOnce(&glib::KeyFile)) -> Result<(), String> {
        key_file::change(&self.path, |file| {
            if !is_own(file) {
                // It comes first in the file, so that a file that was cut off still has the number.
                file.set_uint64(GENERAL, NEXT, 0);
                for column in Computed::built_in() {
                    write(file, &column);
                }
            }
            // One that is deleted now still counts.
            let before = next(file);
            change(file);
            file.set_uint64(GENERAL, NEXT, next(file).max(before).0.into());
        })?;
        let columns = read(&self.path);
        self.current.replace(Rc::clone(&columns));
        // A listener may connect another while the list is out.
        let mut listeners = self.listeners.take();
        listeners.retain(|changed| changed(&columns));
        listeners.append(&mut self.listeners.borrow_mut());
        self.listeners.replace(listeners);
        Ok(())
    }
}

fn group(id: ComputedId) -> String {
    format!("{COLUMN}{}", id.0)
}

/// The columns that a file has parts for, also those that this build cannot read.
fn ids(file: &glib::KeyFile) -> Vec<ComputedId> {
    let groups = file.groups();
    let ids = groups
        .iter()
        .filter_map(|group| group.strip_prefix(COLUMN)?.parse().ok());
    let mut ids: Vec<_> = ids.map(ComputedId).collect();
    ids.sort_unstable();
    ids
}

fn next(file: &glib::KeyFile) -> ComputedId {
    let stored = file.uint64(GENERAL, NEXT).ok();
    let stored = stored.and_then(|next| u32::try_from(next).ok());
    let last = ids(file).last().map_or(0, |id| id.0);
    ComputedId(stored.unwrap_or(1).max(last.saturating_add(1)))
}

/// Whether the file has the columns as the user left them. They are not replaced if a damaged one
/// only has some of them.
fn is_own(file: &glib::KeyFile) -> bool {
    file.has_group(GENERAL) || !ids(file).is_empty()
}

fn read(path: &Path) -> Rc<[Computed]> {
    let file = key_file::read(path);
    if !is_own(&file) {
        return Computed::built_in().into();
    }
    let columns = ids(&file).into_iter().filter_map(|id| {
        let group = group(id);
        Some(Computed {
            id,
            name: file.string(&group, NAME).ok()?.into(),
            parts: text::read(&file.string(&group, SHOWS).ok()?)?,
        })
    });
    columns.collect()
}

fn write(file: &glib::KeyFile, column: &Computed) {
    let group = group(column.id);
    file.set_string(&group, NAME, &column.name);
    file.set_string(&group, SHOWS, &text::write(&column.parts));
}

#[cfg(test)]
mod tests {
    use std::fs;

    use media_organizer::rename::{Part, Value};

    use super::*;

    fn parts() -> Level {
        vec![Part::value(Value::FileName), Part::text(" = \"x\"\n")]
    }

    fn names(columns: &ComputedColumns) -> Vec<(u32, String)> {
        let current = columns.current();
        let names = current
            .iter()
            .map(|column| (column.id.0, column.name.clone()));
        names.collect()
    }

    fn named(columns: &[(u32, &str)]) -> Vec<(u32, String)> {
        let columns = columns.iter();
        columns
            .map(|(id, name)| (*id, (*name).to_owned()))
            .collect()
    }

    #[test]
    fn columns_are_kept_with_numbers_that_are_never_used_again() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config/computed-columns.ini");
        let load = || ComputedColumns::load(path.clone());
        let columns = load();
        assert_eq!(names(&columns), named(&[(1, "Full title")]));
        assert!(!path.exists(), "nothing was changed yet");

        // The first change keeps those of the app too.
        let heard = Rc::new(RefCell::new(0));
        columns.connect({
            let heard = Rc::clone(&heard);
            move |columns| {
                *heard.borrow_mut() = columns.len();
                true
            }
        });
        let id = columns.keep(None, "Mine", parts()).unwrap();
        assert_eq!((id, *heard.borrow()), (ComputedId(2), 2));
        assert_eq!(names(&load()), named(&[(1, "Full title"), (2, "Mine")]));
        assert_eq!(load().current()[0], Computed::built_in()[0]);
        assert_eq!(load().current()[1].parts, parts());

        // The one of the app can be another, or gone, and so can the last one.
        columns.keep(Some(ComputedId(1)), "Whole", parts()).unwrap();
        columns.delete(id).unwrap();
        assert_eq!(names(&columns), named(&[(1, "Whole")]));
        assert_eq!(
            load().keep(None, "Other", parts()).unwrap(),
            ComputedId(3),
            "layouts still have the number of the deleted one"
        );
        for id in [1, 3] {
            load().delete(ComputedId(id)).unwrap();
        }
        assert_eq!(names(&load()), []);
        assert_eq!(
            load().keep(None, "Last", parts()).unwrap(),
            ComputedId(4),
            "also once there are none"
        );
    }

    #[test]
    fn what_is_left_of_a_damaged_file_stays() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("computed-columns.ini");
        let columns = ComputedColumns::load(path.clone());
        for (id, name) in [
            (Some(ComputedId(1)), "Whole"),
            (None, "Two"),
            (None, "Three"),
        ] {
            columns.keep(id, name, parts()).unwrap();
        }
        let whole = fs::read_to_string(&path).unwrap();
        let (kept, _) = whole.split_once("[Column 3]").unwrap();
        fs::write(&path, kept).unwrap();
        let columns = ComputedColumns::load(path.clone());
        assert_eq!(names(&columns), named(&[(1, "Whole"), (2, "Two")]));
        assert_eq!(columns.keep(None, "New", parts()), Ok(ComputedId(4)));

        // Someone may have taken out the first part.
        let (_, kept) = whole.split_once("[Column 1]").unwrap();
        fs::write(&path, format!("[Column 1]{kept}")).unwrap();
        let columns = ComputedColumns::load(path);
        assert_eq!(columns.current().len(), 3);
        assert_eq!(columns.keep(None, "New", parts()), Ok(ComputedId(4)));
        assert_eq!(names(&columns)[0].1, "Whole");
    }

    #[test]
    fn a_name_is_only_taken_by_another_column() {
        let columns = ComputedColumns::load(PathBuf::new());
        assert!(columns.is_taken(" full TITLE", None));
        assert!(!columns.is_taken("Full title", Some(ComputedId(1))));
        assert!(!columns.is_taken("Title", None));
    }

    #[test]
    fn a_column_of_a_later_version_stays_in_the_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("computed-columns.ini");
        let later = "[Column 5]\nname=Later\nshows={title sung=\"yes\"}\n";
        fs::write(&path, format!("[Computed Columns]\nnext=2\n\n{later}")).unwrap();
        let columns = ComputedColumns::load(path.clone());
        assert_eq!(names(&columns), []);
        assert_eq!(columns.keep(None, "Mine", parts()), Ok(ComputedId(6)));
        assert_eq!(names(&columns), named(&[(6, "Mine")]));
        assert!(fs::read_to_string(&path).unwrap().contains(later));
    }
}
