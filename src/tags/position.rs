//! Reading and writing at given positions of a file.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    ops::Range,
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

/// Put bytes in the place of a part of a file, and move what follows.
///
/// It moves from the far end when growing and the near end when shrinking, so the unread
/// part of the file stays intact even if the two ranges overlap.
pub(super) fn replace(file: &File, old: Range<u64>, bytes: &[u8]) -> io::Result<()> {
    let end = old.start + bytes.len() as u64;
    if end != old.end {
        let mut chunk = vec![0; 1 << 20];
        let tail = file.metadata()?.len() - old.end;
        let mut left = tail;
        while left > 0 {
            let len = chunk.len().min(usize::try_from(left).unwrap_or(usize::MAX));
            let offset = if end > old.end {
                left - len as u64
            } else {
                tail - left
            };
            file.read_exact_at(&mut chunk[..len], old.end + offset)?;
            file.write_all_at(&chunk[..len], end + offset)?;
            left -= len as u64;
        }
        file.set_len(end + tail)?;
    }
    file.write_all_at(bytes, old.start)
}
