//! Writing files to other drives, and comparing them with the originals.

use std::{
    collections::HashMap,
    fs::{self, File, FileTimes, OpenOptions, Permissions},
    hash::{DefaultHasher, Hasher},
    io::{self, Read, Seek, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

use rustix::{
    fs::{Advice, AtFlags, CWD, FallocateFlags, StatxFlags, fadvise, fallocate, statvfs, statx},
    io::Errno,
};

use super::{Control, Progress, Trouble, steps::Mark};
use crate::{rename::existing, tags::save::user_attributes};

/// How much is read at once.
const BLOCK: usize = 1 << 20;

/// What a new file gets.
#[derive(Debug)]
pub(super) enum Source {
    /// The same as another file.
    Contents(PathBuf),
    /// The same target as another link.
    Link(PathBuf),
    /// A text of its own, and the rest from another file.
    Text(PathBuf, Vec<u8>),
}

/// A file to be written.
#[derive(Debug)]
pub(super) struct Fill {
    pub source: Source,
    /// The name it is written under.
    pub temp: PathBuf,
    pub size: u64,
    /// What the original was like when this was planned.
    pub mark: Mark,
}

/// A drive as it is mounted. A file can only be renamed within one.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Drive(u64, u64);

impl Drive {
    /// The drive of a folder, or the one that it would be on.
    pub(super) fn of(folder: &Path) -> io::Result<Self> {
        let folder = existing(folder);
        let device = fs::metadata(folder)?.dev();
        // The same drive can be mounted twice.
        let mount = statx(CWD, folder, AtFlags::empty(), StatxFlags::MNT_ID);
        Ok(Self(device, mount.map_or(0, |found| found.stx_mnt_id)))
    }
}

/// How much is left on the drive of a folder, if it says so.
fn left(folder: &Path) -> Option<u64> {
    let drive = statvfs(folder).ok().filter(|drive| drive.f_blocks > 0)?;
    Some(drive.f_bavail.saturating_mul(drive.f_frsize))
}

/// Check that every drive has enough space for its files.
pub(super) fn check_space(fills: &[Fill]) -> Result<(), Trouble> {
    let mut drives = HashMap::<Drive, (u64, &Path)>::new();
    for fill in fills {
        let folder = existing(fill.temp.parent().unwrap_or(&fill.temp));
        let drive = Drive::of(folder).map_err(|error| Trouble::at(folder, &error))?;
        let (needed, _) = drives.entry(drive).or_insert((0, folder));
        *needed = needed.saturating_add(fill.size);
    }
    for (needed, folder) in drives.into_values() {
        if let Some(left) = left(folder).filter(|left| *left < needed) {
            let place = folder.to_owned();
            return Err(Trouble::Space {
                needed,
                left,
                place,
            });
        }
    }
    Ok(())
}

/// Create all files, and have the drives keep the space for them as far as they can.
fn reserve(fills: &[Fill]) -> Result<(), Trouble> {
    for fill in fills {
        let trouble = |error| Trouble::at(&fill.temp, &error);
        if let Source::Link(link) = &fill.source {
            let target = fs::read_link(link).map_err(|error| Trouble::at(link, &error))?;
            std::os::unix::fs::symlink(target, &fill.temp).map_err(trouble)?;
            continue;
        }
        let mut options = OpenOptions::new();
        let file = options.write(true).create_new(true).open(&fill.temp);
        let file = file.map_err(trouble)?;
        if fill.size == 0 {
            continue;
        }
        match fallocate(&file, FallocateFlags::empty(), 0, fill.size) {
            // The drive cannot do this. Without enough space, writing fails instead.
            Ok(()) | Err(Errno::NOTSUP | Errno::NOSYS | Errno::INVAL) => {}
            Err(error) => return Err(trouble(error.into())),
        }
    }
    Ok(())
}

/// Write all files, and compare them.
pub(super) fn fill(fills: &[Fill], control: &Control<'_>) -> Result<(), Trouble> {
    reserve(fills)?;
    // Each byte is written, and then read again.
    let total = fills.iter().map(|fill| fill.size.saturating_mul(2)).sum();
    let mut meter = Meter {
        control,
        progress: Progress { done: 0, total },
    };
    for fill in fills {
        let trouble = |error| Trouble::at(&fill.temp, &error);
        let (original, text) = match &fill.source {
            Source::Link(_) => continue,
            Source::Contents(original) => (original, None),
            Source::Text(original, text) => (original, Some(text)),
        };
        let at_original = |error| Trouble::at(original, &error);
        let mut source = File::open(original).map_err(at_original)?;
        let mut options = OpenOptions::new();
        let copy = options.read(true).write(true).open(&fill.temp);
        let mut copy = copy.map_err(trouble)?;
        let written = match text {
            Some(text) => transfer(&mut text.as_slice(), &mut copy, original, &mut meter)?,
            None => transfer(&mut source, &mut copy, original, &mut meter)?,
        };
        copy.sync_all().map_err(trouble)?;
        // Read it from the drive itself.
        let _ = fadvise(&copy, 0, None, Advice::DontNeed);
        copy.rewind().map_err(trouble)?;
        let read = digest(&mut copy, &mut meter).map_err(|error| match error {
            Some(error) => trouble(error),
            None => Trouble::Stopped,
        })?;
        if read != written {
            let reason = "what was written differs from the original".to_owned();
            return Err(Trouble::file(&fill.temp, reason));
        }
        let data = source.metadata().map_err(at_original)?;
        if text.is_none() && Mark::from(&data) != fill.mark {
            let reason = "it has changed while it was copied".to_owned();
            return Err(Trouble::file(original, reason));
        }
        // Not every drive can have these, and the file is as good without them.
        let _ = user_attributes(&source, &copy);
        let _ = copy.set_permissions(Permissions::from_mode(data.mode() & 0o777));
        if let (None, Ok(modified)) = (text, data.modified()) {
            let _ = copy.set_times(FileTimes::new().set_modified(modified));
        }
    }
    Ok(())
}

struct Meter<'a> {
    control: &'a Control<'a>,
    progress: Progress,
}

impl Meter<'_> {
    /// Count bytes. Returns `false` to stop.
    fn count(&mut self, bytes: usize) -> bool {
        self.progress.done += bytes as u64;
        (self.control.progress)(self.progress);
        !self.control.stop.load(Ordering::Relaxed)
    }
}

/// Fill a block as far as there is something left. Blocks have to be the same each time, as the
/// hash can depend on how its input is split.
fn read_block(source: &mut impl Read, block: &mut [u8]) -> io::Result<usize> {
    let mut read = 0;
    while read < block.len() {
        match source.read(&mut block[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(read)
}

/// The length and hash of what was written.
fn transfer(
    source: &mut impl Read,
    copy: &mut File,
    original: &Path,
    meter: &mut Meter<'_>,
) -> Result<(u64, u64), Trouble> {
    let mut block = vec![0; BLOCK];
    let (mut length, mut hash) = (0, DefaultHasher::new());
    loop {
        let read = read_block(source, &mut block);
        let read = read.map_err(|error| Trouble::at(original, &error))?;
        if read == 0 {
            return Ok((length, hash.finish()));
        }
        hash.write(&block[..read]);
        length += read as u64;
        let written = copy.write_all(&block[..read]);
        // Until the end, the new file has a name that says nothing.
        written.map_err(|error| Trouble::at(original, &error))?;
        if !meter.count(read) {
            return Err(Trouble::Stopped);
        }
    }
}

/// The length and hash of a file. The error is `None` if this was stopped.
fn digest(file: &mut File, meter: &mut Meter<'_>) -> Result<(u64, u64), Option<io::Error>> {
    let mut block = vec![0; BLOCK];
    let (mut length, mut hash) = (0, DefaultHasher::new());
    loop {
        let read = read_block(file, &mut block).map_err(Some)?;
        if read == 0 {
            return Ok((length, hash.finish()));
        }
        hash.write(&block[..read]);
        length += read as u64;
        if !meter.count(read) {
            return Err(None);
        }
    }
}
