//! The **This device** part of the navigation tree: the home folder, the file system and the drives,
//! each with its subfolders.
//!
//! Nothing is read until a row is expanded. Subfolders are then listed off the main thread and
//! follow changes on disk.
//!
//! A drive that is not mounted has a row too. Choosing or expanding the row mounts the drive, and
//! a row for its folder takes the place of the row once the desktop announces the mount.

#[cfg_attr(windows, path = "locations/drives/windows.rs")]
#[cfg_attr(not(windows), path = "locations/drives/unix.rs")]
mod drives;
mod open;

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{natural, tr, tr_in};

#[cfg(test)]
pub(in crate::ui::library) use self::open::Failure;
use self::{
    drives::{Monitor, can_follow, other_names, own_links},
    open::{Opener, Progress},
};
use super::{Icon, Node, Target, printable, selection_target};
use crate::ui::soon;

/// How long the fixed places have to appear before the desktop is asked for its drives.
const DRIVES_DELAY: Duration = Duration::from_millis(50);

/// The attributes of a folder that Windows hides, and of one that is for Windows itself.
const HIDDEN: &str = "standard::is-hidden";
const SYSTEM: &str = "dos::is-system";

/// The places **This device** lists.
#[derive(Clone, Debug)]
pub(in crate::ui) struct Places {
    /// The home folder.
    pub(in crate::ui) home: PathBuf,
    /// The top of the file system, which all drives are in, if there is such a thing.
    pub(in crate::ui) file_system: Option<PathBuf>,
    /// The drives, or `None` for those the desktop announces.
    pub(in crate::ui) drives: Option<Vec<Drive>>,
}

/// A drive as the desktop knows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::ui) struct Drive {
    /// Tells drives apart while the program runs, if the desktop does. Some mounts are all it
    /// knows of a drive.
    pub(super) number: Option<u32>,
    pub(super) name: String,
    pub(super) icon: Icon,
    /// Where it is mounted, if it is.
    pub(super) folder: Option<PathBuf>,
}

impl Drive {
    fn node(&self) -> Option<Node> {
        Some(match (&self.folder, self.number) {
            (Some(folder), _) => place(&self.name, folder, self.icon),
            (None, Some(number)) => Node {
                target: Target::Drive(number),
                icon: Some(self.icon),
                name: printable(&self.name),
                tooltip: tr!("Not mounted. Choose it to open it.").to_owned(),
                first: false,
                leaf: false,
            },
            (None, None) => return None,
        })
    }
}

impl Places {
    /// The user's home folder, the whole file system and the desktop's drives.
    pub(in crate::ui) fn system() -> Self {
        Self {
            home: glib::home_dir(),
            file_system: cfg!(not(windows)).then(|| "/".into()),
            drives: None,
        }
    }

    /// The places that are always there, by their names.
    fn fixed(&self) -> impl Iterator<Item = (&'static str, &PathBuf, Icon)> {
        let file_system = self.file_system.iter();
        [(tr_in!("folder", "Home"), &self.home, Icon::Home)]
            .into_iter()
            .chain(file_system.map(|top| (tr!("File System"), top, Icon::FileSystem)))
    }
}

/// The rows directly under **This device**.
pub(super) struct Locations {
    places: Places,
    rows: gio::ListStore,
    /// The drives in the rows after the fixed places.
    drives: RefCell<Vec<Drive>>,
    loaded: Cell<bool>,
    /// The desktop's list of drives, kept while it is followed.
    monitor: RefCell<Option<Monitor>>,
    /// The drives the desktop has listed so far. Their numbers are their places here.
    #[cfg_attr(
        windows,
        expect(dead_code, reason = "Windows mounts all of them itself")
    )]
    volumes: Rc<RefCell<Vec<gio::Volume>>>,
    opener: RefCell<Opener>,
    /// How the drives that were to be opened fare.
    progress: RefCell<HashMap<u32, Progress>>,
    /// How many times one was to be opened.
    attempts: Cell<u32>,
    /// Called when that changes.
    progressed: RefCell<Option<Box<dyn Fn()>>>,
    /// The row that another one is taking the place of, and that one, for the same drive.
    replaced: RefCell<Option<(Target, Target)>>,
    /// The tree the rows are in.
    list: glib::WeakRef<gtk::ListView>,
    /// The folders whose subfolders have rows.
    listings: RefCell<Vec<Listing>>,
}

/// The subfolders of a folder, as they were read.
struct Listing {
    folder: PathBuf,
    list: glib::WeakRef<gtk::DirectoryList>,
    filter: glib::WeakRef<gtk::CustomFilter>,
    /// Those that the app has deleted since, by their names.
    gone: Rc<RefCell<HashSet<PathBuf>>>,
}

impl Locations {
    pub(super) fn new(places: Places) -> Rc<Self> {
        let volumes = Rc::default();
        Rc::new(Self {
            places,
            rows: gio::ListStore::new::<glib::BoxedAnyObject>(),
            drives: RefCell::default(),
            loaded: Cell::new(false),
            monitor: RefCell::default(),
            opener: RefCell::new(open::volumes(&volumes)),
            volumes,
            progress: RefCell::default(),
            attempts: Cell::default(),
            progressed: RefCell::default(),
            replaced: RefCell::default(),
            list: glib::WeakRef::new(),
            listings: RefCell::default(),
        })
    }

    /// Whether a folder is one of the places right under **This device**.
    pub(super) fn is_place(&self, folder: &Path) -> bool {
        let drives = self.drives.borrow();
        let mut drives = drives.iter().filter_map(|drive| drive.folder.as_deref());
        self.places.fixed().any(|(_, place, _)| place == folder)
            || drives.any(|drive| drive == folder)
    }

    #[cfg(test)]
    pub(super) fn stop_following(&self) {
        let listings = self.listings.borrow();
        let lists = listings.iter().filter_map(|listing| listing.list.upgrade());
        lists.for_each(|list| list.set_monitored(false));
    }

    /// Leave out folders that are `gone`, where the rows do not follow changes on disk.
    pub(super) fn forget(&self, gone: impl Fn(&Path) -> bool) {
        for listing in &*self.listings.borrow() {
            let (Some(list), Some(filter)) = (listing.list.upgrade(), listing.filter.upgrade())
            else {
                continue;
            };
            if list.is_monitored() {
                continue;
            }
            let names = list
                .iter::<gio::FileInfo>()
                .flatten()
                .map(|info| info.name());
            let names = names.filter(|name| gone(&listing.folder.join(name)));
            listing.gone.borrow_mut().extend(names);
            filter.changed(gtk::FilterChange::MoreStrict);
        }
    }

    /// Find the rows in this tree from now on, and the window for questions about a drive.
    pub(super) fn set_list(&self, list: &gtk::ListView) {
        self.list.set(Some(list));
    }

    /// The rows under **This device** or under one of its folders.
    pub(super) fn children(self: &Rc<Self>, target: &Target) -> Option<gio::ListModel> {
        match target {
            Target::Locations => Some(self.rows.clone().upcast()),
            Target::Place(folder) => Some(self.subfolders(folder, *folder == self.places.home)),
            Target::Drive(number) => Some(self.unopened(*number)),
            _ => None,
        }
    }

    /// List the places, the first time **This device** is expanded. Until then nothing is asked of
    /// the desktop or the disk.
    pub(super) fn load(self: &Rc<Self>) {
        if self.loaded.replace(true) {
            return;
        }
        let places = &self.places;
        for (name, path, icon) in self.places.fixed() {
            self.rows
                .append(&glib::BoxedAnyObject::new(place(name, path, icon)));
        }
        if let Some(drives) = &places.drives {
            self.set_drives(drives.clone());
            return;
        }
        // The first question to the desktop starts its services, which can take a noticeable
        // part of a second and only works on this thread. At a low priority it also waits for
        // the rows above to be drawn.
        let this = Rc::downgrade(self);
        glib::timeout_add_local_full(DRIVES_DELAY, glib::Priority::LOW, move || {
            if let Some(this) = this.upgrade() {
                this.follow_drives();
            }
            glib::ControlFlow::Break
        });
    }

    /// The subfolders of `folder` as rows, in natural order. Links to folders count as folders.
    /// The `home` folder leaves hidden ones out, and shows the names that Windows gives them.
    ///
    /// The folder is read off the main thread, and only if the rows are still wanted a moment
    /// later: the tree also asks for them to learn whether a row can be expanded, and drops them at
    /// once. The rows follow changes on disk where [`can_follow`] allows it.
    fn subfolders(&self, folder: &Path, home: bool) -> gio::ListModel {
        let attributes = format!("standard::name,standard::type,{HIDDEN},{SYSTEM}");
        let list = gtk::DirectoryList::new(Some(&attributes), gio::File::NONE);
        let weak = list.downgrade();
        let file = gio::File::for_path(folder);
        let kept = Rc::<RefCell<HashSet<_>>>::default();
        let found = Rc::clone(&kept);
        let names = Rc::<RefCell<HashMap<_, _>>>::default();
        let asked = Rc::clone(&names);
        soon(move || {
            if weak.upgrade().is_none() {
                return;
            }
            glib::spawn_future_local(async move {
                // Following starts on the main thread, which a network drive that has stopped answering
                // would block. Such a drive would not report what other computers change either.
                let follow = can_follow(&file).await;
                if follow {
                    found.replace(own_links(&file).await);
                    if home {
                        asked.replace(other_names(&file).await);
                    }
                }
                if let Some(list) = weak.upgrade() {
                    list.set_monitored(follow);
                    list.set_file(Some(&file));
                }
            });
        });
        let info = |item: &glib::Object| {
            let info = item.downcast_ref::<gio::FileInfo>();
            info.expect("a directory list has file infos").clone()
        };
        let gone = Rc::<RefCell<HashSet<_>>>::default();
        let passed = Rc::clone(&gone);
        let filter = gtk::CustomFilter::new(move |item| {
            let info = info(item);
            info.file_type() == gio::FileType::Directory
                && !is_hidden(&info, home)
                && !kept.borrow().contains(&info.name())
                && !passed.borrow().contains(&info.name())
        });
        let mut listings = self.listings.borrow_mut();
        listings.retain(|listing| listing.list.upgrade().is_some());
        listings.push(Listing {
            folder: folder.to_owned(),
            list: list.downgrade(),
            filter: filter.downgrade(),
            gone,
        });
        let shown = Rc::clone(&names);
        let sorter = gtk::CustomSorter::new(move |a, b| {
            let [a, b] = [a, b].map(|item| info(item).name());
            let names = shown.borrow();
            natural::compare(&shown_name(&names, &a), &shown_name(&names, &b)).into()
        });
        let folders = gtk::FilterListModel::new(Some(list), Some(filter));
        let ordered = gtk::SortListModel::new(Some(folders), Some(sorter));
        // `gtk::MapListModel` would do this, but puts new rows in the wrong place before GTK 4.14.6.
        let rows = gio::ListStore::new::<glib::BoxedAnyObject>();
        let folder = folder.to_owned();
        ordered.connect_items_changed(glib::clone!(
            #[weak]
            rows,
            move |ordered, position, removed, added| {
                let names = names.borrow();
                let added: Vec<_> = (position..position + added)
                    .filter_map(|position| ordered.item(position))
                    .map(|item| {
                        let name = info(&item).name();
                        let shown = shown_name(&names, &name);
                        glib::BoxedAnyObject::new(place(&shown, &folder.join(&name), Icon::Folder))
                    })
                    .collect();
                rows.splice(position, removed, &added);
            }
        ));
        // The rows keep the models they come from.
        rows.add_weak_ref_notify_local(move || drop(ordered));
        rows.upcast()
    }

    /// Show these drives after the fixed places. Rows of drives that remain stay as they are, so
    /// that they keep their expanded folders. A drive that was mounted or unmounted keeps its
    /// place in a new row.
    pub(super) fn set_drives(&self, drives: Vec<Drive>) {
        if !self.loaded.get() {
            return;
        }
        let fixed: Vec<_> = self.places.fixed().map(|(_, folder, _)| folder).collect();
        let mut wanted: Vec<Drive> = Vec::new();
        for drive in drives {
            let same = |other: &Drive| match &drive.folder {
                Some(_) => other.folder == drive.folder,
                None => other.number == drive.number,
            };
            let shown = |folder| fixed.contains(&folder);
            if !drive.folder.as_ref().is_some_and(shown) && !wanted.iter().any(same) {
                wanted.push(drive);
            }
        }
        let fixed = fixed.len();
        let mut index = 0;
        loop {
            let Some(shown) = self.drives.borrow().get(index).cloned() else {
                break;
            };
            let same = |drive: &Drive| drive.number.is_some() && drive.number == shown.number;
            let kept = wanted.iter().position(|drive| *drive == shown);
            let kept = kept.or_else(|| wanted.iter().position(same));
            let row = u32::try_from(fixed + index).expect("row count fits u32");
            let Some(kept) = kept else {
                self.drives.borrow_mut().remove(index);
                if let Some(number) = shown.number {
                    self.progress.borrow_mut().remove(&number);
                }
                self.rows.remove(row);
                continue;
            };
            let drive = wanted.remove(kept);
            if drive != shown {
                self.drives.borrow_mut()[index] = drive.clone();
                self.replace(row, &shown, &drive);
            }
            index += 1;
        }
        for drive in wanted {
            if let Some(node) = drive.node() {
                self.drives.borrow_mut().push(drive);
                self.rows.append(&glib::BoxedAnyObject::new(node));
            }
        }
    }

    /// Give a drive that has changed another row. A drive that was opened stays chosen and
    /// expanded, while one that was unmounted has gone as far as the tree is concerned.
    fn replace(&self, row: u32, old: &Drive, new: &Drive) {
        let Some(node) = new.node() else {
            return;
        };
        let opened = old.folder.is_none() && new.folder.is_some();
        let mut expanded = false;
        if let Some(number) = old.number.filter(|_| opened) {
            self.progress.borrow_mut().remove(&number);
            let row = self.row(&Target::Drive(number));
            expanded = row.is_some_and(|row| row.is_expanded());
            let targets = (Target::Drive(number), node.target.clone());
            self.replaced.replace(Some(targets));
        }
        let target = node.target.clone();
        self.rows.splice(row, 1, &[glib::BoxedAnyObject::new(node)]);
        self.replaced.take();
        if expanded && let Some(row) = self.row(&target) {
            row.set_expanded(true);
        }
    }

    /// Whether a chosen row for `old` has just been replaced by one for `new`, which shows the
    /// same drive.
    pub(super) fn has_replaced(&self, old: &Target, new: &Target) -> bool {
        let replaced = self.replaced.borrow();
        replaced
            .as_ref()
            .is_some_and(|known| (&known.0, &known.1) == (old, new))
    }

    fn selection(&self) -> Option<gtk::SingleSelection> {
        self.list.upgrade()?.model().and_downcast()
    }

    /// The row directly under **This device** for this item, if it is in view.
    fn row(&self, target: &Target) -> Option<gtk::TreeListRow> {
        let selection = self.selection()?;
        (0..selection.n_items())
            .filter_map(|index| selection.item(index).and_downcast::<gtk::TreeListRow>())
            .find(|row| row.depth() == 1 && super::row_target(row).as_ref() == Some(target))
    }

    /// The row that is chosen, if it is for a drive that is not mounted.
    fn chosen(&self) -> Option<u32> {
        match selection_target(&self.selection()?) {
            Some(Target::Drive(number)) => Some(number),
            _ => None,
        }
    }
}

/// The name to show for a folder, which is among `names` if it is not the one on the disk.
fn shown_name<'a>(names: &'a HashMap<PathBuf, String>, name: &'a Path) -> Cow<'a, str> {
    match names.get(name) {
        Some(other) => other.into(),
        None => name.to_string_lossy(),
    }
}

fn place(name: &str, path: &Path, icon: Icon) -> Node {
    Node {
        target: Target::Place(path.to_owned()),
        icon: Some(icon),
        name: printable(name),
        tooltip: printable(&path.to_string_lossy()),
        first: false,
        leaf: false,
    }
}

/// Whether a folder is left out: one that Windows keeps for itself always, and any other hidden one
/// if they are to be. The attributes of a link are those of the folder that it leads to, so
/// [`own_links`] has the links that Windows keeps for itself.
fn is_hidden(info: &gio::FileInfo, hide: bool) -> bool {
    let has = |attribute| cfg!(windows) && info.boolean(attribute);
    let dot = || info.name().as_os_str().as_encoded_bytes().starts_with(b".");
    has(HIDDEN) && has(SYSTEM) || hide && (has(HIDDEN) || dot())
}
