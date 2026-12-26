//! Having what was done to files survive a power cut.

use std::{
    collections::HashSet,
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use super::{
    super::{parent, system},
    journal::Record,
    point,
};
use crate::{mounts::Mounts, stat::Stat};

/// Have the names of all files of a rename survive a power cut, so that the notes never say more
/// than has happened.
///
/// This writes everything to their drives. To write only the folders is not enough for FAT, where
/// a file can be empty then, as its size is written to its new folder later.
///
/// Fails if a drive on which something changes is gone. Its files are not there either then, but only
/// until it is back, so the notes are still needed.
pub(super) fn sync(record: &Record) -> Result<(), (PathBuf, io::Error)> {
    point("sync");
    let renames = record.renames.iter();
    let renames = renames.flat_map(|rename| [&rename.from, &rename.to]);
    let others = [&record.temps, &record.folders, &record.emptied];
    let all = renames.chain(others.into_iter().flatten());
    let folders: HashSet<_> = all.map(|path| parent(path)).collect();
    let mut drives = HashSet::new();
    for folder in folders {
        match write(folder, &mut drives) {
            // Some folders are gone by now.
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err((folder.to_owned(), error));
            }
            _ => {}
        }
    }
    let changed = record.mounts.iter();
    let changed = changed.filter(|mount| !record.unchanged.contains(mount));
    let changed: Vec<_> = changed.collect();
    for mount in &changed {
        // The system can have unmounted a drive that was not in use for a while, and mounts it again
        // for this.
        let _ = fs::read_dir(&mount.folder);
    }
    let mounts = Mounts::now();
    if let Some(gone) = changed.into_iter().find(|mount| !mount.is_there(&mounts)) {
        let reason = io::Error::other("the drive is not connected");
        return Err((gone.folder.clone(), reason));
    }
    Ok(())
}

/// Write everything on the drive of a folder, unless that has happened.
fn write(folder: &Path, drives: &mut HashSet<u64>) -> io::Result<()> {
    if drives.insert(Stat::at(folder)?.id.0) {
        system::sync(folder)?;
    }
    Ok(())
}
