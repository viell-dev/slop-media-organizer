//! Where the system mounts drives. On Windows, a drive that is not connected has no folder that could
//! be taken for it, so there is nothing to know.

use std::{
    io,
    path::{Path, PathBuf},
};

/// The folders of drives that are not mounted, of which Windows has none.
pub(crate) fn unmounted() -> Vec<PathBuf> {
    Vec::new()
}

/// Open the folder of a drive that the system mounts as soon as someone does. Return whether the
/// system has such a drive, which Windows does not.
///
/// # Errors
///
/// Never here, but on other systems the folder can fail to open.
pub fn open_automatic(_name: &str, _device: Option<&Path>) -> io::Result<bool> {
    Ok(false)
}
