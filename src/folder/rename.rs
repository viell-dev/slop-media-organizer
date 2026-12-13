//! Same-directory moves. Every step, including recovery, must refuse replacement.
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};

/// Failure to rename an audio file.
#[derive(Debug)]
pub enum Error {
    /// Folder or extension change.
    InvalidTarget,
    /// Linked, replaced or nonregular source.
    InvalidSource,
    /// Atomic no-replace operations unavailable.
    Unsupported,
    /// Occupied destination.
    Occupied,
    /// Other filesystem failure.
    Io(std::io::Error),
    /// Second move and rollback failed, leaving the file at the staging path.
    Recovery {
        /// Second move failure.
        cause: Box<Self>,
        /// Rollback failure.
        rollback: Box<Self>,
        /// File to recover.
        staging: PathBuf,
    },
}

impl std::error::Error for Error {}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidTarget => f.write_str("Keep the folder and extension unchanged"),
            Self::InvalidSource => f.write_str("File replaced, linked or no longer a regular file"),
            Self::Unsupported => f.write_str("Filesystem does not support safe no-replace renames"),
            Self::Occupied => f.write_str("Destination already exists"),
            Self::Io(error) => error.fmt(f),
            Self::Recovery {
                cause,
                rollback,
                staging,
            } => write!(
                f,
                "{cause}. Recovery failed ({rollback}). File remains at {}",
                staging.display()
            ),
        }
    }
}

impl From<Errno> for Error {
    fn from(error: Errno) -> Self {
        match error {
            Errno::NOSYS | Errno::NOTSUP | Errno::INVAL => Self::Unsupported,
            Errno::EXIST => Self::Occupied,
            _ => Self::Io(error.into()),
        }
    }
}

fn move_once(source: &Path, target: &Path) -> Result<(), Error> {
    renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE).map_err(Error::from)
}

/// Move a single-link regular file within its folder, preserving the extension.
/// Every move refuses replacement. An alias of the same inode needs two moves
/// through a temporary sibling, so the pair is not atomic. Avoid concurrent
/// writers since checking the source and moving it are separate operations.
///
/// # Errors
/// Rejects changed device/inode pairs, links, invalid targets and filesystem errors.
/// [`Error::Recovery`] gives the file location if rollback fails.
pub fn move_file(source: &Path, target: &Path, id: (u64, u64)) -> Result<(), Error> {
    if source.parent() != target.parent() || source.extension() != target.extension() {
        return Err(Error::InvalidTarget);
    }
    let stat = fs::symlink_metadata(source).map_err(Error::Io)?;
    if !stat.is_file() || stat.nlink() != 1 || (stat.dev(), stat.ino()) != id {
        return Err(Error::InvalidSource);
    }
    if let Ok(other) = fs::symlink_metadata(target)
        && other.nlink() == 1
        && (other.dev(), other.ino()) == id
    {
        // On a case-insensitive volume the old spelling occupies the new one.
        return via_temporary(source, target);
    }
    move_once(source, target)
}

fn via_temporary(source: &Path, target: &Path) -> Result<(), Error> {
    let temp = tempfile::Builder::new()
        .prefix("rename-")
        .suffix(&format!(
            ".{}",
            source.extension().unwrap_or_default().to_string_lossy()
        ))
        .tempfile_in(source.parent().unwrap_or(Path::new(".")))
        .map_err(Error::Io)?;
    let staging = temp.path().to_owned();
    // Disarm automatic deletion before the staging name can hold user data.
    temp.close().map_err(Error::Io)?;
    move_once(source, &staging)?;
    if let Err(error) = move_once(&staging, target) {
        if let Err(rollback) = move_once(&staging, source) {
            return Err(Error::Recovery {
                cause: Box::new(error),
                rollback: Box::new(rollback),
                staging,
            });
        }
        return Err(error);
    }
    Ok(())
}

#[test]
fn staging_rolls_back_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("a.flac");
    let other = dir.path().join("occupied.flac");
    fs::write(&original, "original").unwrap();
    fs::write(&other, "occupied").unwrap();
    assert!(matches!(
        via_temporary(&original, &other),
        Err(Error::Occupied)
    ));
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert_eq!(fs::read(&other).unwrap(), b"occupied");
    fs::remove_file(&other).unwrap();
    via_temporary(&original, &other).unwrap();
    assert_eq!(fs::read(other).unwrap(), b"original");
    for code in [Errno::NOTSUP, Errno::INVAL, Errno::NOSYS] {
        assert!(matches!(Error::from(code), Error::Unsupported));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_refusal(setup: impl FnOnce(&Path) -> PathBuf) -> Error {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.flac");
        fs::write(&path, "music").unwrap();
        let stat = fs::metadata(&path).unwrap();
        let target = setup(&path);
        let before = fs::read(&path).unwrap();
        let error = move_file(&path, &target, (stat.dev(), stat.ino())).unwrap_err();
        assert_eq!(fs::read(path).unwrap(), before);
        assert!(!target.exists());
        error
    }

    #[test]
    fn refuses_hard_link() {
        assert!(matches!(
            check_refusal(|path| {
                fs::hard_link(path, path.with_file_name("link.flac")).unwrap();
                path.with_file_name("b.flac")
            }),
            Error::InvalidSource
        ));
    }

    #[test]
    fn refuses_replaced_inode() {
        assert!(matches!(
            check_refusal(|path| {
                fs::rename(path, path.with_file_name("old.flac")).unwrap();
                fs::write(path, "replacement").unwrap();
                path.with_file_name("b.flac")
            }),
            Error::InvalidSource
        ));
    }

    #[test]
    fn refuses_folder_change() {
        assert!(matches!(
            check_refusal(|path| {
                let folder = path.with_file_name("sub");
                fs::create_dir(&folder).unwrap();
                folder.join("b.flac")
            }),
            Error::InvalidTarget
        ));
    }

    #[test]
    fn refuses_extension_change() {
        assert!(matches!(
            check_refusal(|path| path.with_extension("FLAC")),
            Error::InvalidTarget
        ));
    }
}
