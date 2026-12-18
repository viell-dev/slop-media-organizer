//! Finding audio files under a folder.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use crate::natural::Natural;

/// File name extensions, in lower case, of the formats the tag layer reads.
pub const EXTENSIONS: &[&str] = &[
    "aif", "aifc", "aiff", "ape", "flac", "m4a", "mp3", "oga", "ogg", "opus", "wav", "wv",
];

/// The audio files found under a folder.
#[derive(Debug, Default)]
pub struct Scan {
    /// Audio files relative to the scanned folder, in natural path order.
    pub files: Vec<PathBuf>,
    /// Folders and entries that could not be read, relative to the scanned folder.
    pub errors: Vec<(PathBuf, io::Error)>,
}

/// List the audio files in a folder, and in its subfolders when `subfolders` is true.
///
/// Files are recognized by their extension, in any case. `AppleDouble` files and trash
/// folders are skipped. Symbolic links to files are listed, but links to folders are not
/// followed, which keeps the scan finite. Unreadable subfolders and entries are reported in
/// [`Scan::errors`] while the scan continues.
///
/// # Errors
///
/// Returns an error if the folder itself cannot be read.
pub fn scan(root: &Path, subfolders: bool) -> io::Result<Scan> {
    let mut found = Scan::default();
    let mut pending = vec![PathBuf::new()];
    while let Some(folder) = pending.pop() {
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
            let bytes = name.as_encoded_bytes();
            let audio = !bytes.starts_with(b"._") && is_audio(&name);
            let trash = bytes == b".Trash" || bytes.starts_with(b".Trash-");
            let path = folder.join(&name);
            let kind = match entry.file_type() {
                // Links to folders are never followed, so only links named like audio files
                // need resolving.
                Ok(kind) if kind.is_symlink() && !audio => Ok(Kind::Other),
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
            match kind {
                Ok(Kind::Folder) if subfolders && !trash => pending.push(path),
                Ok(Kind::File) if audio => found.files.push(path),
                Ok(_) => {}
                Err(error) => found.errors.push((path, error)),
            }
        }
    }
    found.files.sort_by_cached_key(|path| path_key(path));
    found.errors.sort_by_cached_key(|(path, _)| path_key(path));
    Ok(found)
}

enum Kind {
    File,
    Folder,
    Other,
}

fn is_audio(name: &OsStr) -> bool {
    Path::new(name)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

/// Return a key that sorts paths folder by folder in natural order.
pub(crate) fn path_key(path: &Path) -> Vec<Natural<String>> {
    path.iter()
        .map(|name| Natural(name.to_string_lossy().into_owned()))
        .collect()
}
