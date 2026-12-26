//! Having what was done to files survive a power cut.

use std::{
    collections::HashSet,
    fs::File,
    io::{self, ErrorKind},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use super::{super::parent, journal::Record, point};

/// Have the names of all files of a rename survive a power cut, so that the notes never say more
/// than has happened.
///
/// This writes everything to their drives. To write only the folders is not enough for FAT, where
/// a file can be empty then, as its size is written to its new folder later.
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
    Ok(())
}

/// Write everything on the drive of a folder, unless that has happened.
fn write(folder: &Path, drives: &mut HashSet<u64>) -> io::Result<()> {
    let folder = File::open(folder)?;
    if drives.insert(folder.metadata()?.dev()) {
        rustix::fs::syncfs(&folder)?;
    }
    Ok(())
}
