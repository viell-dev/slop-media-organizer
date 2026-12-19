//! Find out why files that a scan did not find are not there.

use std::{
    collections::HashMap,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use super::Presence;
use crate::mounts;

/// Tells files that are gone from files that cannot be reached now, remembering what it learns
/// about their folders.
///
/// Where a drive is not mounted there can be an empty folder, which looks as if its files had
/// been deleted. An empty library folder therefore counts as not reachable, and so does an empty
/// folder in it that the system knows as the place of a drive.
pub(super) struct Absences<'a> {
    /// The library folder.
    root: &'a Path,
    mount_points: Vec<PathBuf>,
    /// What each folder says about a file that is not there, or `None` if the folder is not
    /// there either.
    folders: HashMap<PathBuf, Option<Presence>>,
}

impl<'a> Absences<'a> {
    pub(super) fn new(root: &'a Path) -> Self {
        let drives = mounts::drives().into_iter();
        Self {
            root,
            mount_points: drives.map(|drive| drive.folder).collect(),
            folders: HashMap::new(),
        }
    }

    /// What became of a file that was not found, given its path within the library folder.
    pub(super) fn presence(&mut self, file: &Path) -> Presence {
        // The nearest folder that still exists tells.
        for folder in file.ancestors().skip(1) {
            let known = self.folders.get(folder).copied().unwrap_or_else(|| {
                let found = self.look(folder);
                self.folders.insert(folder.to_owned(), found);
                found
            });
            if let Some(presence) = known {
                return presence;
            }
        }
        Presence::Unreachable
    }

    fn look(&self, folder: &Path) -> Option<Presence> {
        let path = self.root.join(folder);
        let first = match fs::read_dir(&path) {
            Ok(mut entries) => entries.next(),
            Err(error) if is_gone(&error) => return None,
            Err(_) => return Some(Presence::Unreachable),
        };
        let reached = match first {
            Some(entry) => entry.is_ok(),
            None => !folder.as_os_str().is_empty() && !self.awaits_mount(&path),
        };
        Some(if reached {
            Presence::Missing
        } else {
            Presence::Unreachable
        })
    }

    /// Whether a drive is to be mounted at this folder and is not.
    fn awaits_mount(&self, folder: &Path) -> bool {
        let device = |folder: &Path| fs::metadata(folder).map(|stat| stat.dev()).ok();
        fs::canonicalize(folder).is_ok_and(|folder| {
            self.mount_points.contains(&folder)
                && folder.parent().and_then(device) == device(&folder)
        })
    }
}

/// Whether an error says that a path does not exist.
pub(super) fn is_gone(error: &io::Error) -> bool {
    use io::ErrorKind::{NotADirectory, NotFound};
    matches!(error.kind(), NotFound | NotADirectory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_files_are_missing_only_where_their_folder_can_tell() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for folder in ["Album", "Emptied", "Drive/Album", "Elsewhere"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("Album/kept.flac"), b"").unwrap();
        fs::write(root.join("Drive/note"), b"").unwrap();
        let mut absences = Absences::new(&root);
        absences.mount_points = vec![root.join("Elsewhere"), root.join("Drive")];
        let mut presence = |file: &str| absences.presence(Path::new(file));
        assert_eq!(presence("gone.flac"), Presence::Missing);
        assert_eq!(presence("Album/gone.flac"), Presence::Missing);
        assert_eq!(presence("Album/kept.flac/gone.flac"), Presence::Missing);
        assert_eq!(presence("Emptied/gone.flac"), Presence::Missing);
        assert_eq!(presence("Emptied/Deleted/gone.flac"), Presence::Missing);
        // Something in the folder shows that it is not one waiting for its drive.
        assert_eq!(presence("Drive/gone.flac"), Presence::Missing);
        assert_eq!(presence("Elsewhere/gone.flac"), Presence::Unreachable);
        assert_eq!(presence("Elsewhere/Album/gone.flac"), Presence::Unreachable);

        let empty = root.join("Emptied");
        let mut absences = Absences::new(&empty);
        for file in ["gone.flac", "Deleted/gone.flac"] {
            assert_eq!(absences.presence(Path::new(file)), Presence::Unreachable);
        }
        let deleted = root.join("Deleted");
        let mut absences = Absences::new(&deleted);
        assert_eq!(
            absences.presence(Path::new("gone.flac")),
            Presence::Unreachable
        );
    }
}
