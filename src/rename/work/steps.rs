//! The single steps of a rename, each of which can be put back.

use std::{
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
};

use super::{super::system, parent, point};
use crate::{issues::is_in_use, stat::Stat};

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
        Ok(Self::from(&Stat::itself(path)?))
    }

    /// Whether a file can be the one with this mark.
    pub(super) fn fits(self, found: Self) -> bool {
        self.size == found.size && self.time.abs_diff(found.time) <= TOLERANCE
    }
}

/// When anything of a file has changed for the last time, also its attributes, in nanoseconds since
/// 1970. A program can give a file back the time that it had, but not this one.
pub(super) fn touched(file: &Stat) -> i64 {
    since_epoch(file.changed)
}

fn since_epoch((seconds, nanoseconds): (i64, i64)) -> i64 {
    let seconds = seconds.saturating_mul(1_000_000_000);
    seconds.saturating_add(nanoseconds)
}

/// Whether a file is still as it was with this mark, when it was [touched] last.
pub(super) fn is_same(file: &Stat, mark: Mark, then: i64) -> bool {
    let now = Mark::from(file);
    let touched = touched(file);
    let is = |time: i64| touched.abs_diff(time) <= TOLERANCE;
    // FAT and exFAT only keep the time of the contents, and give that here too.
    mark.fits(now) && (is(then) || is(now.time))
}

impl From<&Stat> for Mark {
    fn from(file: &Stat) -> Self {
        Self {
            size: file.size,
            time: since_epoch(file.modified),
        }
    }
}

/// What has a path, if anything does.
pub(super) fn look(path: &Path) -> io::Result<Option<Stat>> {
    use io::ErrorKind::{InvalidFilename, NotADirectory, NotFound};
    match Stat::itself(path) {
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

    /// The path to name if it fails with this. What a program uses is still in its old place.
    pub(super) fn blamed(&self, error: &io::Error) -> &Path {
        if is_in_use(error) && !is_own_name(&self.from) {
            &self.from
        } else {
            self.known()
        }
    }

    /// Whether this is the second step of giving a folder other capitals, from a name that nothing
    /// else has.
    pub(super) fn recases(&self) -> bool {
        self.mark.is_none() && is_own_name(&self.from)
    }

    /// Whether a folder keeps its old capitals after this error in the first step. Windows does not
    /// rename a folder while a program uses something in it, and all files can have their new names
    /// nevertheless.
    pub(super) fn can_stay(&self, error: &io::Error) -> bool {
        let denied = error.kind() == io::ErrorKind::PermissionDenied || is_in_use(error);
        cfg!(windows) && denied && self.mark.is_none() && is_own_name(&self.to)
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
                // Another program has written this file anew. The old one is to be found.
                put_beside(&self.to, &self.from)?;
            }
            return Ok(true);
        }
        let Some(found) = found else {
            return Ok(false);
        };
        if self.recases() && !is_spelled(&self.to)? {
            // It still has its old capitals.
            return Ok(false);
        }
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

/// Whether something has this name with the same capitals. Some drives find it by others too.
pub(super) fn is_spelled(path: &Path) -> io::Result<bool> {
    let mut items = fs::read_dir(parent(path))?;
    let name = path.file_name();
    Ok(items.any(|item| item.is_ok_and(|item| Some(&*item.file_name()) == name)))
}

/// How the names start that nothing else has. If they had a dot, a Samba server would hide the files
/// from Windows, and they would stay hidden under their next name.
pub const HALFWAY: &str = "~rename-";

/// How they started in earlier versions, which can have left a rename that is to be put back.
const OLD: &str = ".rename-";

/// A name that nothing else has, by a random number and one that counts them.
pub(super) fn own_name(random: u64, count: usize) -> String {
    format!("{HALFWAY}{random:016x}-{count}")
}

/// Whether a name was made by [`own_name`], and not by the user.
pub(super) fn is_own_name(path: &Path) -> bool {
    let name = path.file_name().and_then(OsStr::to_str);
    let own = name.and_then(|name| {
        name.strip_prefix(HALFWAY)
            .or_else(|| name.strip_prefix(OLD))
    });
    let Some((random, count)) = own.and_then(|own| own.split_once('-')) else {
        return false;
    };
    random.len() == 16
        && random.bytes().all(|digit| digit.is_ascii_hexdigit())
        && count.parse::<usize>().is_ok()
}

/// Give a file its name back with a number after it if something else has it now.
fn put_beside(file: &Path, other: &Path) -> io::Result<()> {
    // A share can still remember the old spelling after we moved the folder out of the way.
    #[cfg(not(windows))]
    {
        point("rename");
        match crate::tags::save::rename_if_gone(file, other) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            result => return result,
        }
    }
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
    system::rename(from, to)
}
