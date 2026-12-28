//! Bounded reads of the atoms that describe a movie and its tracks.

use std::{
    io::{self, Read, Seek},
    ops::Range,
};

#[derive(Clone, Copy, Debug)]
pub(super) struct Atom {
    pub name: [u8; 4],
    pub start: u64,
    pub data: u64,
    pub end: u64,
}

pub(super) fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// Seeking from the start discards even bytes that are already in the buffer.
pub(super) fn seek(reader: &mut impl Seek, at: u64) -> io::Result<()> {
    let by = at
        .checked_signed_diff(reader.stream_position()?)
        .ok_or_else(invalid)?;
    reader.seek_relative(by)
}

impl Atom {
    pub fn at(reader: &mut (impl Read + Seek), start: u64, end: u64) -> io::Result<Option<Self>> {
        if end - start < 8 {
            return Ok(None);
        }
        seek(reader, start)?;
        let mut header = [0; 8];
        reader.read_exact(&mut header)?;
        let [a, b, c, d, name @ ..] = header;
        let (size, head) = match u32::from_be_bytes([a, b, c, d]) {
            0 => (end - start, 8),
            1 if end - start < 16 => return Ok(None),
            1 => {
                let mut wide = [0; 8];
                reader.read_exact(&mut wide)?;
                (u64::from_be_bytes(wide), 16)
            }
            size => (u64::from(size), 8),
        };
        Ok((size >= head).then(|| Self {
            name,
            start,
            data: start + head,
            end: start.saturating_add(size),
        }))
    }

    pub fn content(self) -> Range<u64> {
        self.data..self.end
    }

    pub fn bytes(self, reader: &mut (impl Read + Seek), limit: usize) -> io::Result<Vec<u8>> {
        let size = usize::try_from(self.end - self.data).map_err(|_| invalid())?;
        if size > limit {
            return Err(invalid());
        }
        seek(reader, self.data)?;
        let mut bytes = vec![0; size];
        reader.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    pub fn children(self, reader: &mut (impl Read + Seek)) -> io::Result<Vec<Self>> {
        let mut atoms = Vec::new();
        let mut start = self.data;
        while self.end - start >= 8 {
            if atoms.len() >= 65_536 {
                return Err(invalid());
            }
            let atom = Self::at(reader, start, self.end)?.ok_or_else(invalid)?;
            if atom.end > self.end {
                return Err(invalid());
            }
            start = atom.end;
            atoms.push(atom);
        }
        Ok(atoms)
    }
}

pub(super) fn one(atoms: &[Atom], name: [u8; 4]) -> Option<Atom> {
    unique(atoms, name).ok().flatten()
}

/// For optional atoms where a duplicate must not look like a missing atom.
pub(super) fn unique(atoms: &[Atom], name: [u8; 4]) -> io::Result<Option<Atom>> {
    let mut matching = atoms.iter().filter(|atom| atom.name == name);
    let first = matching.next().copied();
    matching
        .next()
        .is_none()
        .then_some(first)
        .ok_or_else(invalid)
}

pub(super) fn word(bytes: &[u8], at: usize) -> io::Result<u32> {
    let word = bytes
        .get(at..)
        .and_then(|b| b.first_chunk())
        .ok_or_else(invalid)?;
    Ok(u32::from_be_bytes(*word))
}

pub(super) fn time_field(bytes: &[u8]) -> io::Result<u32> {
    let at = match bytes.first() {
        Some(0) => 12,
        Some(1) => 20,
        _ => return Err(invalid()),
    };
    word(bytes, at)
}
