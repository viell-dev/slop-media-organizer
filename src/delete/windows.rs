//! What deleting needs of Windows.

use std::{fs, io, os::windows::fs::FileTypeExt, path::Path};

/// Whether something can be moved to the Recycle Bin, which this cannot do yet.
pub(super) fn has_trash(_path: &Path) -> bool {
    false
}

/// Move a file, a folder or a link to the Recycle Bin, or leave it where it is.
pub(super) fn trash(_path: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Delete a symbolic link or a junction, but not what it leads to.
pub(super) fn remove_link(path: &Path) -> io::Result<()> {
    if fs::symlink_metadata(path)?.file_type().is_symlink_dir() {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}
