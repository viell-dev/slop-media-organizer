//! Paths as each system has them.
//!
//! On Unix a path is any bytes, and another case makes another path. On Windows it is Unicode, as
//! far as GTK can use it, and has the case that the drive has for it, whichever one it was given in.

#[cfg_attr(windows, path = "paths/windows.rs")]
#[cfg_attr(not(windows), path = "paths/unix.rs")]
mod system;

use std::{
    io,
    path::{Component, Path, PathBuf},
};

/// The absolute path of a file or folder as the library knows it, without resolving links. On
/// Windows, that has the case that the drive has for it.
///
/// # Errors
/// Returns an error if the path is empty or the current folder is unknown, and on Windows if the
/// path is not Unicode, as GTK cannot use such a one.
pub fn absolute(path: &Path) -> io::Result<PathBuf> {
    // Making the path absolute can already take one of its names for another.
    for part in path.components() {
        if let Component::Normal(name) = part {
            check(name.as_ref())?;
        }
    }
    let path: PathBuf = std::path::absolute(path)?.components().collect();
    check(&path)?;
    Ok(system::spelled(&path))
}

/// A path with the case that the drive has for it, where that does not make another path.
pub(crate) fn spelled(path: &Path) -> PathBuf {
    system::spelled(path)
}

/// Make sure that the app can use a path, or a name in a folder.
///
/// # Errors
/// Returns an error with the reason if it cannot.
pub(crate) fn check(path: &Path) -> io::Result<()> {
    system::trouble(path).map_or(Ok(()), |reason| {
        Err(io::Error::new(io::ErrorKind::InvalidFilename, reason))
    })
}

/// Whether `folder` is `path` or a folder that it is in.
pub(crate) fn is_in(path: &Path, folder: &Path) -> bool {
    within(path, folder).is_some()
}

/// The path within `folder`, or `None` if it is not in there.
#[must_use]
pub fn within<'a>(path: &'a Path, folder: &Path) -> Option<&'a Path> {
    system::within(path, folder)
}

/// Whether a path that is written in a file leads to another computer than `folder` is on. Even to
/// look there tells that computer who the user is, which nobody has asked for.
pub(crate) fn leads_away(path: &Path, folder: &Path) -> bool {
    system::leads_away(path, folder)
}

/// Whether a file in `folder` is there by another case than in `path`, its path within the folder.
/// Only Windows finds it nevertheless.
pub(crate) fn has_other_case(folder: &Path, path: &Path) -> bool {
    system::has_other_case(folder, path)
}

/// The bytes that the index keeps of a path.
pub(crate) fn to_bytes(path: &Path) -> &[u8] {
    system::to_bytes(path)
}

/// The path that the index keeps as these bytes, unless it is from another system.
pub(crate) fn from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    system::from_bytes(bytes)
}

/// An absolute path in the form that has no limit to its length. The standard library uses it by
/// itself, but others do not.
#[cfg(windows)]
pub(crate) fn unlimited(path: &Path) -> String {
    system::unlimited(path)
}

/// What libmpv finds the file at an absolute path by.
pub(crate) fn for_player(path: &Path) -> String {
    system::for_player(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_survive_the_index() {
        for path in ["Album/01 Björk – Jóga.flac", "日本/𝄞.flac", "a\nb\\c"] {
            let path = PathBuf::from(path);
            assert_eq!(from_bytes(to_bytes(&path).to_vec()), Some(path));
        }
    }
}
