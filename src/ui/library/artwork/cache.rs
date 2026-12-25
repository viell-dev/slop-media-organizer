//! Private cover files for desktop clients, removed on replacement or when the player closes.

use std::{
    cell::Cell,
    fs::{self, DirBuilder, File, Permissions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::Path,
};

use gtk::{gdk, prelude::*};
use rustix::fs::{FlockOperation, flock};
use tempfile::{NamedTempFile, TempDir};

use crate::ui::APP_ID;

const SESSION: &str = "session-";

pub(super) struct Cache {
    directory: TempDir,
    next: Cell<u64>,
    // Keep the lock until after the directory is removed.
    _lock: File,
}

impl Cache {
    pub(super) fn new(runtime: &Path) -> io::Result<Self> {
        let root = runtime.join(format!("{APP_ID}-art"));
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&root)?;
        let metadata = root.symlink_metadata()?;
        if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }

        // Serialize cleanup with new sessions acquiring their locks. A crash releases its locks.
        let guard = File::open(&root)?;
        flock(&guard, FlockOperation::LockExclusive)?;
        for entry in fs::read_dir(&root)?.flatten() {
            if entry.file_name().to_string_lossy().starts_with(SESSION)
                && entry.file_type().is_ok_and(|kind| kind.is_dir())
                && File::open(entry.path())
                    .is_ok_and(|dir| flock(dir, FlockOperation::NonBlockingLockExclusive).is_ok())
            {
                let _ = fs::remove_dir_all(entry.path());
            }
        }

        let directory = tempfile::Builder::new()
            .prefix(SESSION)
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in(root)?;
        let lock = File::open(directory.path())?;
        flock(&lock, FlockOperation::LockExclusive)?;
        Ok(Self {
            directory,
            next: Cell::default(),
            _lock: lock,
        })
    }

    pub(super) fn write(&self, texture: &gdk::Texture) -> io::Result<NamedTempFile> {
        // Even a folder cover can be replaced in place. A snapshot gives each picture its own URI.
        let number = self.next.get();
        self.next.set(number + 1);
        let mut file = tempfile::Builder::new()
            .prefix(&format!("cover-{number}-"))
            .suffix(".png")
            .tempfile_in(self.directory.path())?;
        file.write_all(&texture.save_to_png_bytes())?;
        Ok(file)
    }
}

#[test]
fn old_sessions_are_removed_without_touching_live_sessions() {
    let runtime = tempfile::tempdir().unwrap();
    let live = Cache::new(runtime.path()).unwrap();
    let previous = Cache::new(runtime.path()).unwrap();
    let Cache {
        directory,
        _lock: lock,
        ..
    } = previous;
    let abandoned = directory.keep();
    let cover = abandoned.join("cover.png");
    fs::write(&cover, b"old cover").unwrap();
    drop(lock);

    let new = Cache::new(runtime.path()).unwrap();
    assert!(live.directory.path().is_dir());
    assert!(!abandoned.exists());
    let path = new.directory.path().to_owned();
    drop(new);
    assert!(!path.exists());
}
