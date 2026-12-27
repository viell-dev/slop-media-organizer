//! Find out why files that a scan did not find are not there.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

use super::{Presence, Stamp};
use crate::mounts;

/// Tells files that are gone from files that cannot be reached now, remembering what it learns
/// about their folders.
///
/// Where a drive is not mounted there can be a folder, which looks as if the drive's files had
/// been deleted. It is usually empty, but programs can leave files of their own in it. Nothing in
/// the place of a drive that the system knows and has not mounted therefore counts as missing,
/// and neither does anything in an empty library folder.
///
/// Windows can also give the letter of a drive to another one. It knows them by numbers, so a file
/// does not count as missing either where its folder is on another drive than the file was.
pub(super) struct Absences<'a> {
    /// The library folder.
    root: &'a Path,
    /// The places of drives that are not mounted, as paths within the library folder. An empty
    /// one is the library folder itself, which can also be in such a place.
    unmounted: Vec<PathBuf>,
    /// What each folder says about a file that is not there, with the number of the folder's drive,
    /// or `None` if the folder is not there either.
    folders: HashMap<PathBuf, Option<(Presence, Option<u64>)>>,
}

impl<'a> Absences<'a> {
    pub(super) fn new(root: &'a Path) -> Self {
        Self::with(root, &mounts::unmounted())
    }

    /// `unmounted` are the folders of drives that are not mounted.
    fn with(root: &'a Path, unmounted: &[PathBuf]) -> Self {
        // If the library folder is gone, its files are not reachable anyway.
        let real = fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
        let within = |folder: &PathBuf| {
            if real.starts_with(folder) {
                return Some(PathBuf::new());
            }
            folder.strip_prefix(&real).ok().map(Path::to_owned)
        };
        Self {
            root,
            unmounted: unmounted.iter().filter_map(within).collect(),
            folders: HashMap::new(),
        }
    }

    /// What became of a file that was not found, given its path within the library folder and what
    /// was known of it.
    pub(super) fn presence(&mut self, file: &Path, stamp: Option<Stamp>) -> Presence {
        if self.unmounted.iter().any(|folder| file.starts_with(folder)) {
            return Presence::Unreachable;
        }
        // The nearest folder that still exists tells.
        for folder in file.ancestors().skip(1) {
            let known = self.folders.get(folder).copied().unwrap_or_else(|| {
                let found = self.look(folder);
                self.folders.insert(folder.to_owned(), found);
                found
            });
            if let Some((presence, drive)) = known {
                let drives = drive.zip(stamp.map(|stamp| stamp.device));
                let other = drives.is_some_and(|(drive, own)| drive != own);
                return if other {
                    Presence::Unreachable
                } else {
                    presence
                };
            }
        }
        Presence::Unreachable
    }

    fn look(&self, folder: &Path) -> Option<(Presence, Option<u64>)> {
        let path = self.root.join(folder);
        let first = match fs::read_dir(&path) {
            Ok(mut entries) => entries.next(),
            Err(error) if is_gone(&error) => return None,
            Err(_) => return Some((Presence::Unreachable, None)),
        };
        let reached = match first {
            Some(entry) => entry.is_ok(),
            None => !folder.as_os_str().is_empty(),
        };
        let presence = if reached {
            Presence::Missing
        } else {
            Presence::Unreachable
        };
        Some((presence, mounts::number(&path)))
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
        for folder in ["Album", "Emptied", "Stick/Album", "Share"] {
            fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        fs::write(dir.path().join("Album/kept.flac"), b"").unwrap();
        fs::write(dir.path().join("Share/.directory"), b"").unwrap();
        // The drives are known by the real path of their folders.
        let root = dir.path().join("link");
        crate::testing::symlink(dir.path(), &root).unwrap();
        let real = dir.path().canonicalize().unwrap();
        let unmounted = ["Stick", "Share", "Not there"].map(|folder| real.join(folder));

        let mut absences = Absences::with(&root, &unmounted);
        let mut presence = |file: &str| absences.presence(Path::new(file), None);
        for file in [
            "gone.flac",
            "Album/gone.flac",
            "Album/kept.flac/gone.flac",
            "Emptied/gone.flac",
            "Emptied/Deleted/gone.flac",
            "Shared/gone.flac",
        ] {
            assert_eq!(presence(file), Presence::Missing, "{file}");
        }
        for file in [
            "Stick/gone.flac",
            "Stick/Album/gone.flac",
            "Share/gone.flac",
            "Share/Album/gone.flac",
            "Not there/gone.flac",
        ] {
            assert_eq!(presence(file), Presence::Unreachable, "{file}");
        }

        // The library folder can be the place of a drive or in one, be empty or be gone.
        for (root, unmounted) in [
            ("Album", "Album"),
            ("Stick/Album", "Stick"),
            ("Emptied", "Stick"),
            ("Deleted", "Stick"),
        ] {
            let root = dir.path().join(root);
            let mut absences = Absences::with(&root, &[real.join(unmounted)]);
            for file in ["gone.flac", "Deleted/gone.flac"] {
                let presence = absences.presence(Path::new(file), None);
                assert_eq!(presence, Presence::Unreachable, "{}", root.display());
            }
        }
    }

    /// Windows can give the letter of a drive to another one.
    #[cfg(windows)]
    #[test]
    fn another_drive_does_not_tell_that_files_are_missing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Album/song.flac");
        fs::create_dir(dir.path().join("Album")).unwrap();
        fs::write(&file, b"").unwrap();
        let here = Stamp::of(&file).unwrap();
        let elsewhere = Stamp {
            device: here.device ^ 1,
            ..here
        };
        let mut absences = Absences::with(dir.path(), &[]);
        for gone in ["gone.flac", "Album/gone.flac", "Deleted/gone.flac"].map(Path::new) {
            assert_eq!(absences.presence(gone, Some(here)), Presence::Missing);
            let other = absences.presence(gone, Some(elsewhere));
            assert_eq!(other, Presence::Unreachable);
        }
    }
}
