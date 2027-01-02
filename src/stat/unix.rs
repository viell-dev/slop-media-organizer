//! Files by their device and inode number.

use std::{
    fs::{File, Metadata},
    io,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

use rustix::fs::OFlags;

use super::Stat;

pub(super) fn of(file: &File) -> io::Result<Stat> {
    file.metadata().map(|stat| read(&stat))
}

pub(super) fn at(path: &Path) -> io::Result<Stat> {
    path.metadata().map(|stat| read(&stat))
}

pub(super) fn itself(path: &Path) -> io::Result<Stat> {
    path.symlink_metadata().map(|stat| read(&stat))
}

pub(super) fn now(path: &Path) -> io::Result<Stat> {
    let stat = open(path)?.metadata()?;
    if !stat.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(read(&stat))
}

/// Have the drive open a file, but no link.
fn open(path: &Path) -> io::Result<File> {
    // A pipe would wait for another program. If a program here has a file on a network drive open,
    // such as the player, Linux shares its handle without asking the drive, even if the file is
    // about to go. It only does that for programs that agree on `SYNC`, which changes nothing else
    // for a file that is only read.
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::SYNC;
    let mut options = File::options();
    options.read(true).custom_flags(flags.bits().cast_signed());
    options.open(path)
}

fn read(stat: &Metadata) -> Stat {
    Stat {
        id: (stat.dev(), stat.ino()),
        size: stat.len(),
        modified: (stat.mtime(), stat.mtime_nsec()),
        changed: (stat.ctime(), stat.ctime_nsec()),
        links: stat.nlink(),
    }
}

#[cfg(test)]
mod tests {
    use rustix::fs::fcntl_getfl;

    use super::*;

    /// There is no network drive here to see what comes of it: a song that is about to go would
    /// count as there.
    #[test]
    fn no_handle_of_another_program_answers_for_the_drive() -> io::Result<()> {
        let file = tempfile::NamedTempFile::new()?;
        assert!(fcntl_getfl(open(file.path())?)?.contains(OFlags::SYNC));
        Ok(())
    }
}
