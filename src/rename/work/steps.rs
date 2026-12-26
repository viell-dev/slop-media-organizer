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

/// How much the times of a file can differ, in nanoseconds. Some drives only keep every other
/// second.
const TOLERANCE: u64 = 2_000_000_000;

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
    use io::ErrorKind::{NotADirectory, NotFound};
    match fs::symlink_metadata(path) {
        Ok(found) => Ok(Some(found)),
        Err(error) if matches!(error.kind(), NotFound | NotADirectory) => Ok(None),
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

    /// Put it back, if it was made. Returns `false` if it is in neither place.
    ///
    /// None of the other steps can have put something at the old path: each is put back before the
    /// ones it came after, and none replaces anything.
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

fn is_own_name(path: &Path) -> bool {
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
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // Some network drives cannot look and rename in one go.
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
            if look(to)?.is_some() {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        result => Ok(result?),
    }
}
