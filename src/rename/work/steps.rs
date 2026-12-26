//! The single steps of a rename, each of which can be put back.

use std::{
    ffi::OsStr,
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use rustix::{
    fs::{CWD, RenameFlags, renameat_with},
    io::Errno,
};

use super::point;

/// How much the times of a file that stays the same can differ, in nanoseconds. Network drives can
/// round them once a file is written.
const TOLERANCE: u64 = 10_000_000;

/// What tells a file from another one that has its name by now.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Mark {
    pub size: u64,
    /// When it was changed, in nanoseconds since 1970.
    pub time: i64,
}

impl Mark {
    /// The mark of a file, or of a link itself.
    pub(super) fn of(path: &Path) -> io::Result<Self> {
        Ok(Self::from(&fs::symlink_metadata(path)?))
    }

    /// Whether a file can be the one with this mark.
    pub(super) fn fits(self, found: Self) -> bool {
        self.size == found.size && self.time.abs_diff(found.time) <= TOLERANCE
    }
}

/// When anything of a file has changed for the last time, also its attributes, in nanoseconds since
/// 1970. A program can give a file back the time that it had, but not this one.
pub(super) fn touched(file: &fs::Metadata) -> i64 {
    let seconds = file.ctime().saturating_mul(1_000_000_000);
    seconds.saturating_add(file.ctime_nsec())
}

/// Whether a file is still as it was with this mark, when it was [touched] last.
pub(super) fn is_same(file: &fs::Metadata, mark: Mark, then: i64) -> bool {
    let now = Mark::from(file);
    let touched = touched(file);
    let is = |time: i64| touched.abs_diff(time) <= TOLERANCE;
    // FAT and exFAT only keep the time of the contents, and give that here too.
    mark.fits(now) && (is(then) || is(now.time))
}

impl From<&fs::Metadata> for Mark {
    fn from(data: &fs::Metadata) -> Self {
        let seconds = data.mtime().saturating_mul(1_000_000_000);
        Self {
            size: data.len(),
            time: seconds.saturating_add(data.mtime_nsec()),
        }
    }
}

/// What has a path, if anything does.
pub(super) fn look(path: &Path) -> io::Result<Option<fs::Metadata>> {
    use io::ErrorKind::{InvalidFilename, NotADirectory, NotFound};
    match fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(error) if matches!(error.kind(), NotFound | NotADirectory | InvalidFilename) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// A file or folder that gets another path on its drive.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Rename {
    pub from: PathBuf,
    pub to: PathBuf,
    /// What the file is known by. Folders have none, as they change with what is in them.
    pub mark: Option<Mark>,
}

impl Rename {
    pub(super) fn make(&self) -> io::Result<()> {
        rename(&self.from, &self.to)
    }

    /// The path of it that says something to the user.
    pub(super) fn known(&self) -> &Path {
        if is_own_name(&self.to) {
            &self.from
        } else {
            &self.to
        }
    }

    /// Put it back, if it was made. Returns `false` if it is in neither place.
    ///
    /// What has the old path shows whether it was made. Within one [stage](super::journal::Stage),
    /// no other step puts anything there.
    pub(super) fn put_back(&self) -> io::Result<bool> {
        let ours = is_own_name(&self.to);
        let found = look(&self.to)?;
        if look(&self.from)?.is_some() {
            if ours && found.is_some() {
                // Another program has written this file anew. The old one is not to stay hidden.
                put_beside(&self.to, &self.from)?;
            }
            return Ok(true);
        }
        let Some(found) = found else {
            return Ok(false);
        };
        let fits = |mark: Mark| mark.fits(Mark::from(&found));
        if !ours && !self.mark.is_none_or(fits) {
            return Ok(false);
        }
        if let Some(folder) = self.from.parent() {
            fs::create_dir_all(folder)?;
        }
        rename(&self.to, &self.from)?;
        Ok(true)
    }
}

/// How the names start that nothing else has. They are hidden.
const OWN: &str = ".rename-";

/// A name that nothing else has, by a random number and one that counts them.
pub(super) fn own_name(random: u64, count: usize) -> String {
    format!("{OWN}{random:016x}-{count}")
}

pub(super) fn is_own_name(path: &Path) -> bool {
    let name = path.file_name().map(OsStr::as_encoded_bytes);
    name.is_some_and(|name| name.starts_with(OWN.as_bytes()))
}

/// Give a file the name of another one with a number after it.
fn put_beside(file: &Path, other: &Path) -> io::Result<()> {
    let mut count = 2;
    loop {
        let mut name = other.file_stem().unwrap_or_default().to_owned();
        name.push(format!(" ({count})"));
        if let Some(extension) = other.extension() {
            name.push(".");
            name.push(extension);
        }
        match rename(file, &other.with_file_name(name)) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => count += 1,
            result => return result,
        }
    }
}

/// Give something another path on its drive, where nothing is yet.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    point("rename");
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // Some network drives cannot look and rename in one go. Only another program that takes the
        // same name in between would lose its file.
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
            if look(to)?.is_some() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        result => Ok(result?),
    }
}
