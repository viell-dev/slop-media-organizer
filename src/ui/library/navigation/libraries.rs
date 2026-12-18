//! The libraries' part of the navigation tree: under each library its files by artist, album
//! artist, album and genre, and its library folders with their subfolders.
//!
//! Rows are made when the row above them is expanded. From then on only those that differ are
//! replaced, so the tree keeps its place and its expanded rows while files are being read.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    ops::Range,
    path::Path,
    rc::Rc,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    library::{Folder, Library, LibraryId, Root, RootId, Scope},
    natural,
    tags::Field,
};

use super::{Node, Target, printable};

/// A way to browse the files of a library by the values of their tag fields.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(in crate::ui::library) enum Browse {
    Artists,
    AlbumArtists,
    Albums,
    Genres,
}

impl Browse {
    const ALL: [Self; 4] = [
        Self::Artists,
        Self::AlbumArtists,
        Self::Albums,
        Self::Genres,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::Artists => "Artists",
            Self::AlbumArtists => "Album Artists",
            Self::Albums => "Albums",
            Self::Genres => "Genres",
        }
    }

    /// The field of each level of rows, from the top, and the name of its row for files without
    /// a value.
    fn levels(self) -> &'static [(Field, &'static str)] {
        const ARTIST: (Field, &str) = (Field::Artist, "No Artist");
        const ALBUM_ARTIST: (Field, &str) = (Field::AlbumArtist, "No Album Artist");
        const ALBUM: (Field, &str) = (Field::Album, "No Album");
        const GENRE: (Field, &str) = (Field::Genre, "No Genre");
        match self {
            Self::Artists => &[ARTIST, ALBUM],
            Self::AlbumArtists => &[ALBUM_ARTIST, ALBUM],
            Self::Albums => &[ALBUM],
            Self::Genres => &[GENRE, ARTIST, ALBUM],
        }
    }

    /// The files of a library that have `values`, given from the top level down.
    pub(super) fn scope(self, library: LibraryId, values: &[Option<String>]) -> Scope {
        let fields = self.levels().iter().map(|(field, _)| *field);
        Scope::Values {
            library,
            values: fields.zip(values.iter().cloned()).collect(),
        }
    }
}

/// Finds the values that the files of a scope have in a field, in the order to show them.
pub(super) type Values = Box<dyn Fn(&Scope, Field) -> Vec<Option<String>>>;

/// The rows under the libraries.
#[derive(Default)]
pub(super) struct Libraries {
    shown: RefCell<Shown>,
    values: RefCell<Option<Values>>,
    /// The rows under each expanded item. Lists the tree has dropped stay until the next
    /// refresh.
    lists: RefCell<HashMap<Target, glib::WeakRef<gio::ListStore>>>,
    /// Whether a value is shown only because it is chosen. No file has it any more.
    outdated: Cell<bool>,
}

#[derive(Default)]
struct Shown {
    libraries: Vec<Library>,
    roots: Vec<Root>,
    /// The tree of each of the `roots`.
    folders: Vec<Folder>,
}

impl Shown {
    fn folder(&self, root: RootId, path: &Path) -> Option<&Folder> {
        let mut folder = self.folders.iter().find(|folder| folder.root == root)?;
        while folder.path != path {
            let mut children = folder.children.iter();
            folder = children.find(|child| path.starts_with(&child.path))?;
        }
        Some(folder)
    }
}

impl Libraries {
    /// Find the values to browse by with `values`.
    pub(super) fn set_values(&self, values: Values) {
        self.values.replace(Some(values));
    }

    /// Show these libraries and folders. `folders` has the tree of each of `roots`, in their
    /// order. The `chosen` row is replaced only if it differs.
    pub(super) fn set(
        &self,
        libraries: &[Library],
        roots: &[Root],
        folders: Vec<Folder>,
        chosen: Option<&Target>,
    ) {
        self.shown.replace(Shown {
            libraries: libraries.to_vec(),
            roots: roots.to_vec(),
            folders,
        });
        self.update(chosen, |target| !matches!(target, Target::Values { .. }));
    }

    /// Bring the rows for field values up to date. The value that is `chosen`, or above the
    /// chosen one, stays even if no file has it any more.
    pub(super) fn refresh_values(&self, chosen: Option<&Target>) {
        self.outdated.set(false);
        self.update(chosen, |target| matches!(target, Target::Values { .. }));
    }

    /// Bring the lists of rows under some items up to date. Rows that are chosen or expanded are
    /// replaced only if they differ.
    fn update(&self, chosen: Option<&Target>, which: impl Fn(&Target) -> bool) {
        let lists = self.lists();
        let expanded = lists.iter().map(|(target, _)| target);
        let kept = expanded.chain(chosen).cloned().collect();
        for (target, list) in lists.iter().filter(|(target, _)| which(target)) {
            update(list, &self.rows(target, chosen), &kept);
        }
    }

    /// Whether the last refresh left a row for a value that no file has.
    pub(super) fn outdated(&self) -> bool {
        self.outdated.get()
    }

    /// The lists of rows the tree still has.
    fn lists(&self) -> Vec<(Target, gio::ListStore)> {
        let mut lists = self.lists.borrow_mut();
        lists.retain(|_, list| list.upgrade().is_some());
        let live = lists.iter();
        live.filter_map(|(target, list)| Some((target.clone(), list.upgrade()?)))
            .collect()
    }

    /// The library that a library folder belongs to.
    pub(super) fn library_of(&self, root: RootId) -> Option<LibraryId> {
        let shown = self.shown.borrow();
        let root = shown.roots.iter().find(|known| known.id == root)?;
        Some(root.library)
    }

    /// The rows of the libraries themselves.
    pub(super) fn top(&self) -> Vec<Node> {
        let shown = self.shown.borrow();
        let libraries = shown.libraries.iter();
        libraries
            .map(|library| Node {
                target: Target::Library(library.id),
                name: library.name.clone(),
                tooltip: format!("Every file in {}", library.name),
                leaf: false,
            })
            .collect()
    }

    /// The rows under a library or an item in it.
    pub(super) fn children(self: &Rc<Self>, node: &Node) -> Option<gio::ListModel> {
        if node.leaf {
            return None;
        }
        let list = gio::ListStore::new::<glib::BoxedAnyObject>();
        let target = node.target.clone();
        let mut lists = self.lists.borrow_mut();
        lists.insert(target.clone(), list.downgrade());
        drop(lists);
        if matches!(target, Target::Values { .. }) {
            // Finding values takes a pass over all files. The tree also asks for the rows to
            // learn whether a row can be expanded, and then drops them at once. Rows that are
            // still wanted a moment later arrive before the next frame is drawn.
            let (this, wanted) = (Rc::downgrade(self), list.downgrade());
            glib::idle_add_local_full(glib::Priority::HIGH_IDLE, move || {
                if let (Some(this), Some(list)) = (this.upgrade(), wanted.upgrade()) {
                    update(&list, &this.rows(&target, None), &HashSet::new());
                }
                glib::ControlFlow::Break
            });
        } else {
            update(&list, &self.rows(&target, None), &HashSet::new());
        }
        Some(list.upcast())
    }

    fn rows(&self, target: &Target, chosen: Option<&Target>) -> Vec<Node> {
        let shown = self.shown.borrow();
        match target {
            Target::Library(library) => headings(*library),
            Target::Folders(library) => {
                let folders = shown.roots.iter().zip(&shown.folders);
                folders
                    .filter(|(root, _)| root.library == *library)
                    .map(|(root, folder)| folder_row(folder, &root.path))
                    .collect()
            }
            Target::Folder { root, path } => {
                let folder = shown.folder(*root, path);
                let children = folder.into_iter().flat_map(|folder| &folder.children);
                children
                    .map(|folder| folder_row(folder, &folder.path))
                    .collect()
            }
            Target::Values {
                library,
                by,
                values,
            } => self.value_rows(*library, *by, values, chosen),
            Target::ThisPc | Target::Place(_) => Vec::new(),
        }
    }

    /// The rows for the values of the next level below those in `above`.
    fn value_rows(
        &self,
        library: LibraryId,
        by: Browse,
        above: &[Option<String>],
        chosen: Option<&Target>,
    ) -> Vec<Node> {
        let levels = by.levels();
        let find = self.values.borrow();
        let (Some((field, without)), Some(find)) = (levels.get(above.len()), &*find) else {
            return Vec::new();
        };
        let mut values = find(&by.scope(library, above), *field);
        if let Some(Target::Values {
            library: chosen_library,
            by: chosen_by,
            values: chosen,
        }) = chosen
            && (*chosen_library, *chosen_by) == (library, by)
            && let Some([value, ..]) = chosen.strip_prefix(above)
            && !values.contains(value)
        {
            let place = value.as_ref().map_or(values.len(), |value| {
                values.partition_point(|known| {
                    let known = known.as_ref();
                    known.is_some_and(|known| natural::compare(known, value).is_lt())
                })
            });
            values.insert(place, value.clone());
            self.outdated.set(true);
        }
        let rows = values.into_iter().map(|value| {
            let name = value.as_deref().map_or((*without).to_owned(), printable);
            let mut values = above.to_vec();
            values.push(value);
            Node {
                leaf: values.len() == levels.len(),
                target: Target::Values {
                    library,
                    by,
                    values,
                },
                tooltip: name.clone(),
                name,
            }
        });
        rows.collect()
    }
}

/// The ways to browse a library, which are the rows under it.
fn headings(library: LibraryId) -> Vec<Node> {
    let mut rows: Vec<_> = Browse::ALL
        .into_iter()
        .map(|by| Node {
            target: Target::Values {
                library,
                by,
                values: Vec::new(),
            },
            name: by.name().to_owned(),
            tooltip: "Every file in the library, by the values of its tags".to_owned(),
            leaf: false,
        })
        .collect();
    rows.push(Node {
        target: Target::Folders(library),
        name: "Folders".to_owned(),
        tooltip: "Every file in the library, by folder".to_owned(),
        leaf: false,
    });
    rows
}

fn folder_row(folder: &Folder, path: &Path) -> Node {
    Node {
        target: Target::Folder {
            root: folder.root,
            path: folder.path.clone(),
        },
        name: folder.name.clone(),
        tooltip: path.display().to_string(),
        leaf: folder.children.is_empty(),
    }
}

/// The most separate changes to make in one list. The tree takes a fraction of a millisecond for
/// each, and more in a longer list.
const MAX_CHANGES: usize = 128;

/// Rows of a list to replace with new ones.
struct Change {
    old: Range<usize>,
    new: Range<usize>,
}

/// Show `rows` in a list, replacing only those that differ, so that the others stay selected
/// and expanded.
///
/// When many rows differ, those between two close changes are replaced along with them, unless
/// one of them is `kept`.
pub(super) fn update(list: &gio::ListStore, rows: &[Node], kept: &HashSet<Target>) {
    let mut changes = changes(list, rows);
    if changes.len() > MAX_CHANGES {
        // So few rows lie between each two changes that are joined that at most as many changes
        // as allowed are left, and one more for each kept row.
        let close = rows.len() / MAX_CHANGES;
        changes.dedup_by(|next, change| {
            let between = &rows[change.new.end..next.new.start];
            let join =
                between.len() <= close && !between.iter().any(|row| kept.contains(&row.target));
            if join {
                change.old.end = next.old.end;
                change.new.end = next.new.end;
            }
            join
        });
    }
    let index = |index| u32::try_from(index).expect("row count fits u32");
    // From the end, so that the rows before stay where they are.
    for Change { old, new } in changes.into_iter().rev() {
        let new: Vec<_> = rows[new]
            .iter()
            .map(|node| glib::BoxedAnyObject::new(node.clone()))
            .collect();
        list.splice(index(old.start), index(old.len()), &new);
    }
}

/// The changes that make a list show `rows`, in order.
fn changes(list: &gio::ListStore, rows: &[Node]) -> Vec<Change> {
    let places: HashMap<_, _> = rows.iter().zip(0..).collect();
    let mut changes = Vec::new();
    // The rows after the last one in both, in the list and in `rows`.
    let (mut old, mut new) = (0, 0);
    for (index, item) in list.iter::<glib::BoxedAnyObject>().enumerate() {
        let item = item.expect("the list does not change meanwhile");
        let Some(&place) = places.get(&*item.borrow::<Node>()) else {
            continue;
        };
        if place < new {
            continue;
        }
        changes.push(Change {
            old: old..index,
            new: new..place,
        });
        (old, new) = (index + 1, place + 1);
    }
    changes.push(Change {
        old: old..list.n_items() as usize,
        new: new..rows.len(),
    });
    changes.retain(|change| !change.old.is_empty() || !change.new.is_empty());
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str) -> Node {
        Node {
            target: Target::Place(name.into()),
            name: name.to_owned(),
            tooltip: String::new(),
            leaf: true,
        }
    }

    /// Changes made to a list: their position, rows removed and rows added.
    type Log = Rc<RefCell<Vec<(u32, u32, u32)>>>;

    fn list() -> (gio::ListStore, Log) {
        let list = gio::ListStore::new::<glib::BoxedAnyObject>();
        let changes = Rc::new(RefCell::new(Vec::new()));
        list.connect_items_changed({
            let changes = Rc::clone(&changes);
            move |_, position, removed, added| {
                changes.borrow_mut().push((position, removed, added));
            }
        });
        (list, changes)
    }

    fn shown(list: &gio::ListStore) -> Vec<Node> {
        let items = list.iter::<glib::BoxedAnyObject>();
        items
            .map(|item| item.unwrap().borrow::<Node>().clone())
            .collect()
    }

    #[test]
    fn updating_a_list_replaces_only_what_differs() {
        let (list, changes) = list();
        for (names, expected) in [
            ("bdf", &[(0, 0, 3)][..]),
            ("bdf", &[]),
            ("abcdfg", &[(3, 0, 1), (1, 0, 1), (0, 0, 1)]),
            ("acxf", &[(5, 1, 0), (3, 1, 1), (1, 1, 0)]),
            ("fa", &[(1, 3, 0), (0, 0, 1)]),
            ("", &[(0, 2, 0)]),
        ] {
            let names = names.split("").filter(|name| !name.is_empty());
            let rows: Vec<_> = names.map(row).collect();
            update(&list, &rows, &HashSet::new());
            assert_eq!(shown(&list), rows);
            assert_eq!(changes.take(), expected);
        }
    }

    #[test]
    fn many_changes_to_a_list_are_joined_around_kept_rows() {
        let (list, changes) = list();
        let names = |step| {
            (0..100 * MAX_CHANGES)
                .step_by(step)
                .map(|n| format!("{n:05}"))
        };
        let rows = |step| names(step).map(|name| row(&name)).collect::<Vec<_>>();
        let kept = ["00300", "03100"].map(|name| Target::Place(name.into()));
        let kept = HashSet::from(kept);
        update(&list, &rows(2), &kept);
        let position = |name: &str| shown(&list).iter().position(|row| row.name == name);
        let item = |name| list.item(u32::try_from(position(name).unwrap()).unwrap());
        let (first, second, other) = (item("00300"), item("03100"), item("03102"));
        changes.take();

        update(&list, &rows(1), &kept);
        assert_eq!(shown(&list), rows(1));
        assert_eq!(changes.take().len(), 3, "one on each side of a kept row");
        assert_eq!((item("00300"), item("03100")), (first, second));
        assert_ne!(item("03102"), other);

        // Changes far from each other stay apart, so that the rows between them do too.
        let mut fewer = rows(1);
        fewer.retain(|row| {
            let number: usize = row.name.parse().unwrap();
            number % 1000 >= 60 || number % 2 == 1
        });
        let between = item("03500");
        update(&list, &fewer, &kept);
        assert_eq!(shown(&list), fewer);
        assert_eq!(changes.take().len(), MAX_CHANGES.div_ceil(10));
        assert_eq!(item("03500"), between);
    }
}
