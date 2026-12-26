//! List a folder that is not in the index: its audio files and their tags as they are on disk
//! now. Nothing is stored.

use std::{
    convert::Infallible,
    io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use super::{Content, refresh::read_batches};
use crate::folder;

/// Folders at the top of the file system that hold no user files. A scan from the top with
/// subfolders passes them by. Chosen themselves, they are listed like any folder.
pub const SYSTEM_FOLDERS: [&str; 3] = ["proc", "sys", "dev"];

/// Progress from listing a folder with [`list_folder`] or reading files with [`read_listed`].
#[derive(Debug)]
pub enum LiveEvent {
    /// The scan has ended and the reads begin.
    Found {
        /// The audio files, relative to the folder, in natural path order. The reads refer to
        /// them by their position here.
        files: Vec<PathBuf>,
        /// Subfolders and entries that could not be listed, relative to the folder.
        unlisted: Vec<(PathBuf, io::Error)>,
    },
    /// The folder has this many audio files, more than the limit. None is read.
    TooMany(usize),
    /// These files have been read: each with its position, or the number it was given.
    Read(Vec<(usize, Content)>),
    /// The folder could not be read, for this reason.
    Failed(String),
    /// Everything has been read.
    Finished,
}

/// List the audio files in `folder`, and in its subfolders when `subfolders` is true, then read
/// them all, reporting through `emit`. Files are found as [`folder::scan`] finds them.
///
/// `top` is the top of the file system, if the system has one. A scan of it passes by its
/// [`SYSTEM_FOLDERS`]. A folder with more than `limit` files is reported as [`LiveEvent::TooMany`].
///
/// To cancel, set the stop flag or return false from `emit`. Both the scan and the reads stop,
/// after the folder or the files being read. A cancelled run has no [`LiveEvent::Finished`].
pub fn list_folder(
    folder: &Path,
    subfolders: bool,
    top: Option<&Path>,
    limit: usize,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(LiveEvent) -> bool,
) {
    let skip: Vec<&Path> = if top == Some(folder) {
        SYSTEM_FOLDERS.iter().map(Path::new).collect()
    } else {
        Vec::new()
    };
    let mut scan = match folder::scan_until(folder, subfolders, &skip, |_| false, stop) {
        Ok(Some(scan)) => scan,
        Ok(None) => return,
        Err(error) => {
            emit(LiveEvent::Failed(error.to_string()));
            return;
        }
    };
    if stop.load(Ordering::Relaxed) {
        return;
    }
    if scan.files.len() > limit {
        emit(LiveEvent::TooMany(scan.files.len()));
        return;
    }
    scan.sort();
    let reads = (0..)
        .zip(&scan.files)
        .map(|(position, path)| (position, folder.join(path)))
        .collect();
    let found = LiveEvent::Found {
        files: scan.files,
        unlisted: scan.errors,
    };
    if emit(found) {
        read_listed(reads, threads, stop, emit);
    }
}

/// Read files, each given with a number that its result carries, such as its position in a
/// listing. A file that has gone since is reported as unreadable.
///
/// Reports [`LiveEvent::Read`] batches, then [`LiveEvent::Finished`]. Cancelling works as in
/// [`list_folder`].
pub fn read_listed(
    files: Vec<(usize, PathBuf)>,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(LiveEvent) -> bool,
) {
    let reads = files.into_iter().map(|(number, path)| (path, number));
    let done = read_batches(reads.collect(), threads, stop, |batch| {
        Ok::<_, Infallible>(emit(LiveEvent::Read(batch)))
    });
    if matches!(done, Ok(true)) {
        emit(LiveEvent::Finished);
    }
}
