//! The **This PC** part of the navigation tree: the home folder, the file system and the mounted
//! drives, each with its subfolders.
//!
//! Nothing is read until a row is expanded. Subfolders are then listed off the main thread and
//! follow changes on disk.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::natural;

use super::{Node, Target, printable};

/// The name of the row.
pub(super) const NAME: &str = "This PC";

/// How long the fixed places have to appear before the desktop is asked for its drives.
const DRIVES_DELAY: Duration = Duration::from_millis(50);

/// The file system attribute that tells network drives from local ones.
const REMOTE: &str = "filesystem::remote";

/// The places **This PC** lists.
#[derive(Clone, Debug)]
pub(in crate::ui) struct Places {
    /// The home folder.
    pub(in crate::ui) home: PathBuf,
    /// The top of the file system.
    pub(in crate::ui) file_system: PathBuf,
    /// The mounted drives, each with its name, or `None` for those the desktop announces.
    pub(in crate::ui) drives: Option<Vec<(String, PathBuf)>>,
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

/// The rows directly under **This PC**.
pub(super) struct ThisPc {
    places: Places,
    rows: gio::ListStore,
    loaded: Cell<bool>,
    /// The desktop's list of drives, kept while it is followed.
    monitor: RefCell<Option<gio::VolumeMonitor>>,
}

impl ThisPc {
    pub(super) fn new(places: Places) -> Rc<Self> {
        Rc::new(Self {
            places,
            rows: gio::ListStore::new::<glib::BoxedAnyObject>(),
            loaded: Cell::new(false),
            monitor: RefCell::default(),
        })
    }

    /// The row of **This PC** itself.
    pub(super) fn node() -> Node {
        Node {
            target: Target::ThisPc,
            name: NAME.to_owned(),
            tooltip: "Folders on this computer and its drives, outside the library".to_owned(),
            leaf: false,
        }
    }

    /// The rows under **This PC** or under one of its folders.
    pub(super) fn children(&self, target: &Target) -> Option<gio::ListModel> {
        match target {
            Target::ThisPc => Some(self.rows.clone().upcast()),
            Target::Place(folder) => Some(subfolders(folder, *folder == self.places.home)),
            _ => None,
        }
    }

    /// List the places, the first time **This PC** is expanded. Until then nothing is asked of
    /// the desktop or the disk.
    pub(super) fn load(self: &Rc<Self>) {
        if self.loaded.replace(true) {
            return;
        }
        let places = &self.places;
        for (name, path) in [("Home", &places.home), ("File System", &places.file_system)] {
            self.rows.append(&place(name, path));
        }
        if let Some(drives) = &places.drives {
            self.set_drives(drives);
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

    /// Show the desktop's drives and follow them as they are mounted and unmounted.
    fn follow_drives(self: &Rc<Self>) {
        let monitor = gio::VolumeMonitor::get();
        let update = |this: &Rc<Self>| {
            let weak = Rc::downgrade(this);
            move |monitor: &gio::VolumeMonitor, _: &gio::Mount| {
                if let Some(this) = weak.upgrade() {
                    this.set_drives(&mounts(monitor));
                }
            }
        };
        monitor.connect_mount_added(update(self));
        monitor.connect_mount_removed(update(self));
        monitor.connect_mount_changed(update(self));
        self.set_drives(&mounts(&monitor));
        self.monitor.replace(Some(monitor));
    }

    /// Show these drives after the fixed places. Rows of drives that remain stay as they are, so
    /// that they keep their expanded folders.
    pub(super) fn set_drives(&self, drives: &[(String, PathBuf)]) {
        if !self.loaded.get() {
            return;
        }
        let fixed = [&self.places.home, &self.places.file_system];
        let mut wanted: Vec<(String, PathBuf)> = Vec::new();
        for (name, path) in drives {
            if !fixed.contains(&path) && !wanted.iter().any(|(_, other)| other == path) {
                wanted.push((name.clone(), path.clone()));
            }
        }
        let shown = |index| {
            let node = self
                .rows
                .item(index)
                .and_downcast::<glib::BoxedAnyObject>()?;
            let node = node.borrow::<Node>();
            match &node.target {
                Target::Place(path) => Some((node.name.clone(), path.clone())),
                _ => None,
            }
        };
        let mut index = 2;
        while let Some(drive) = shown(index) {
            if let Some(kept) = wanted.iter().position(|known| *known == drive) {
                wanted.remove(kept);
                index += 1;
            } else {
                self.rows.remove(index);
            }
        }
        for (name, path) in wanted {
            self.rows.append(&place(&name, &path));
        }
    }
}

fn place(name: &str, path: &Path) -> glib::BoxedAnyObject {
    glib::BoxedAnyObject::new(Node {
        target: Target::Place(path.to_owned()),
        name: printable(name),
        tooltip: printable(&path.to_string_lossy()),
        leaf: false,
    })
}

/// The mounted drives that have a local path, by the names the desktop gives them.
fn mounts(monitor: &gio::VolumeMonitor) -> Vec<(String, PathBuf)> {
    let mounts = monitor.mounts().into_iter();
    mounts
        .filter(|mount| !mount.is_shadowed())
        .filter_map(|mount| Some((mount.name().to_string(), mount.root().path()?)))
        .collect()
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
    let list = gtk::DirectoryList::new(Some("standard::name,standard::type"), gio::File::NONE);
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
    let name = |item: &glib::Object| {
        let info = item.downcast_ref::<gio::FileInfo>().expect("file info");
        info.name()
    };
    let filter = gtk::CustomFilter::new(move |item| {
        let info = item.downcast_ref::<gio::FileInfo>().expect("file info");
        let hidden = hide_dots && name(item).as_os_str().as_encoded_bytes().starts_with(b".");
        info.file_type() == gio::FileType::Directory && !hidden
    });
    let sorter = gtk::CustomSorter::new(move |a, b| {
        natural::compare(&name(a).to_string_lossy(), &name(b).to_string_lossy()).into()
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
                .map(|item| name(&item))
                .map(|name| place(&name.to_string_lossy(), &folder.join(&name)))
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
