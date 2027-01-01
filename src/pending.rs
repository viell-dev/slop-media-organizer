//! A save, conversion or rip that has yet to put a file in its place.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use tempfile::{Builder, NamedTempFile, TempPath};

use crate::{issues::is_in_use, stat::Stat};

// A leading dot can leave even the finished file hidden on a Samba share.
const PREFIX: &str = "~media-organizer-";
const RANDOM: usize = 16;
const LOCK: &str = "lock";
const COPY: &str = "tmp";
const DIGITS: usize = 16;

/// How often to look whether another program has let go of a copy, and for how long.
const PAUSE: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);

/// How old an empty copy is once no app can still be about to fill it, also if a clock is wrong.
const LEFT: Duration = Duration::from_hours(24);

/// The locks of copies that another program keeps, and since when.
static KEPT: Mutex<Vec<(PathBuf, Instant)>> = Mutex::new(Vec::new());

/// A copy that is removed when this is dropped, unless it is in its place by then.
#[derive(Debug)]
pub(crate) struct Pending {
    pub path: TempPath,
    lock: Option<NamedTempFile>,
}

impl Pending {
    /// Leave the copy alone, as it has got its name.
    pub(crate) fn placed(mut self) {
        self.path.disable_cleanup(true);
        if let Some(lock) = self.lock.take() {
            unlock(lock);
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        let Some(lock) = self.lock.take() else {
            return;
        };
        self.path.disable_cleanup(true);
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                // Without its lock, nothing would say later that the copy can go.
                let lock = release(lock);
                if is_in_use(&error) {
                    remove_later(lock);
                }
            }
            _ => unlock(lock),
        }
    }
}

/// Remove the lock of a copy that is not there any more.
fn unlock(lock: NamedTempFile) {
    let lock = release(lock);
    if fs::remove_file(&lock).is_err_and(|error| is_in_use(&error)) {
        remove_later(lock);
    }
}

/// Let go of a lock, but leave its file. The errors of `tempfile` do not say if that is in use.
fn release(mut lock: NamedTempFile) -> PathBuf {
    lock.disable_cleanup(true);
    lock.path().to_owned()
}

/// Remove a lock and its copy, if that is still there, when the program that keeps one of them lets go.
/// If that takes long or the app ends, the next refresh of the folder does it.
fn remove_later(lock: PathBuf) {
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    kept.push((lock, Instant::now()));
    if kept.len() > 1 {
        // The thread for the others is still there.
        return;
    }
    let remove = || {
        loop {
            thread::sleep(PAUSE);
            let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
            kept.retain(|(lock, since)| {
                since.elapsed() < LONGEST && clean(lock).is_err_and(|error| is_in_use(&error))
            });
            if kept.is_empty() {
                return;
            }
        }
    };
    let thread = thread::Builder::new().name("unfinished copies".into());
    if thread.spawn(remove).is_err() {
        kept.clear();
    }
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
    Ok((file, Pending { path, lock }))
}

fn mark(path: &Path, file: &File) -> io::Result<NamedTempFile> {
    let name = path.with_extension(LOCK);
    let lock = File::create_new(&name)?;
    let mut lock = NamedTempFile::from_parts(lock, TempPath::try_from_path(name)?);
    lock.as_file().try_lock()?;
    let text = marker(&Stat::of(lock.as_file())?, &Stat::of(file)?)?;
    lock.write_all(text.as_bytes())?;
    lock.as_file().sync_all()?;
    Ok(lock)
}

// A share can get another device number each time it is mounted. Record only the
// file numbers and compare the devices of the two files at the time of cleanup.
fn number(stat: &Stat) -> String {
    format!("{:0DIGITS$x}", stat.id.1)
}

// Some shares lock only on the computer that took the lock.
fn owner(lock: &Stat) -> io::Result<String> {
    #[cfg(unix)]
    let name = rustix::system::uname()
        .nodename()
        .to_str()
        .ok()
        .map(str::to_owned);
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    let name = name
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::other("No computer name"))?;
    Ok(format!("Media Organizer copy {name} {} ", number(lock)))
}

fn marker(lock: &Stat, copy: &Stat) -> io::Result<String> {
    Ok(owner(lock)? + &number(copy))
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

/// Only a matching pair of regular files, still with the recorded identity, can go, or what is empty
/// and old. A busy lock or an inaccessible file is a reason to leave both for a later refresh.
pub(crate) fn clean(path: &Path) -> io::Result<()> {
    if !path.file_name().is_some_and(is_ours) || !path.symlink_metadata()?.is_file() {
        return Ok(());
    }
    if is_left(path)? {
        return fs::remove_file(path);
    }
    if path.extension().is_none_or(|ext| ext != LOCK) {
        return Ok(());
    }
    let mut lock = File::options().read(true).write(true).open(path)?;
    lock.try_lock()?;
    let stat = Stat::of(&lock)?;
    let prefix = owner(&stat)?;
    let size = prefix.len() + DIGITS;
    if stat.links != 1 || stat.size != size as u64 {
        return Ok(());
    }
    let mut found = vec![0; size];
    lock.read_exact(&mut found)?;
    let Some(id) = found.strip_prefix(prefix.as_bytes()) else {
        return Ok(());
    };
    if !id.iter().all(u8::is_ascii_hexdigit) {
        return Ok(());
    }
    let copy = path.with_extension(COPY);
    match copy.symlink_metadata() {
        Ok(kind) if kind.is_file() => {
            let other = Stat::itself(&copy)?;
            if other.links != 1 || other.id.0 != stat.id.0 || id != number(&other).as_bytes() {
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

/// Whether the app ended before the lock of a copy was done. Nothing says then whose they are, but
/// neither has any content.
fn is_left(path: &Path) -> io::Result<bool> {
    for extension in [LOCK, COPY] {
        let file = match path.with_extension(extension).symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            file => file?,
        };
        let is_old = file.modified()?.elapsed().is_ok_and(|age| age > LEFT);
        if !file.is_file() || file.len() > 0 || !is_old {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    #[test]
    fn a_copy_can_be_removed_after_its_drive_is_mounted_again() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let lock = dir.path().join("~media-organizer-abcdefghijklmnop.lock");
        let copy = lock.with_extension(COPY);
        fs::write(&copy, b"unfinished")?;
        fs::write(&lock, [])?;
        // The very same files, as they were known before the restart.
        let before = |path: &Path| -> io::Result<Stat> {
            let mut stat = Stat::itself(path)?;
            stat.id.0 ^= 1;
            Ok(stat)
        };
        fs::write(&lock, marker(&before(&lock)?, &before(&copy)?)?)?;
        clean(&lock)?;
        assert!(!copy.exists() && !lock.exists());
        Ok(())
    }

    #[test]
    fn another_computers_copy_stays_even_if_the_lock_is_free() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let copy = dir.path().join("~media-organizer-abcdefghijklmnop.tmp");
        let (_, lock) = mark(&copy, &File::create_new(&copy)?)?.keep()?;
        let mut contents = fs::read(&lock)?;
        // Change just the name, keeping its length and both file numbers.
        contents[b"Media Organizer copy ".len()] ^= 1;
        fs::write(&lock, &contents)?;
        clean(&lock)?;
        assert!(copy.exists());
        assert_eq!(fs::read(&lock)?, contents);
        Ok(())
    }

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
        if crate::testing::symlink(&song, &copy).is_ok() {
            clean(&lock)?;
            assert!(copy.is_symlink());
            fs::remove_file(&copy)?;
        }
        clean(&lock)?;
        assert!(song.exists() && !lock.exists());
        Ok(())
    }

    /// Some programs that look at each new file keep it from others meanwhile.
    #[cfg(windows)]
    #[test]
    fn a_copy_that_another_program_keeps_goes_when_it_lets_go() -> io::Result<()> {
        use windows::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

        use crate::testing::keep;

        let dir = tempfile::tempdir()?;
        let unfinished = || create(dir.path(), |path| File::create_new(path));
        let (file, copy) = unfinished()?;
        drop(file);
        let kept_copy = keep(&copy.path, FILE_SHARE_READ);
        let lock = copy.path.with_extension(LOCK);
        drop(copy);
        assert!(clean(&lock).is_err_and(|error| is_in_use(&error)));
        // Of another one that gets its name, only the lock is kept.
        let (_, copy) = unfinished()?;
        let lock = copy.path.with_extension(LOCK);
        let kept_lock = keep(&lock, FILE_SHARE_READ | FILE_SHARE_WRITE);
        fs::rename(&copy.path, dir.path().join("song"))?;
        copy.placed();
        assert_eq!(fs::read_dir(dir.path())?.count(), 4);

        drop((kept_copy, kept_lock));
        let start = Instant::now();
        while fs::read_dir(dir.path())?.count() > 1 {
            assert!(start.elapsed() < Duration::from_secs(20));
            thread::sleep(Duration::from_millis(20));
        }
        assert!(dir.path().join("song").exists());
        Ok(())
    }

    /// The app can end before the lock is there, or before it is complete.
    #[test]
    fn what_is_empty_goes_after_a_day() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let lock = dir.path().join("~media-organizer-abcdefghijklmnop.lock");
        let copy = lock.with_extension(COPY);
        let write = |path: &Path, content: &str, hours: u64| {
            fs::write(path, content)?;
            let time = SystemTime::now() - Duration::from_hours(hours);
            File::options().write(true).open(path)?.set_modified(time)
        };
        // As a refresh does with what it finds.
        let refresh = || fs::read_dir(dir.path())?.try_for_each(|file| clean(&file?.path()));
        write(&copy, "", 23)?;
        refresh()?;
        assert!(copy.exists());
        write(&copy, "", 25)?;
        // Another app has just made its lock.
        write(&lock, "", 0)?;
        refresh()?;
        assert!(copy.exists() && lock.exists());
        write(&lock, "", 25)?;
        write(&copy, "keep", 25)?;
        refresh()?;
        assert!(copy.exists() && lock.exists());
        write(&copy, "", 25)?;
        refresh()?;
        assert_eq!(fs::read_dir(dir.path())?.count(), 0);
        Ok(())
    }

    #[test]
    fn the_names_alone_are_not_enough() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let lock = dir.path().join("~media-organizer-abcdefghijklmnop.lock");
        let copy = lock.with_extension(COPY);
        fs::write(&copy, b"keep")?;
        // After a power cut the marker can be there without its contents.
        for contents in ["", "unrelated"] {
            fs::write(&lock, contents)?;
            clean(&lock)?;
            assert_eq!(fs::read(&copy)?, b"keep");
            assert_eq!(fs::read_to_string(&lock)?, contents);
        }
        Ok(())
    }
}
