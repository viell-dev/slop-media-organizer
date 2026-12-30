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
use crate::{mounts::Mounts, stat::Stat, tr};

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
    if let Some(gone) = record.missing(true).next() {
        let reason = io::Error::other(tr!(
            // Translators: A reason in “{path}: {reason}. Nothing was changed.”
            "the drive is not connected"
        ));
        return Err((gone, reason));
    }
    Ok(())
}

impl Record {
    /// Open the folders before asking the kernel. This gives on-demand drives a chance to mount.
    /// An empty folder left behind by a disconnected drive does not suffice.
    pub(super) fn missing(&self, changed_only: bool) -> impl Iterator<Item = PathBuf> {
        let drives = self
            .mounts
            .iter()
            .filter(move |drive| !changed_only || !self.unchanged.contains(drive));
        for drive in drives.clone() {
            let _ = fs::read_dir(&drive.folder);
        }
        let mounts = Mounts::now();
        drives.filter_map(move |drive| {
            if !drive.is_there(&mounts) {
                return Some(drive.folder.clone());
            }
            // Older notes named only the common mount, which stays even with no shares.
            #[cfg(not(windows))]
            if mounts.is_gvfs(&drive.folder) {
                let files = self.files.iter().flat_map(|file| [&file.from, &file.to]);
                let steps = self.renames.iter().flat_map(|step| [&step.from, &step.to]);
                let paths = files.chain(steps);
                let shares = paths.filter_map(|path| crate::mounts::share(&drive.folder, path));
                return shares
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .find(|share| !share.is_dir());
            }
            None
        })
    }
}

/// Write everything on the drive of a folder, unless that has happened.
fn write(folder: &Path, drives: &mut HashSet<u64>) -> io::Result<()> {
    if drives.insert(Stat::at(folder)?.id.0) {
        system::sync(folder)?;
    }
    Ok(())
}
