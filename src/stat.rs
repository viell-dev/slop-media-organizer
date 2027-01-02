//! What the system knows of a file, in the same form on each system.

#[cfg_attr(windows, path = "stat/windows.rs")]
#[cfg_attr(not(windows), path = "stat/unix.rs")]
mod system;

pub(crate) mod listing;

use std::{fs::File, io, path::Path};

/// What tells files and their versions apart.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Stat {
    /// The numbers of the drive and of the file on it. Together they are the file's own for as long
    /// as it exists, whatever its path.
    pub(crate) id: (u64, u64),
    /// Length in bytes.
    pub(crate) size: u64,
    /// When the content was last written, in seconds since the Unix epoch, and the nanoseconds.
    pub(crate) modified: (i64, i64),
    /// When the content or anything else about the file last changed, in the same form. Some drives do
    /// not keep it.
    pub(crate) changed: (i64, i64),
    /// How many names the file has on its drive.
    pub(crate) links: u64,
}

impl Stat {
    /// What there is to know of an open file.
    pub(crate) fn of(file: &File) -> io::Result<Self> {
        system::of(file)
    }

    /// What there is to know of the file or folder at `path`, or of what a link there leads to.
    pub(crate) fn at(path: &Path) -> io::Result<Self> {
        system::at(path)
    }

    /// What a drive says now of the file at `path`. Linux can remember for a long time what a
    /// network drive had there before the connection broke, so this opens the file. Only a handle
    /// that the system still has from before could answer for the drive, and a broken connection
    /// ends those.
    ///
    /// # Errors
    /// Fails if there is no file, or anything else, such as a folder or a link.
    pub(crate) fn now(path: &Path) -> io::Result<Self> {
        system::now(path)
    }

    /// What there is to know of the file or folder at `path`, which can be a link itself.
    pub(crate) fn itself(path: &Path) -> io::Result<Self> {
        system::itself(path)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs, thread,
        time::{Duration, UNIX_EPOCH},
    };

    use super::*;
    use crate::testing::symlink;

    #[test]
    fn a_file_keeps_its_numbers_and_shows_its_changes() {
        let dir = tempfile::tempdir().unwrap();
        let [path, other] = ["a", "b"].map(|name| dir.path().join(name));
        fs::write(&path, b"one").unwrap();
        fs::write(&other, b"one").unwrap();
        let first = Stat::at(&path).unwrap();
        assert_eq!(first, Stat::of(&File::open(&path).unwrap()).unwrap());
        assert_eq!((first.size, first.links), (3, 1));
        let [second, folder] = [&other, dir.path()].map(|path| Stat::at(path).unwrap());
        assert_eq!(first.id.0, second.id.0, "both are on one drive");
        assert_eq!(first.id.0, folder.id.0, "a folder is on it as well");
        assert_ne!(first.id.1, second.id.1);

        // Before and after the epoch, with parts of a second.
        for time in [
            UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_700),
            UNIX_EPOCH - Duration::new(1, 500_000_000),
        ] {
            let file = File::options().write(true).open(&path).unwrap();
            file.set_modified(time).unwrap();
            drop(file);
            let (seconds, nanoseconds) = Stat::at(&path).unwrap().modified;
            let modified = i128::from(seconds) * 1_000_000_000 + i128::from(nanoseconds);
            let expected = match time.duration_since(UNIX_EPOCH) {
                Ok(after) => i128::try_from(after.as_nanos()).unwrap(),
                Err(before) => -i128::try_from(before.duration().as_nanos()).unwrap(),
            };
            assert_eq!(modified, expected);
            assert!((0..1_000_000_000).contains(&nanoseconds));
        }

        // The clock of Windows can stand still for 16 ms.
        thread::sleep(Duration::from_millis(50));
        let moved = dir.path().join("c");
        fs::rename(&path, &moved).unwrap();
        assert_eq!(Stat::at(&moved).unwrap().id, first.id);
        fs::hard_link(&moved, &path).unwrap();
        let linked = Stat::at(&path).unwrap();
        assert_eq!((linked.id, linked.links), (first.id, 2));
        assert_ne!(linked.changed, first.changed);
        let link = dir.path().join("link");
        symlink(&moved, &link).unwrap();
        assert_eq!(Stat::at(&link).unwrap(), linked);
        let itself = Stat::itself(&link).unwrap();
        assert_ne!(itself.id, linked.id);
        assert_eq!(Stat::itself(&moved).unwrap(), linked);
        fs::remove_file(&path).unwrap();
        let gone = Stat::at(&path).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
    }
}
