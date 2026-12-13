//! Same-directory moves. Every step, including recovery, must refuse replacement.
use std::{
    collections::{HashMap, HashSet},
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};
use slop_media_organizer::grid::RecordId;

use super::Job;

fn key(path: &Path) -> PathBuf {
    path.with_file_name(
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase(),
    )
}

// Reserve both endpoints before writing anything, independent of job order.
pub(super) fn conflicts(jobs: &[Job]) -> HashSet<RecordId> {
    let mut owners = HashMap::new();
    let mut blocked = HashSet::new();
    for job in jobs {
        if let Some(target) = &job.target {
            for path in [&job.path, target] {
                if let Some(other) = owners.insert(key(path), job.record)
                    && other != job.record
                {
                    blocked.extend([other, job.record]);
                }
            }
        }
    }
    blocked
}

fn describe(error: Errno) -> String {
    match error {
        Errno::NOSYS | Errno::NOTSUP | Errno::INVAL => {
            "Filesystem does not support safe no-replace renames".into()
        }
        Errno::EXIST => "Destination already exists".into(),
        _ => error.to_string(),
    }
}

fn move_once(source: &Path, target: &Path) -> Result<(), String> {
    renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE).map_err(describe)
}

pub(super) fn move_file(source: &Path, target: &Path, id: (u64, u64)) -> Result<(), String> {
    if source.parent() != target.parent() || source.extension() != target.extension() {
        return Err("Keep the folder and extension unchanged".into());
    }
    let stat = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
    if !stat.is_file() || stat.nlink() != 1 || (stat.dev(), stat.ino()) != id {
        return Err("File replaced, linked or no longer a regular file".into());
    }
    if key(source) == key(target)
        && let Ok(other) = fs::symlink_metadata(target)
        && (other.dev(), other.ino()) == id
    {
        // On a case-insensitive volume the old spelling occupies the new one.
        return via_temporary(source, target);
    }
    move_once(source, target)
}

fn via_temporary(source: &Path, target: &Path) -> Result<(), String> {
    let temp = tempfile::Builder::new()
        .prefix("rename-")
        .suffix(&format!(
            ".{}",
            source.extension().unwrap_or_default().to_string_lossy()
        ))
        .tempfile_in(source.parent().unwrap_or(Path::new(".")))
        .map_err(|e| e.to_string())?;
    let staging = temp.path().to_owned();
    // Disarm automatic deletion before the staging name can hold user data.
    temp.close().map_err(|e| e.to_string())?;
    move_once(source, &staging)?;
    if let Err(error) = move_once(&staging, target) {
        move_once(&staging, source).map_err(|rollback| {
            format!(
                "{error}. Recovery failed ({rollback}). File remains at {}",
                staging.display()
            )
        })?;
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
    assert!(via_temporary(&original, &other).is_err());
    assert_eq!(fs::read(&original).unwrap(), b"original");
    assert_eq!(fs::read(&other).unwrap(), b"occupied");
    fs::remove_file(&other).unwrap();
    via_temporary(&original, &other).unwrap();
    assert_eq!(fs::read(other).unwrap(), b"original");
    for code in [Errno::NOTSUP, Errno::INVAL, Errno::NOSYS] {
        assert!(describe(code).contains("does not support"));
    }
}
