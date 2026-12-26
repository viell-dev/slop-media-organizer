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

use super::{Library, Paths, build, updates::AppImage};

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

    /// Present the library window, building it on first use, and show `folder` in it. The
    /// folder is added to the library first if no library folder contains it.
    pub(in crate::ui) fn present(
        &self,
        app: &gtk::Application,
        paths: &Paths,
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
        let mut paths = paths.clone();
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
    let (tries, wait) = TRIES;
    for _ in 0..tries {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::WouldBlock) => thread::sleep(wait),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
    Ok(None)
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
