//! Find out why files that a scan did not find are not there.

use std::{
    collections::HashMap,
    fs, io,
    os::unix::{ffi::OsStringExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

use super::Presence;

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
        let table = fs::read("/etc/fstab").unwrap_or_default();
        Self {
            root,
            mount_points: mount_points(&table),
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

/// The folders that a file system table, as in `/etc/fstab`, mounts something at.
fn mount_points(table: &[u8]) -> Vec<PathBuf> {
    table
        .split(|byte| *byte == b'\n')
        .filter_map(|line| {
            let mut fields = line
                .split(u8::is_ascii_whitespace)
                .filter(|field| !field.is_empty());
            let device = fields.next()?;
            let folder = fields.next()?;
            (!device.starts_with(b"#") && folder.starts_with(b"/")).then(|| unescape(folder))
        })
        .collect()
}

/// Replace the octal escapes that stand for spaces and other special bytes in the table.
fn unescape(field: &[u8]) -> PathBuf {
    let mut bytes = Vec::with_capacity(field.len());
    let mut rest = field;
    while let Some((&byte, after)) = rest.split_first() {
        let code = (byte == b'\\')
            .then(|| after.get(..3))
            .flatten()
            .and_then(|digits| str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        bytes.push(code.unwrap_or(byte));
        rest = if code.is_some() { &after[3..] } else { after };
    }
    std::ffi::OsString::from_vec(bytes).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_points_come_from_the_second_field() {
        let table = b"# <file system> <dir> <type>\n\
            UUID=1 / ext4 defaults 0 1\n\
            \n\
            \t//nas/Music\t/mnt/My\\040Music\\134x cifs noauto 0 0\n\
            UUID=2 none swap sw 0 0\n\
            #UUID=3 /old ext4\n\
            UUID=4";
        assert_eq!(
            mount_points(table),
            [Path::new("/"), Path::new("/mnt/My Music\\x")]
        );
    }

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
