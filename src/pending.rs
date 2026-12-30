//! A save, conversion or rip that has yet to put a file in its place.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
};

use tempfile::{Builder, NamedTempFile, TempPath};

use crate::stat::Stat;

// A leading dot can leave even the finished file hidden on a Samba share.
const PREFIX: &str = "~media-organizer-";
const RANDOM: usize = 16;
const LOCK: &str = "lock";
const COPY: &str = "tmp";

#[derive(Debug)]
pub(crate) struct Pending {
    pub path: TempPath,
    // Drop the lock last, after giving up the name of the copy.
    _lock: Option<NamedTempFile>,
}

/// Keep the lock on a separate file. FFmpeg and Windows open the copy themselves, and
/// Windows can give it the original's timestamps. Age alone cannot tell a live copy.
pub(crate) fn create(
    folder: &Path,
    make: impl FnMut(&Path) -> io::Result<File>,
) -> io::Result<(File, Pending)> {
    let (file, path) = Builder::new()
        .prefix(PREFIX)
        .rand_bytes(RANDOM)
        .suffix(".tmp")
        .make_in(folder, make)?
        .into_parts();
    // A drive without locks can still save. Without a complete lock file a refresh
    // will leave the copy alone, even after a crash.
    let lock = mark(&path, &file).ok();
    Ok((file, Pending { path, _lock: lock }))
}

fn mark(path: &Path, file: &File) -> io::Result<NamedTempFile> {
    let name = path.with_extension(LOCK);
    let lock = File::create_new(&name)?;
    let mut lock = NamedTempFile::from_parts(lock, TempPath::try_from_path(name)?);
    lock.as_file().try_lock()?;
    let owner = owner(&Stat::of(lock.as_file())?);
    lock.write_all(format!("{owner}{}", identity(&Stat::of(file)?)).as_bytes())?;
    Ok(lock)
}

fn identity(stat: &Stat) -> String {
    let (drive, file) = stat.id;
    format!("{drive:016x}{file:016x}")
}

fn owner(lock: &Stat) -> String {
    format!("Media Organizer copy {} ", identity(lock))
}

/// Names to leave out of a rename, whether the copy is still being written or not.
pub(crate) fn is_ours(name: &OsStr) -> bool {
    let Some((random, extension)) = name
        .to_str()
        .and_then(|name| name.strip_prefix(PREFIX))
        .and_then(|name| name.split_once('.'))
    else {
        return false;
    };
    matches!(extension, LOCK | COPY)
        && random.len() == RANDOM
        && random.bytes().all(|c| c.is_ascii_alphanumeric())
}

/// Only a matching pair of regular files, still with the recorded identity, can go.
/// A busy lock or an inaccessible file is a reason to leave both for a later refresh.
pub(crate) fn clean(path: &Path) -> io::Result<()> {
    if path.extension().is_none_or(|ext| ext != LOCK)
        || !path.file_name().is_some_and(is_ours)
        || !path.symlink_metadata()?.is_file()
    {
        return Ok(());
    }
    let mut lock = File::options().read(true).write(true).open(path)?;
    lock.try_lock()?;
    let stat = Stat::of(&lock)?;
    let prefix = owner(&stat);
    if stat.links != 1 || stat.size != prefix.len() as u64 + 32 {
        return Ok(());
    }
    let mut found = vec![0; prefix.len() + 32];
    lock.read_exact(&mut found)?;
    let Some(id) = found.strip_prefix(prefix.as_bytes()) else {
        return Ok(());
    };
    let copy = path.with_extension(COPY);
    match copy.symlink_metadata() {
        Ok(kind) if kind.is_file() => {
            let other = Stat::itself(&copy)?;
            if other.links != 1 || id != identity(&other).as_bytes() {
                return Ok(());
            }
            fs::remove_file(copy)?;
        }
        // The copy may have reached its destination just before the crash.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        _ => return Ok(()),
    }
    fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_file_under_the_same_name_stays() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let copy = dir.path().join("~media-organizer-abcdefghijklmnop.tmp");
        let (_, lock) = mark(&copy, &File::create_new(&copy)?)?.keep()?;
        let song = dir.path().join("song");
        fs::rename(&copy, &song)?;
        fs::write(&copy, b"keep")?;
        clean(&lock)?;
        assert_eq!(fs::read(&copy)?, b"keep");
        fs::remove_file(&copy)?;
        crate::testing::symlink(&song, &copy)?;
        clean(&lock)?;
        assert!(copy.is_symlink());
        fs::remove_file(&copy)?;
        clean(&lock)?;
        assert!(song.exists() && !lock.exists());
        Ok(())
    }

    #[test]
    fn the_names_alone_are_not_enough() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let lock = dir.path().join("~media-organizer-abcdefghijklmnop.lock");
        let copy = lock.with_extension(COPY);
        fs::write(&copy, b"keep")?;
        fs::write(&lock, b"unrelated")?;
        clean(&lock)?;
        assert_eq!(fs::read(copy)?, b"keep");
        assert_eq!(fs::read(lock)?, b"unrelated");
        Ok(())
    }
}
