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
    // A pipe would wait for another program.
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let mut options = File::options();
    options.read(true).custom_flags(flags.bits().cast_signed());
    let stat = options.open(path)?.metadata()?;
    if !stat.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(read(&stat))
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
