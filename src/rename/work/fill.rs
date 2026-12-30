//! Writing files to other drives, and comparing them with the originals.

use std::{
    collections::HashMap,
    fs::{File, FileTimes, OpenOptions},
    hash::{DefaultHasher, Hasher},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::SystemTime,
};

use super::{
    Control, Progress, Trouble, point,
    steps::{Mark, touched},
};
use crate::{
    rename::{existing, parent, system},
    stat::Stat,
    tr,
};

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

impl Fill {
    /// Where it is written. Its name there says nothing to the user.
    fn folder(&self) -> &Path {
        parent(&self.temp)
    }

    /// Check that nothing has happened to the original since it was `written`. That includes what
    /// keeps the time of the file as it was, as some tag editors do.
    pub(super) fn check_original(&self, written: &Written) -> Result<(), Trouble> {
        let (Source::Contents(original) | Source::Text(original, _)) = &self.source else {
            return Ok(());
        };
        let found = Stat::at(original).map_err(|error| Trouble::at(original, &error))?;
        if self.mark.fits(Mark::from(&found)) && written.touched == Some(touched(&found)) {
            Ok(())
        } else {
            Err(Trouble::changed(original))
        }
    }
}

/// A file that was written.
pub(super) struct Written {
    /// What it is like, once it is known to be the same as its original.
    pub mark: Mark,
    /// When its original was changed in any way for the last time, if it has one.
    touched: Option<i64>,
}

/// A drive as it is mounted. A file can only be renamed within one.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Drive(u64, u64);

impl Drive {
    /// The drive of a folder, or the one that it would be on.
    pub(super) fn of(folder: &Path) -> io::Result<Self> {
        let folder = existing(folder);
        Ok(Self(number(folder)?, system::mount(folder)))
    }
}

/// The number of the drive that a folder is on.
fn number(folder: &Path) -> io::Result<u64> {
    #[cfg(all(test, windows))]
    if let Some(number) = super::tests::number(folder) {
        return Ok(number);
    }
    Ok(Stat::at(folder)?.id.0)
}

/// Check that every drive has enough space for its files.
pub(super) fn check_space(fills: &[Fill]) -> Result<(), Trouble> {
    let mut drives = HashMap::<Drive, (u64, &Path)>::new();
    for fill in fills {
        let folder = existing(fill.folder());
        let drive = Drive::of(folder).map_err(|error| Trouble::at(folder, &error))?;
        let (needed, _) = drives.entry(drive).or_insert((0, folder));
        *needed = needed.saturating_add(fill.size);
    }
    for (needed, folder) in drives.into_values() {
        if let Some(left) = system::left(folder).filter(|left| *left < needed) {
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
        let trouble = |error| Trouble::at(fill.folder(), &error);
        point("write");
        let (original, rewritten) = match &fill.source {
            Source::Link(link) => {
                system::symlink(link, &fill.temp).map_err(trouble)?;
                continue;
            }
            Source::Contents(original) => (original, false),
            Source::Text(original, _) => (original, true),
        };
        let source = File::open(original).map_err(|error| Trouble::at(original, &error))?;
        let file = system::create(&fill.temp, (&source, original), rewritten);
        let file = file.map_err(trouble)?;
        if fill.size == 0 {
            continue;
        }
        system::reserve(&file, fill.size).map_err(trouble)?;
    }
    Ok(())
}

/// Write all files, and compare them.
pub(super) fn fill(fills: &[Fill], control: &Control<'_>) -> Result<Vec<Written>, Trouble> {
    reserve(fills)?;
    // Each byte is written, and then read again.
    let total = fills.iter().map(|fill| fill.size.saturating_mul(2)).sum();
    let mut meter = Meter {
        control,
        progress: Progress { done: 0, total },
    };
    let mut done = Vec::with_capacity(fills.len());
    for fill in fills {
        let trouble = |error| Trouble::at(fill.folder(), &error);
        let (original, text) = match &fill.source {
            Source::Link(_) => {
                done.push(Written {
                    mark: Mark::of(&fill.temp).map_err(trouble)?,
                    touched: None,
                });
                continue;
            }
            Source::Contents(original) => (original, None),
            Source::Text(original, text) => (original, Some(text)),
        };
        let at_original = |error| Trouble::at(original, &error);
        let mut source = File::open(original).map_err(at_original)?;
        let before = touched(&Stat::of(&source).map_err(at_original)?);
        let copy = OpenOptions::new().write(true).open(&fill.temp);
        let mut copy = copy.map_err(trouble)?;
        let written = match text {
            Some(text) => transfer(&mut text.as_slice(), &mut copy, original, &mut meter)?,
            None => transfer(&mut source, &mut copy, original, &mut meter)?,
        };
        copy.sync_all().map_err(trouble)?;
        drop(copy);
        let mut copy = system::reopen(&fill.temp).map_err(trouble)?;
        let read = digest(&mut copy, &mut meter).map_err(|error| match error {
            Some(error) => trouble(error),
            None => Trouble::Stopped,
        })?;
        if read != written {
            let reason = tr!(
                // Translators: In “{path}: {reason}. Nothing was changed.” “it” is the original file.
                "its copy on the other drive differs from it"
            )
            .to_owned();
            return Err(Trouble::file(original, reason));
        }
        let found = Stat::of(&source).map_err(at_original)?;
        if !fill.mark.fits(Mark::from(&found)) {
            return Err(Trouble::changed(original));
        }
        let kept = system::keep_attributes((&source, original), (&copy, &fill.temp));
        kept.map_err(at_original)?;
        // The time that a network drive gives a file by itself can change later.
        let modified = match text {
            Some(_) => Ok(SystemTime::now()),
            None => source.metadata().and_then(|data| data.modified()),
        };
        if let Ok(modified) = modified {
            let _ = copy.set_times(FileTimes::new().set_modified(modified));
        }
        // Once it is closed, a network drive can give it another time for a moment.
        let written = Stat::of(&copy).map_err(trouble)?;
        done.push(Written {
            mark: Mark::from(&written),
            touched: Some(before),
        });
    }
    Ok(done)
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
