//! Where the system mounts drives. On Windows, a drive that is not connected has no folder that could
//! be taken for it.

use std::{
    io,
    path::{Path, PathBuf},
};

use crate::stat::Stat;

/// The folders of drives that are not mounted, of which Windows has none.
pub(crate) fn unmounted() -> Vec<PathBuf> {
    Vec::new()
}

/// The drives that are mounted now.
pub(crate) struct Mounts;

#[expect(clippy::unused_self, reason = "other systems have a list of them")]
impl Mounts {
    pub(crate) fn now() -> Self {
        Self
    }

    /// The folder where the drive of a path is mounted: a letter, a network share, or a folder of
    /// another drive.
    pub(crate) fn of(&self, path: &Path) -> PathBuf {
        let mut around = path.ancestors().skip_while(|folder| !folder.exists());
        let nearest = around.next().unwrap_or(path);
        let drive = number(nearest);
        let around = around.take_while(|folder| number(folder) == drive);
        around.last().unwrap_or(nearest).to_owned()
    }

    /// Whether a drive is mounted at this folder.
    pub(crate) fn has(&self, folder: &Path) -> bool {
        folder.exists()
    }
}

/// The drive if `folder` is the root of one. A drive that has a folder on another one is a kind of link
/// there.
///
/// # Errors
///
/// Never here, but other systems have a list that can fail to be read.
#[expect(clippy::unnecessary_wraps, reason = "it can fail on other systems")]
pub(crate) fn mounted_in(folder: &Path) -> io::Result<Option<PathBuf>> {
    let root = folder.parent().is_none();
    Ok(root.then(|| folder.to_owned()))
}

/// Whether a drive has the same [number] each time that it is connected.
pub(crate) const NUMBERED: bool = true;

/// The number of the drive at a folder, which is the same each time that the drive is connected.
/// Windows can give the letter of a drive to another one meanwhile.
pub(crate) fn number(folder: &Path) -> Option<u64> {
    Some(Stat::at(folder).ok()?.id.0)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_of_a_drive_has_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let mounts = Mounts::now();
        let root = mounts.of(&dir);
        assert_eq!(root.parent(), None, "{}", root.display());
        let gone = dir.join("gone").join("Album");
        assert_eq!(mounts.of(&gone), root);
        assert!(mounts.has(&root) && !mounts.has(&gone));
        assert!(number(&root).is_some() && number(&root) == number(&dir));
        assert_eq!(number(&gone), None);
    }
}
