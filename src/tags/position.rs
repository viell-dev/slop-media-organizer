//! Reading and writing at given positions of a file.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
};

/// What the standard library has for Unix, in a form that Windows has as well. It leaves the
/// position from which the file is read otherwise wherever it ends.
pub(super) trait Positioned {
    fn read_exact_at(&self, bytes: &mut [u8], position: u64) -> io::Result<()>;

    fn write_all_at(&self, bytes: &[u8], position: u64) -> io::Result<()>;
}

impl Positioned for File {
    fn read_exact_at(&self, bytes: &mut [u8], position: u64) -> io::Result<()> {
        let mut file = self;
        file.seek(SeekFrom::Start(position))?;
        file.read_exact(bytes)
    }

    fn write_all_at(&self, bytes: &[u8], position: u64) -> io::Result<()> {
        let mut file = self;
        file.seek(SeekFrom::Start(position))?;
        file.write_all(bytes)
    }
}
