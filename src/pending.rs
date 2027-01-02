//! A save, conversion or rip that has yet to put a file in its place.

use std::{
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    thread,
    time::Duration,
};

use tempfile::{Builder, NamedTempFile, TempPath};

use crate::{
    issues::is_in_use,
    stat::Stat,
    tags::save::{Drive, rename},
};

// A leading dot can leave even the finished file hidden on a Samba share.
const PREFIX: &str = "~media-organizer-";
const RANDOM: usize = 16;
const LOCK: &str = "lock";
const COPY: &str = "tmp";
const DIGITS: usize = 16;

/// The most that a lock can say, which is more than any drive takes as a name.
const LARGEST: u64 = 4096;

/// How long to wait before the first and between later looks at the copies that could not go yet.
const PAUSE: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);

/// How old an empty copy is once no app can still be about to fill it, also if a clock is wrong.
const LEFT: Duration = Duration::from_hours(24);

/// The locks of copies that another program keeps, or that can be all there is of a file.
static KEPT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// A copy that is removed when this is dropped, unless it is in its place by then.
#[derive(Debug)]
pub(crate) struct Pending {
    pub path: TempPath,
    lock: Option<NamedTempFile>,
}

impl Pending {
    /// Note that the copy is complete, and which file in its folder it is about to replace. Should
    /// that stop halfway, [`clean`] can do the rest. Without a lock there is nowhere to note it.
    /// Returns what the copy is.
    ///
    /// # Errors
    /// Fails on I/O errors. Nothing may replace the file then, and the copy can go.
    pub(crate) fn complete(&mut self, file: &Path) -> io::Result<Stat> {
        let stat = Stat::itself(&self.path)?;
        if let Some(lock) = &mut self.lock {
            // Without a name, nothing touches the copy any more. Linux has names that are no text.
            let name = file.file_name().and_then(OsStr::to_str).unwrap_or_default();
            lock.write_all(format!(" {:0DIGITS$x} {name}\n", stat.size).as_bytes())?;
            lock.as_file().sync_all()?;
        }
        Ok(stat)
    }

    /// Leave the copy and its lock where they are, as the file can be gone. They go, or the copy
    /// gets its name, as soon as the drive says which.
    pub(crate) fn leave(mut self) {
        self.path.disable_cleanup(true);
        if let Some(lock) = self.lock.take() {
            settle_later(release(lock));
        }
    }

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
                    settle_later(lock);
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
        settle_later(lock);
    }
}

/// Let go of a lock, but leave its file. The errors of `tempfile` do not say if that is in use.
fn release(mut lock: NamedTempFile) -> PathBuf {
    lock.disable_cleanup(true);
    lock.path().to_owned()
}

/// [Clean up](clean) a lock and its copy once the program that keeps one of them lets go, or the
/// drive is there again. If the app ends before that, the next refresh of the folder does it.
fn settle_later(lock: PathBuf) {
    let locks = || KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut kept = locks();
    kept.push(lock);
    if kept.len() > 1 {
        // The thread for the others is still there.
        return;
    }
    let settle = move || {
        let mut pause = PAUSE;
        loop {
            thread::sleep(pause);
            pause = (pause * 2).min(LONGEST);
            // A drive that does not answer can take long, and no save is to wait for that.
            let waiting = locks().clone();
            let (done, _): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|lock| {
                clean(lock).map_or_else(|error| error.kind() == io::ErrorKind::NotFound, |_| true)
            });
            let mut kept = locks();
            kept.retain(|lock| !done.contains(lock));
            if kept.is_empty() {
                return;
            }
        }
    };
    let thread = thread::Builder::new().name("unfinished copies".into());
    if thread.spawn(settle).is_err() {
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

/// Remove a copy that a save, conversion or rip has left behind, and its lock. If the copy is
/// complete and the file that it was to replace is gone, it gets that name instead, which is
/// returned then.
///
/// Only a matching pair of regular files, still with the recorded identity, can go, or what is empty
/// and old. A busy lock or an inaccessible file is a reason to leave both for a later refresh.
pub(crate) fn clean(path: &Path) -> io::Result<Option<OsString>> {
    clean_with(path, Drive::sync)
}

fn clean_with(
    path: &Path,
    sync: impl FnOnce(Drive, &Path) -> io::Result<()>,
) -> io::Result<Option<OsString>> {
    if !path.file_name().is_some_and(is_ours) || !path.symlink_metadata()?.is_file() {
        return Ok(None);
    }
    if is_left(path)? {
        fs::remove_file(path)?;
        return Ok(None);
    }
    if path.extension().is_none_or(|ext| ext != LOCK) {
        return Ok(None);
    }
    let mut lock = File::options().read(true).write(true).open(path)?;
    lock.try_lock()?;
    let stat = Stat::of(&lock)?;
    if stat.links != 1 || stat.size > LARGEST {
        return Ok(None);
    }
    let mut text = Vec::new();
    lock.read_to_end(&mut text)?;
    let Some(known) = Known::of(&text, &owner(&stat)?) else {
        return Ok(None);
    };
    let copy = path.with_extension(COPY);
    match copy.symlink_metadata() {
        Ok(kind) if kind.is_file() => {
            let other = Stat::itself(&copy)?;
            if other.links != 1 || other.id.0 != stat.id.0 || known.copy != number(&other) {
                return Ok(None);
            }
            if let Some((size, name)) = known.complete {
                let file = path.with_file_name(name);
                if look(&file)?.is_none() {
                    if other.size != size {
                        return Ok(None);
                    }
                    let drive = Drive::of(&lock);
                    put_back(&copy, &file)?;
                    // The next refresh removes one that stays.
                    let _ = fs::remove_file(path);
                    // The file has its name, also if the drive goes before it has written that.
                    let _ = sync(drive, &file);
                    return Ok(Some(name.into()));
                }
            }
            fs::remove_file(copy)?;
        }
        // The copy may have reached its destination just before the crash.
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        _ => return Ok(None),
    }
    fs::remove_file(path)?;
    Ok(None)
}

/// What a lock says of its copy.
struct Known<'a> {
    /// The number of the file, as [`number`] writes it.
    copy: &'a str,
    /// The size of the copy and the name of the file that it was to replace, once it was complete.
    /// Earlier versions did not note that, and leave a copy alone that has it.
    complete: Option<(u64, &'a str)>,
}

impl<'a> Known<'a> {
    /// Read a lock that begins with its `owner`.
    fn of(text: &'a [u8], owner: &str) -> Option<Self> {
        let is_number = |text: &str| text.bytes().all(|byte| byte.is_ascii_hexdigit());
        let rest = std::str::from_utf8(text).ok()?.strip_prefix(owner)?;
        let (copy, rest) = rest.split_at_checked(DIGITS)?;
        // If the end is missing, the app ended while it wrote that, and had not replaced anything.
        let complete = if let Some(rest) = rest.strip_suffix('\n') {
            let rest = rest.strip_prefix(' ')?;
            let (size, name) = rest.split_at_checked(DIGITS)?;
            let name = name.strip_prefix(' ')?;
            // It is for a file in the same folder.
            if Path::new(name).file_name() != Some(name.as_ref()) {
                return None;
            }
            let size = is_number(size).then(|| u64::from_str_radix(size, 16))?;
            Some((size.ok()?, name))
        } else {
            None
        };
        is_number(copy).then_some(Self { copy, complete })
    }
}

/// Find out which file is at a path after an error that does not say so, such as a connection that
/// broke. The system can remember the file or its folder from before, so it has to open the one and
/// list the other, and both have to say the same. They do not if the file is listed, but goes once
/// the programs that have it open close it. An empty file does not count, as another program can be
/// about to fill it.
///
/// # Errors
/// Fails if nobody knows for certain that the file is there or gone, or if something else is there.
pub(crate) fn look(file: &Path) -> io::Result<Option<Stat>> {
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return Err(io::ErrorKind::InvalidFilename.into());
    };
    // Linux refuses to open a file that replaced another one on a network drive without its
    // knowledge, until it has listed the folder.
    let mut is_listed = false;
    for entry in fs::read_dir(folder)? {
        is_listed |= entry?.file_name() == name;
    }
    let found = match Stat::now(file) {
        Ok(stat) if stat.size == 0 || stat.links == 0 => {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(stat) => Some(stat),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(_) if !is_listed && is_remembered(file) => None,
        Err(error) => return Err(error),
    };
    if found.is_some() == is_listed {
        Ok(found)
    } else {
        Err(io::ErrorKind::StaleNetworkFileHandle.into())
    }
}

/// Give a complete copy the name of a file that is gone.
///
/// # Errors
/// Fails if the name is taken, or if the drive cannot be reached.
pub(crate) fn put_back(copy: &Path, file: &Path) -> io::Result<()> {
    let refused = match rename(copy, file) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => error,
        result => return result,
    };
    // Only a file that another program puts there between this look and the rename would be lost.
    if look(file)?.is_none() && is_remembered(file) {
        return fs::rename(copy, file);
    }
    Err(refused)
}

/// Whether Linux still remembers a file on a network drive that it has moved aside itself, as a
/// program had it open. It then refuses to open or replace that without asking the drive, until the
/// drive is mounted again. Such a file has no link any more, and any other one has.
fn is_remembered(file: &Path) -> bool {
    Stat::itself(file).is_ok_and(|stat| stat.links == 0)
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
    use std::{
        cell::Cell,
        time::{Instant, SystemTime},
    };

    use super::*;
    use crate::testing::symlink;

    fn unfinished(folder: &Path) -> io::Result<(File, Pending)> {
        create(folder, |path| File::create_new(path))
    }

    /// The copy of a file, as it is left if the app ends before the copy is in its place.
    fn left(file: &Path, content: &str) -> io::Result<PathBuf> {
        let (mut copy, mut pending) = unfinished(file.parent().unwrap())?;
        copy.write_all(content.as_bytes())?;
        pending.complete(file)?;
        pending.path.disable_cleanup(true);
        Ok(release(pending.lock.take().unwrap()))
    }

    fn names(folder: &Path) -> io::Result<Vec<OsString>> {
        let mut names = fs::read_dir(folder)?
            .map(|entry| Ok(entry?.file_name()))
            .collect::<io::Result<Vec<_>>>()?;
        names.sort();
        Ok(names)
    }

    #[test]
    fn a_complete_copy_gets_the_name_of_its_file_only_if_that_is_gone() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let song = dir.path().join("One song. Två (live).flac");
        let lock = left(&song, "new tags")?;
        assert_eq!(clean(&lock.with_extension(COPY))?, None, "the lock tells");
        let written = Cell::new(false);
        let found = clean_with(&lock, |_, file| {
            assert_eq!((file, lock.exists()), (song.as_path(), false));
            written.set(true);
            Err(io::ErrorKind::NotConnected.into())
        })?;
        assert_eq!(found.as_deref(), song.file_name());
        assert!(written.get(), "the drive can be pulled out now");
        assert_eq!(fs::read(&song)?, b"new tags");
        assert_eq!(names(dir.path())?, [song.file_name().unwrap()]);

        // The save had not changed anything, or another program has the file by now.
        let lock = left(&song, "newer tags")?;
        assert_eq!(clean(&lock)?, None);
        assert_eq!(fs::read(&song)?, b"new tags");
        assert_eq!(names(dir.path())?, [song.file_name().unwrap()]);

        // Nothing else with the name is the file.
        let others: [fn(&Path) -> io::Result<()>; 4] = [
            |song| fs::write(song, ""),
            |song| fs::create_dir(song),
            |song| symlink(".", song),
            |song| symlink(song.with_file_name("other"), song),
        ];
        fs::write(song.with_file_name("other"), "other tags")?;
        for (index, other) in others.iter().enumerate() {
            fs::remove_file(&song)?;
            let lock = left(&song, "newest tags")?;
            other(&song)?;
            assert!(clean(&lock).is_err(), "{index}");
            assert!(lock.exists() && lock.with_extension(COPY).exists());
            fs::remove_file(&song).or_else(|_| fs::remove_dir(&song))?;
            assert_eq!(clean(&lock)?.as_deref(), song.file_name());
            assert_eq!(fs::read(&song)?, b"newest tags");
        }
        Ok(())
    }

    #[test]
    fn a_file_is_only_there_or_gone_if_its_folder_agrees() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let song = dir.path().join("song.flac");
        assert_eq!(look(&song)?, None);
        fs::write(&song, "tags")?;
        assert_eq!(look(&song)?, Some(Stat::at(&song)?));
        // Windows opens it by this name too, but it is not the one in the folder.
        #[cfg(windows)]
        assert!(look(&dir.path().join("SONG.flac")).is_err());
        assert!(look(&song.join("song.flac")).is_err(), "no folder");
        Ok(())
    }

    #[test]
    fn a_copy_that_nobody_called_complete_never_gets_a_name() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let song = dir.path().join("song.flac");
        // As every copy was left by earlier versions, and then as if the app ended while it noted
        // that.
        for written in [0, 4, 30] {
            let lock = left(&song, "new tags")?;
            let text = fs::read(&lock)?;
            let known = text.len() - " 0123456789abcdef song.flac\n".len();
            fs::write(&lock, &text[..known + written.min(text.len() - known - 1)])?;
            assert_eq!(clean(&lock)?, None);
            assert_eq!(names(dir.path())?.len(), 0);
        }

        // It is not the one that was complete any more, or its lock is not.
        let change = |lock: &Path, change: fn(Vec<u8>) -> Vec<u8>| {
            fs::write(lock, change(fs::read(lock)?))?;
            assert_eq!(clean(lock)?, None);
            assert!(!song.exists() && lock.exists() && lock.with_extension(COPY).exists());
            fs::remove_file(lock.with_extension(COPY))?;
            fs::remove_file(lock)
        };
        let lock = left(&song, "new tags")?;
        fs::write(lock.with_extension(COPY), "new")?;
        change(&lock, |text| text)?;
        let elsewhere = dir.path().join("../song.flac");
        change(&left(&song, "new tags")?, |text| {
            let text = String::from_utf8(text).unwrap();
            text.replace("song.flac", "../song.flac").into()
        })?;
        assert!(!elsewhere.exists());
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::ffi::OsStrExt;
            let song = dir.path().join(OsStr::from_bytes(b"s\xf6ng.flac"));
            change(&left(&song, "new tags")?, |text| text)?;
        }
        Ok(())
    }

    /// Nothing has to be refreshed for it.
    #[test]
    fn a_file_that_was_lost_is_there_again_when_its_drive_is() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let song = dir.path().join("song.flac");
        let (mut copy, mut pending) = unfinished(dir.path())?;
        copy.write_all(b"new tags")?;
        drop(copy);
        pending.complete(&song)?;
        pending.leave();
        let start = Instant::now();
        while names(dir.path())? != ["song.flac"] {
            assert!(start.elapsed() < Duration::from_secs(20));
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read(&song)?, b"new tags");
        Ok(())
    }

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
        let (file, copy) = unfinished(dir.path())?;
        drop(file);
        let kept_copy = keep(&copy.path, FILE_SHARE_READ);
        let lock = copy.path.with_extension(LOCK);
        drop(copy);
        assert!(clean(&lock).is_err_and(|error| is_in_use(&error)));
        // Of another one that gets its name, only the lock is kept.
        let (_, copy) = unfinished(dir.path())?;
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
        let refresh =
            || fs::read_dir(dir.path())?.try_for_each(|file| clean(&file?.path()).map(|_| ()));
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
