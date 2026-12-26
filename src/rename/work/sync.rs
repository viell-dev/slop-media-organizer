//! Having what was done to files survive a power cut.

use std::{
    collections::HashSet,
    fs::File,
    io::{self, ErrorKind},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use super::{super::parent, journal::Record, point};

/// The most folders that are written to their drives one by one. For more of them, it is faster to
/// have the drives write everything.
const FEW: usize = 16;

/// Have the names of all files of a rename survive a power cut, so that the notes never say more
/// than has happened.
pub(super) fn sync(record: &Record) -> Result<(), (PathBuf, io::Error)> {
    point("sync");
    let renames = record.renames.iter();
    let renames = renames.flat_map(|rename| [&rename.from, &rename.to]);
    let others = [&record.temps, &record.folders, &record.emptied];
    let all = renames.chain(others.into_iter().flatten());
    let folders: HashSet<_> = all.map(|path| parent(path)).collect();
    let few = folders.len() <= FEW;
    let mut drives = HashSet::new();
    for folder in folders {
        write(folder, few, &mut drives).map_err(|error| (folder.to_owned(), error))?;
    }
    Ok(())
}

/// Write a folder to its drive, or with `few` unset everything on a drive that is new.
fn write(folder: &Path, few: bool, drives: &mut HashSet<u64>) -> io::Result<()> {
    let written = File::open(folder).and_then(|folder| {
        if few {
            folder.sync_all()?;
        } else if drives.insert(folder.metadata()?.dev()) {
            rustix::fs::syncfs(&folder)?;
        }
        Ok(())
    });
    match written {
        // Not every drive can do this for folders, and some folders are gone by now.
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::InvalidInput | ErrorKind::Unsupported | ErrorKind::NotFound
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}
