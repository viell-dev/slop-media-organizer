//! Finding songs and videos under a folder.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{
    natural::Natural,
    paths,
    tags::{Container, can_be_code, is_stream},
};

/// File name extensions, in lower case, of songs. Those of videos are in [`Container`]. An `.mp4`
/// file can be either.
pub const EXTENSIONS: &[&str] = &[
    "aif", "aifc", "aiff", "ape", "flac", "m4a", "m4b", "mp2", "mp3", "mp4", "oga", "ogg", "opus",
    "wav", "wv",
];

/// The songs and videos found under a folder.
#[derive(Debug, Default)]
pub struct Scan {
    /// The files relative to the scanned folder.
    pub files: Vec<PathBuf>,
    /// Folders and entries that could not be read, relative to the scanned folder.
    pub errors: Vec<(PathBuf, io::Error)>,
}

impl Scan {
    /// Put the files in natural order of their folders and then of their names, and the errors in
    /// that of their paths.
    pub fn sort(&mut self) {
        self.files.sort_by_cached_key(|path| file_key(path));
        self.errors.sort_by_cached_key(|(path, _)| path_key(path));
    }
}

/// List the songs and videos in a folder, and in its subfolders when `subfolders` is true, by their
/// folder and then by their name.
///
/// Files are recognized by their extension, in any case. `.ts` is also one for source code, so what
/// such a file has decides. `AppleDouble` files, trash folders, the folder that Windows keeps for
/// itself on each drive and the streams of a Blu-ray disc are skipped. Symbolic links to files are
/// listed, but links to folders are not followed, which keeps the scan finite. Unreadable subfolders
/// and entries are reported in [`Scan::errors`] while the scan continues.
///
/// # Errors
///
/// Returns an error if the folder itself cannot be read.
pub fn scan(root: &Path, subfolders: bool) -> io::Result<Scan> {
    // Nothing cancels this scan, so it always has a result.
    let mut scan = walk(root, subfolders, &[], |_| false, || false)?.unwrap_or_default();
    scan.sort();
    Ok(scan)
}

/// List files as [`scan`] does but in no particular order, until `stop` is set. A cancelled
/// scan returns `None`, after the folder it was reading.
///
/// The subfolders in `skip`, given relative to `root`, are not entered. A scan of a whole file
/// system uses it to pass by places that hold no user files. Of a file with a name that tells too
/// little, `known` is asked whether it was looked at before and has not changed since. That saves
/// opening it.
///
/// # Errors
///
/// Returns an error if the folder itself cannot be read.
pub fn scan_until(
    root: &Path,
    subfolders: bool,
    skip: &[&Path],
    known: impl Fn(&Path) -> bool,
    stop: &AtomicBool,
) -> io::Result<Option<Scan>> {
    walk(root, subfolders, skip, known, || {
        stop.load(Ordering::Relaxed)
    })
}

/// Scan until `stopped`, which is asked before each folder is read, says so.
pub(super) fn walk(
    root: &Path,
    subfolders: bool,
    skip: &[&Path],
    known: impl Fn(&Path) -> bool,
    mut stopped: impl FnMut() -> bool,
) -> io::Result<Option<Scan>> {
    let mut found = Scan::default();
    let mut pending = vec![PathBuf::new()];
    while let Some(folder) = pending.pop() {
        if stopped() {
            return Ok(None);
        }
        let entries = match fs::read_dir(root.join(&folder)) {
            Ok(entries) => entries,
            Err(error) if folder.as_os_str().is_empty() => return Err(error),
            Err(error) => {
                found.errors.push((folder, error));
                continue;
            }
        };
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    found.errors.push((folder.clone(), error));
                    continue;
                }
            };
            let name = entry.file_name();
            let media = is_media_name(&name);
            let left_out = is_trash(&name) || name == "BDMV";
            let path = folder.join(&name);
            let kind = match entry.file_type() {
                // Links to folders are never followed, so only links named like songs or
                // videos need resolving.
                Ok(kind) if kind.is_symlink() && !media => Ok(Kind::Other),
                // A link counts as what it points to, if that is a file.
                Ok(kind) if kind.is_symlink() => fs::metadata(entry.path()).map(|target| {
                    if target.is_file() {
                        Kind::File
                    } else {
                        Kind::Other
                    }
                }),
                Ok(kind) if kind.is_dir() => Ok(Kind::Folder),
                Ok(kind) if kind.is_file() => Ok(Kind::File),
                Ok(_) => Ok(Kind::Other),
                Err(error) => Err(error),
            };
            let wanted = match kind {
                Ok(Kind::Folder) => subfolders && !left_out && !skip.contains(&path.as_path()),
                Ok(Kind::File) => media,
                Ok(Kind::Other) => false,
                Err(_) => true,
            };
            if !wanted {
                continue;
            }
            match kind.and_then(|kind| paths::check(&path).map(|()| kind)) {
                Ok(Kind::Folder) => pending.push(path),
                Ok(_) if !can_be_code(&path) || known(&path) => found.files.push(path),
                Ok(_) => match is_stream(&root.join(&path)) {
                    Ok(true) => found.files.push(path),
                    Ok(false) => {}
                    Err(error) => found.errors.push((path, error)),
                },
                Err(error) => found.errors.push((path, error)),
            }
        }
    }
    Ok(Some(found))
}

enum Kind {
    File,
    Folder,
    Other,
}

/// Whether a file is named like a song or a video.
fn is_media_name(name: &OsStr) -> bool {
    let song = |known: &&str| has_extension(name, known);
    !name.as_encoded_bytes().starts_with(b"._")
        && (EXTENSIONS.iter().any(song) || Container::named(Path::new(name)).is_some())
}

/// Whether a scan lists a file. One that cannot be looked at counts, as it can be one of the library.
pub(crate) fn is_media(path: &Path) -> bool {
    path.file_name().is_some_and(is_media_name)
        && (!can_be_code(path) || is_stream(path).unwrap_or(true))
}

/// Whether a folder has this name because a system keeps deleted files or its own data there.
pub(crate) fn is_trash(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    let windows = ["$RECYCLE.BIN", "System Volume Information"];
    bytes == b".Trash"
        || bytes.starts_with(b".Trash-")
        || windows.iter().any(|known| name.eq_ignore_ascii_case(known))
}

fn has_extension(name: &OsStr, extension: &str) -> bool {
    let found = Path::new(name).extension();
    found.is_some_and(|found| found.eq_ignore_ascii_case(extension))
}

/// Return a key that sorts paths folder by folder in natural order.
pub(crate) fn path_key(path: &Path) -> Vec<Natural<String>> {
    path.iter().map(name_key).collect()
}

/// Return a key that sorts files by their folder and then by their name, in natural order. The files
/// of a folder stay together, before those of its subfolders.
pub(crate) fn file_key(path: &Path) -> (Vec<Natural<String>>, Option<Natural<String>>) {
    let folder = path.parent().map_or_else(Vec::new, path_key);
    (folder, path.file_name().map(name_key))
}

fn name_key(name: &OsStr) -> Natural<String> {
    Natural(name.to_string_lossy().into_owned())
}
