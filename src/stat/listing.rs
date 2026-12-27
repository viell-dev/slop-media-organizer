//! What is in a folder, with what the system tells of each file along with its name.

#[cfg_attr(windows, path = "listing/windows.rs")]
#[cfg_attr(not(windows), path = "listing/unix.rs")]
mod system;

use std::{ffi::OsString, fs, io, path::Path};

pub(crate) use system::Drive;

use crate::tags::Version;

/// Something in a folder.
pub(crate) struct Entry {
    pub(crate) name: OsString,
    pub(crate) kind: io::Result<Kind>,
    /// The version of a file, if the listing tells it. It is the one that [`Version::at`] finds.
    pub(crate) version: Option<Version>,
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    File,
    /// A folder, with what is known of the drive that it is on.
    Folder(Drive),
    /// A symbolic link, whatever it leads to.
    Link,
    Other,
}

/// List what is in a folder, given what is known of its `drive`. An entry that cannot be read has an
/// error in its place.
pub(crate) fn list(folder: &Path, drive: Drive) -> io::Result<Vec<io::Result<Entry>>> {
    system::list(folder, drive)
}

/// List a folder without the versions of its files, which is what every drive can do.
fn plain(folder: &Path, drive: Drive) -> io::Result<Vec<io::Result<Entry>>> {
    let entries = fs::read_dir(folder)?.map(|entry| {
        let entry = entry?;
        let kind = entry.file_type().map(|kind| match kind {
            kind if kind.is_symlink() => Kind::Link,
            kind if kind.is_dir() => Kind::Folder(drive),
            kind if kind.is_file() => Kind::File,
            _ => Kind::Other,
        });
        Ok(Entry {
            name: entry.file_name(),
            kind,
            version: None,
        })
    });
    Ok(entries.collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::testing::symlink;

    /// What a listing has, by name.
    fn listed(folder: &Path, drive: Drive) -> BTreeMap<String, (Kind, Option<Version>)> {
        let entries = list(folder, drive).unwrap().into_iter().map(|entry| {
            let entry = entry.unwrap();
            let name = entry.name.into_string().unwrap();
            (name, (entry.kind.unwrap(), entry.version))
        });
        entries.collect()
    }

    /// Make files, a folder and links in a folder.
    fn folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (name, size) in [("one.flac", 1), ("Två.flac", 70_000), ("empty.mp3", 0)] {
            fs::write(root.join(name), vec![7; size]).unwrap();
        }
        fs::create_dir(root.join("Folder")).unwrap();
        fs::write(root.join("Folder/three.ogg"), b"333").unwrap();
        symlink(root.join("one.flac"), root.join("link.flac")).unwrap();
        symlink(root.join("Folder"), root.join("Folder link")).unwrap();
        dir
    }

    #[test]
    fn a_listing_has_files_folders_and_links() {
        let dir = folder();
        let root = dir.path();
        let found = listed(root, Drive::default());
        assert_eq!(found.len(), 6);
        for (name, (kind, version)) in &found {
            let right = match &name[..] {
                "Folder" => matches!(kind, Kind::Folder(_)),
                "link.flac" | "Folder link" => matches!(kind, Kind::Link),
                _ => matches!(kind, Kind::File),
            };
            assert!(right, "{name}");
            assert_eq!(*version, None, "{name} is on a drive of this computer");
        }
        assert!(list(&root.join("missing"), Drive::default()).is_err());
        assert!(list(&root.join("one.flac"), Drive::default()).is_err());
    }

    /// Administrators can do this, as those are who the drives are shared with.
    #[cfg(windows)]
    #[test]
    fn a_listing_of_a_share_tells_the_versions_of_files() {
        let dir = folder();
        let Some(root) = crate::testing::shared(dir.path()) else {
            return;
        };
        // These need more than one part of a listing.
        let long = "A long name ".repeat(15);
        for number in 0..400 {
            fs::write(root.join(format!("{long}{number}.mp3")), b"song").unwrap();
        }
        let found = listed(&root, Drive::default());
        assert_eq!(found.len(), 406);
        let mut told = 0;
        for (name, (kind, version)) in &found {
            let path = root.join(name);
            let right = match kind {
                Kind::File => *version == Some(Version::at(&path).unwrap()),
                Kind::Folder(drive) => {
                    let inner = listed(&path, *drive);
                    let (_, version) = &inner["three.ogg"];
                    *version == Some(Version::at(&path.join("three.ogg")).unwrap())
                }
                Kind::Link | Kind::Other => version.is_none(),
            };
            assert!(right, "{name}");
            told += usize::from(version.is_some());
        }
        assert_eq!(told, 403);

        // Another file in place of one, and a change of the same length.
        let (one, new) = (root.join("one.flac"), root.join("new"));
        fs::write(&new, b"replaced").unwrap();
        fs::rename(&new, &one).unwrap();
        fs::write(root.join("Folder/three.ogg"), b"444").unwrap();
        for path in [one, root.join("Folder/three.ogg")] {
            let found = listed(path.parent().unwrap(), Drive::default());
            let (_, version) = &found[path.file_name().unwrap().to_str().unwrap()];
            assert_eq!(*version, Some(Version::at(&path).unwrap()));
        }
        assert!(list(&root.join("missing"), Drive::default()).is_err());
        assert!(list(&root.join("empty.mp3"), Drive::default()).is_err());
    }
}
