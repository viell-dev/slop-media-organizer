//! Resize chapter data in an ordinary, unfragmented audio file. All positions are those before
//! the edit. Fix sizes and chunk addresses there, then replace the ranges from the end back.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, BufReader},
    ops::Range,
};

use super::{
    Atom, Movie,
    atoms::{invalid, word},
};
use crate::tags::position::{Positioned, replace};

pub(super) struct Edit {
    pub range: Range<u64>,
    pub bytes: Vec<u8>,
    pub parents: Vec<Atom>,
    /// Old sample starts in order and how far the titles before each one move it.
    pub samples: Vec<(u64, i64)>,
}

impl Edit {
    fn difference(&self) -> io::Result<i64> {
        (self.bytes.len() as u64)
            .checked_signed_diff(self.range.end - self.range.start)
            .ok_or_else(invalid)
    }
}

/// A table of 32- or 64-bit chunk addresses.
pub(super) struct Offsets {
    pub atom: Atom,
    pub width: usize,
    pub values: Vec<u64>,
}

impl Offsets {
    pub fn read(reader: &mut BufReader<&File>, atoms: &[Atom]) -> io::Result<Self> {
        let mut offsets = atoms
            .iter()
            .filter(|a| matches!(&a.name, b"stco" | b"co64"));
        let atom = *offsets.next().ok_or_else(invalid)?;
        let width = if &atom.name == b"stco" { 4 } else { 8 };
        let data = atom.bytes(reader, 64 << 20)?;
        let count = word(&data, 4)? as usize;
        if offsets.next().is_some() || data.len() != 8 + count * width {
            return Err(invalid());
        }
        let values = data[8..]
            .chunks_exact(width)
            .map(|offset| {
                let mut long = [0; 8];
                long[8 - width..].copy_from_slice(offset);
                u64::from_be_bytes(long)
            })
            .collect();
        Ok(Self {
            atom,
            width,
            values,
        })
    }

    fn shifted(&self, edits: &[Edit]) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        for &position in &self.values {
            let mut moved = position;
            for edit in edits {
                let shift = if position >= edit.range.end {
                    edit.difference()?
                } else if position > edit.range.start {
                    // A text track can have a separate chunk for each chapter. Only
                    // addresses at known sample boundaries can move inside the edit.
                    let index = edit
                        .samples
                        .binary_search_by_key(&position, |&(at, _)| at)
                        .map_err(|_| invalid())?;
                    edit.samples[index].1
                } else {
                    continue;
                };
                moved = moved.checked_add_signed(shift).ok_or_else(invalid)?;
            }
            if self.width == 4 {
                bytes.extend(u32::try_from(moved).map_err(|_| invalid())?.to_be_bytes());
            } else {
                bytes.extend(moved.to_be_bytes());
            }
        }
        Ok(bytes)
    }
}

impl Movie {
    pub(super) fn ordinary(&self) -> bool {
        // Relative offsets in fragments, encryption tables and compressed indexes need a
        // different writer. Do not move any of their data.
        self.complete
            && !self.file.iter().any(|a| {
                !matches!(
                    &a.name,
                    b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip"
                )
            })
            && !self
                .atoms
                .iter()
                .any(|a| matches!(&a.name, b"cmov" | b"mvex"))
    }

    pub(super) fn write(&self, file: &File, mut edits: Vec<Edit>) -> io::Result<()> {
        if !self.ordinary() {
            return Err(invalid());
        }
        let mut reader = BufReader::new(file);
        let mut patches = Vec::new();
        for track in &self.tracks {
            let [_, _, _, table] = track.tables(&mut reader)?;
            let atoms = table.children(&mut reader)?;
            if atoms.iter().any(|a| &a.name == b"saio") {
                return Err(invalid());
            }
            let offsets = Offsets::read(&mut reader, &atoms)?;
            for edit in &edits {
                if edit.samples.is_empty() || self.chapter(track) && track.kind == Some(*b"text") {
                    continue;
                }
                if offsets.values.iter().any(|&p| edit.range.contains(&p)) {
                    return Err(invalid());
                }
                if edit.parents.iter().any(|a| a.data < edit.range.start) {
                    super::quicktime::check_overlap(
                        &mut reader,
                        &atoms,
                        &offsets.values,
                        &edit.range,
                    )?;
                }
            }
            patches.push((offsets.atom.data + 8, offsets.shifted(&edits)?));
        }
        let mut sizes = BTreeMap::new();
        for edit in &edits {
            for atom in &edit.parents {
                let key = (atom.start, atom.data - atom.start);
                let size = sizes.entry(key).or_insert(atom.end - atom.start);
                *size = size
                    .checked_add_signed(edit.difference()?)
                    .ok_or_else(invalid)?;
            }
        }
        for ((at, header), size) in sizes {
            if header == 16 {
                patches.push((at + 8, size.to_be_bytes().to_vec()));
            } else {
                let size = u32::try_from(size).map_err(|_| invalid())?;
                patches.push((at, size.to_be_bytes().to_vec()));
            }
        }
        for (at, bytes) in patches {
            file.write_all_at(&bytes, at)?;
        }
        edits.sort_unstable_by_key(|edit| std::cmp::Reverse(edit.range.start));
        for edit in edits {
            replace(file, edit.range, &edit.bytes)?;
        }
        Ok(())
    }
}
