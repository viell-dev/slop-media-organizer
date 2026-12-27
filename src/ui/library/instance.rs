//! The one window that has the library.

use std::{
    cell::{Cell, RefCell},
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    thread,
    time::Duration,
};

use gtk::{gio, prelude::*};
use media_organizer::PROGRAM;

use super::{Library, Paths, build, updates::AppImage};

/// What versions up to `0.1.0-alpha.26` were called, as a program and on the message bus.
const FORMER: (&str, &str) = (
    "slop-media-organizer",
    "io.github.viell_dev.SlopMediaOrganizer",
);

/// How often, and how long apart, to look whether a copy of the app that is ending has let go.
const TRIES: (u32, Duration) = (20, Duration::from_millis(50));

/// The application's library window. There is at most one, as it owns the library index.
#[derive(Default)]
pub(in crate::ui) struct Instance {
    pub(super) library: RefCell<Weak<Library>>,
    /// Keeps other copies of the app away from the index.
    lock: RefCell<Option<File>>,
    /// Whether the message that another copy has the index is open.
    refusing: Rc<Cell<bool>>,
    next: Next,
}

/// The version that the app is to start again as once it has ended.
type Next = Rc<Cell<Option<AppImage>>>;

impl Instance {
    pub(in crate::ui) fn next(&self) -> Next {
        Rc::clone(&self.next)
    }

    /// Present the library window, building it on first use with these paths, and show `folder` in
    /// it. The folder is added to the library first if no library folder contains it.
    pub(in crate::ui) fn present(
        &self,
        app: &gtk::Application,
        paths: impl FnOnce() -> Paths,
        folder: Option<PathBuf>,
    ) {
        let library = self.library.borrow().upgrade();
        if let Some(library) = library
            && let Some(window) = library.window.upgrade()
        {
            window.present();
            if let Some(folder) = folder {
                library.show_folder(folder);
            }
            return;
        }
        // GTK asks for the window again after it has asked for a folder.
        if self.refusing.get() {
            return;
        }
        // Those versions have no lock on the index.
        if self.lock.borrow().is_none() && former_is_open(app) {
            return self.refuse(app);
        }
        let mut paths = paths();
        if self.lock.borrow().is_none() {
            match lock(&paths.database) {
                Ok(Some(file)) => {
                    self.lock.replace(Some(file));
                }
                Ok(None) => return self.refuse(app),
                // The drive has no locks. The message bus still keeps most copies away.
                Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
                Err(error) => paths.unusable = Some(error.to_string()),
            }
        }
        let (window, library) = build(app, &paths, folder);
        if let Some(updates) = &library.updates {
            let next = self.next();
            updates.connect_restart(move |app_image| next.set(Some(app_image)));
        }
        *self.library.borrow_mut() = Rc::downgrade(&library);
        window.present();
    }

    fn refuse(&self, app: &gtk::Application) {
        let dialog = gtk::AlertDialog::builder()
            .message("The library is open already")
            .detail("Another copy of the app has it open. Close that one first.")
            .build();
        self.refusing.set(true);
        let refusing = Rc::clone(&self.refusing);
        // It has no window that would keep the app running.
        let hold = app.hold();
        dialog.choose(gtk::Window::NONE, gio::Cancellable::NONE, move |_| {
            refusing.set(false);
            drop(hold);
        });
    }
}

/// Take the index for this process alone, for as long as the file is open. Returns `None` if another
/// one has it. The desktop passes a second start on to the window that is there, but only where it
/// has a message bus, and only for one user.
fn lock(database: &Path) -> io::Result<Option<File>> {
    let path = database.with_added_extension("lock");
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut options = File::options();
    let file = options
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    let locked = patiently(|| match file.try_lock() {
        Ok(()) => Some(Ok(())),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Error(error)) => Some(Err(error)),
    });
    Ok(locked.transpose()?.map(|()| file))
}

/// Try something until it works, for as long as a copy of the app can take to end.
fn patiently<T>(attempt: impl Fn() -> Option<T>) -> Option<T> {
    let (tries, wait) = TRIES;
    (0..tries).find_map(|number| {
        if number > 0 {
            thread::sleep(wait);
        }
        attempt()
    })
}

/// Whether a version is open that still has the former name and folders.
fn former_is_open(app: &gtk::Application) -> bool {
    // Without a message bus, those versions could not tell either.
    let Some(bus) = app.dbus_connection() else {
        return false;
    };
    let closed = patiently(|| {
        let owned = bus.call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            Some(&(FORMER.1,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            -1,
            gio::Cancellable::NONE,
        );
        let owned = owned.ok().and_then(|owned| owned.get::<(bool,)>());
        (owned != Some((true,))).then_some(())
    });
    closed.is_none()
}

/// The folder of the app in this one, which has the settings or the data of all apps. If an earlier
/// version had one there under its former name, it is that one, renamed.
pub(super) fn own_folder(parent: &Path) -> PathBuf {
    let own = parent.join(PROGRAM);
    let former = parent.join(FORMER.0);
    // This cannot take the place of a folder that has something in it. The former one can be there
    // as well if an earlier version was started again, which then begins without anything.
    if fs::rename(&former, &own).is_err() && former.is_dir() && !own.exists() {
        // It cannot be renamed, for example because it is a drive of its own.
        return former;
    }
    own
}

#[test]
fn only_one_can_have_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("data/library.sqlite3");
    let first = lock(&database).unwrap();
    assert!(first.is_some());
    assert!(lock(&database).unwrap().is_none());
    drop(first);
    assert!(lock(&database).unwrap().is_some());
    fs::write(dir.path().join("file"), "").unwrap();
    lock(&dir.path().join("file/library.sqlite3")).unwrap_err();
}

#[test]
fn the_folder_of_an_earlier_version_is_taken_over() {
    let dir = tempfile::tempdir().unwrap();
    let [own, former] = [PROGRAM, FORMER.0].map(|name| dir.path().join(name));
    let index = |folder: &Path| fs::read_to_string(folder.join("library.sqlite3")).ok();
    let start = || own_folder(dir.path());
    assert_eq!(start(), own);
    assert!(!own.exists(), "there is nothing to put into it yet");
    fs::create_dir(&former).unwrap();
    fs::write(former.join("library.sqlite3"), "all").unwrap();
    // Something else can have made the new one already.
    fs::create_dir(&own).unwrap();
    assert_eq!(start(), own);
    assert_eq!(index(&own).as_deref(), Some("all"));
    assert!(!former.exists());
    // The earlier version starts again, without a library.
    fs::create_dir(&former).unwrap();
    fs::write(former.join("library.sqlite3"), "none").unwrap();
    assert_eq!(start(), own);
    assert_eq!(index(&own).as_deref(), Some("all"));
    assert_eq!(index(&former).as_deref(), Some("none"));
}

/// Windows has no permission that keeps a folder from being renamed.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_renamed_stays_in_use() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let former = dir.path().join(FORMER.0);
    fs::create_dir(&former).unwrap();
    let allow = |mode| fs::set_permissions(dir.path(), fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    let used = own_folder(dir.path());
    let refused = former.exists();
    allow(0o700);
    // Root can do it all the same.
    assert_eq!(refused, used == former);
}
