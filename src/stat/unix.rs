//! Files by their device and inode number.

use std::{
    fs::{File, Metadata},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
};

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

fn read(stat: &Metadata) -> Stat {
    Stat {
        id: (stat.dev(), stat.ino()),
        size: stat.len(),
        modified: (stat.mtime(), stat.mtime_nsec()),
        changed: (stat.ctime(), stat.ctime_nsec()),
        links: stat.nlink(),
    }
}
