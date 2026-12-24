//! The **This device** part of the navigation tree: the home folder, the file system and the drives,
//! each with its subfolders.
//!
//! Nothing is read until a row is expanded. Subfolders are then listed off the main thread and
//! follow changes on disk.
//!
//! A drive that is not mounted has a row too. Choosing or expanding the row mounts the drive, and
//! a row for its folder takes the place of the row once the desktop announces the mount.

mod open;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::natural;

use self::open::{Opener, Progress};
use super::{Node, Target, printable, selection_target};

/// The name of the row.
pub(super) const NAME: &str = "This device";

/// How long the fixed places have to appear before the desktop is asked for its drives.
const DRIVES_DELAY: Duration = Duration::from_millis(50);

/// The file system attribute that tells network drives from local ones.
const REMOTE: &str = "filesystem::remote";

/// The places **This device** lists.
#[derive(Clone, Debug)]
pub(in crate::ui) struct Places {
    /// The home folder.
    pub(in crate::ui) home: PathBuf,
    /// The top of the file system.
    pub(in crate::ui) file_system: PathBuf,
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
    /// Where it is mounted, if it is.
    pub(super) folder: Option<PathBuf>,
}

impl Drive {
    fn node(&self) -> Option<Node> {
        Some(match (&self.folder, self.number) {
            (Some(folder), _) => place(&self.name, folder),
            (None, Some(number)) => Node {
                target: Target::Drive(number),
                name: printable(&self.name),
                tooltip: "Not mounted. Choose it to open it.".to_owned(),
                leaf: false,
                link: false,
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
            file_system: "/".into(),
            drives: None,
        }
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
    monitor: RefCell<Option<gio::VolumeMonitor>>,
    /// The drives the desktop has listed so far. Their numbers are their places here.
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
        })
    }

    /// Find the rows in this tree from now on, and the window for questions about a drive.
    pub(super) fn set_list(&self, list: &gtk::ListView) {
        self.list.set(Some(list));
    }

    /// The rows under **This device** or under one of its folders.
    pub(super) fn children(self: &Rc<Self>, target: &Target) -> Option<gio::ListModel> {
        match target {
            Target::Locations => Some(self.rows.clone().upcast()),
            Target::Place(folder) => Some(subfolders(folder, *folder == self.places.home)),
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
        for (name, path) in [("Home", &places.home), ("File System", &places.file_system)] {
            self.rows
                .append(&glib::BoxedAnyObject::new(place(name, path)));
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

    /// Show the desktop's drives and follow them as they come, go, and are mounted and unmounted.
    fn follow_drives(self: &Rc<Self>) {
        let monitor = gio::VolumeMonitor::get();
        let mount_changed = {
            let weak = Rc::downgrade(self);
            move |_: &gio::VolumeMonitor, _: &gio::Mount| {
                if let Some(this) = weak.upgrade() {
                    this.update_drives();
                }
            }
        };
        let volume_changed = {
            let weak = Rc::downgrade(self);
            move |_: &gio::VolumeMonitor, _: &gio::Volume| {
                if let Some(this) = weak.upgrade() {
                    this.update_drives();
                }
            }
        };
        monitor.connect_mount_added(mount_changed.clone());
        monitor.connect_mount_removed(mount_changed.clone());
        monitor.connect_mount_changed(mount_changed);
        monitor.connect_volume_added(volume_changed.clone());
        monitor.connect_volume_removed(volume_changed.clone());
        monitor.connect_volume_changed(volume_changed);
        self.monitor.replace(Some(monitor));
        self.update_drives();
    }

    /// Show the drives the desktop has now, if it is followed.
    fn update_drives(&self) {
        let monitor = self.monitor.borrow().clone();
        if let Some(monitor) = monitor {
            self.set_drives(self.listed(&monitor));
        }
    }

    /// The desktop's drives by the names it gives them: the mounted ones that have a local path,
    /// then those that can be mounted.
    fn listed(&self, monitor: &gio::VolumeMonitor) -> Vec<Drive> {
        let number = |volume: &gio::Volume| {
            let mut volumes = self.volumes.borrow_mut();
            let known = volumes.iter().position(|known| known == volume);
            let index = known.unwrap_or_else(|| {
                volumes.push(volume.clone());
                volumes.len() - 1
            });
            u32::try_from(index).expect("fewer drives than that")
        };
        let mounts = monitor.mounts().into_iter();
        let mounted = mounts
            .filter(|mount| !mount.is_shadowed())
            .filter_map(|mount| {
                Some(Drive {
                    number: mount.volume().as_ref().map(number),
                    name: mount.name().into(),
                    folder: Some(mount.root().path()?),
                })
            });
        let volumes = monitor.volumes().into_iter();
        let others = volumes
            .filter(|volume| match volume.get_mount() {
                Some(mount) => mount.root().path().is_none(),
                None => volume.can_mount(),
            })
            .map(|volume| Drive {
                number: Some(number(&volume)),
                name: volume.name().into(),
                folder: None,
            });
        mounted.chain(others).collect()
    }

    /// Show these drives after the fixed places. Rows of drives that remain stay as they are, so
    /// that they keep their expanded folders. A drive that was mounted or unmounted keeps its
    /// place in a new row.
    pub(super) fn set_drives(&self, drives: Vec<Drive>) {
        if !self.loaded.get() {
            return;
        }
        let fixed = [&self.places.home, &self.places.file_system];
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

fn place(name: &str, path: &Path) -> Node {
    Node {
        target: Target::Place(path.to_owned()),
        name: printable(name),
        tooltip: printable(&path.to_string_lossy()),
        leaf: false,
        link: false,
    }
}

/// Whether changes to folders on a drive can be followed, given its [`REMOTE`] attribute.
/// Following starts on the main thread, which a network drive that has stopped answering would
/// block. Such a drive would not report what other computers change either.
fn can_follow(drive: &gio::FileInfo) -> bool {
    drive.has_attribute(REMOTE) && !drive.boolean(REMOTE)
}

/// The subfolders of `folder` as rows, in natural order. Links to folders count as folders.
/// Names starting with a dot are left out when `hide_dots` is set.
///
/// The folder is read off the main thread, and only if the rows are still wanted a moment
/// later: the tree also asks for them to learn whether a row can be expanded, and drops them at
/// once. The rows follow changes on disk where [`can_follow`] allows it.
fn subfolders(folder: &Path, hide_dots: bool) -> gio::ListModel {
    let attributes = "standard::name,standard::type,standard::is-symlink";
    let list = gtk::DirectoryList::new(Some(attributes), gio::File::NONE);
    let weak = list.downgrade();
    let file = gio::File::for_path(folder);
    glib::idle_add_local_once(move || {
        if weak.upgrade().is_none() {
            return;
        }
        glib::spawn_future_local(async move {
            let drive = file.query_filesystem_info_future(REMOTE, glib::Priority::DEFAULT);
            let follow = drive.await.is_ok_and(|drive| can_follow(&drive));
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
    let filter = gtk::CustomFilter::new(move |item| {
        let info = info(item);
        let name = info.name();
        let hidden = hide_dots && name.as_os_str().as_encoded_bytes().starts_with(b".");
        info.file_type() == gio::FileType::Directory && !hidden
    });
    let sorter = gtk::CustomSorter::new(move |a, b| {
        let [a, b] = [a, b].map(|item| info(item).name());
        natural::compare(&a.to_string_lossy(), &b.to_string_lossy()).into()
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
            let added: Vec<_> = (position..position + added)
                .filter_map(|position| ordered.item(position))
                .map(|item| {
                    let info = info(&item);
                    let name = info.name();
                    let row = place(&name.to_string_lossy(), &folder.join(&name));
                    glib::BoxedAnyObject::new(Node {
                        link: info.is_symlink(),
                        ..row
                    })
                })
                .collect();
            rows.splice(position, removed, &added);
        }
    ));
    // The rows keep the models they come from.
    rows.add_weak_ref_notify_local(move || drop(ordered));
    rows.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drives_known_to_be_local_are_followed() {
        let drive = gio::FileInfo::new();
        assert!(!can_follow(&drive), "not known");
        drive.set_attribute_boolean(REMOTE, true);
        assert!(!can_follow(&drive));
        drive.set_attribute_boolean(REMOTE, false);
        assert!(can_follow(&drive));
    }
}
