//! The text track named by the sound track's chap reference. The samples have a two-byte
//! title length and may have other data, such as a text encoding box, after the title.

use std::{
    fs::File,
    io::{self, BufReader},
    ops::Range,
};

use super::{
    Atom, Movie, Track,
    atoms::{invalid, one, time_field, word},
    rewrite::{Edit, Offsets},
};
use crate::{
    subtracks::{
        Position, SongEdits, Songs,
        chapters::{title, titled},
    },
    tags::position::Positioned,
};

type Reader<'a> = BufReader<&'a File>;

pub(super) struct Text {
    pub songs: Songs,
    sizes: Atom,
    parents: Vec<Atom>,
    samples: Vec<Range<u64>>,
}

fn starts(data: &[u8], rate: u32, count: usize) -> io::Result<Vec<Position>> {
    let mut time = 0_u64;
    let mut starts = Vec::new();
    if rate == 0 || data.len() != 8 + 8 * word(data, 4)? as usize {
        return Err(invalid());
    }
    for run in data[8..].as_chunks::<8>().0 {
        let n = word(run, 0)? as usize;
        let length = word(run, 4)?;
        if length == 0 || n > count - starts.len() {
            return Err(invalid());
        }
        for _ in 0..n {
            starts.push(Position::ticks(time, rate));
            time += u64::from(length);
        }
    }
    if starts.len() != count {
        return Err(invalid());
    }
    Ok(starts)
}

/// Visit each chunk at its file position with the sample numbers that belong to it.
fn each_chunk(
    chunks: &[u8],
    positions: &[u64],
    count: usize,
    mut visit: impl FnMut(u64, Range<usize>) -> io::Result<()>,
) -> io::Result<()> {
    if chunks.len() != 8 + 12 * word(chunks, 4)? as usize {
        return Err(invalid());
    }
    let mut runs = chunks[8..].as_chunks::<12>().0.iter().copied().peekable();
    let mut first = 0;
    let mut per_chunk = 0;
    for (number, &position) in (1..).zip(positions) {
        if let Some(run) = runs.peek()
            && word(run, 0)? == number
        {
            if word(run, 8)? != 1 {
                return Err(invalid());
            }
            per_chunk = word(run, 4)? as usize;
            runs.next();
        }
        if per_chunk == 0 || per_chunk > count - first {
            return Err(invalid());
        }
        visit(position, first..first + per_chunk)?;
        first += per_chunk;
    }
    if runs.next().is_some() || first != count {
        return Err(invalid());
    }
    Ok(())
}

/// When the titles follow the audio in the same `mdat`, even a chunk that starts
/// before the titles could overlap them. Check its length before replacing any bytes.
pub(super) fn check_overlap(
    reader: &mut Reader<'_>,
    atoms: &[Atom],
    positions: &[u64],
    titles: &Range<u64>,
) -> io::Result<()> {
    let mut table = |name| {
        one(atoms, name)
            .ok_or_else(invalid)?
            .bytes(reader, 64 << 20)
    };
    let sizes = table(*b"stsz")?;
    let fixed = word(&sizes, 4)?;
    let count = word(&sizes, 8)? as usize;
    each_chunk(&table(*b"stsc")?, positions, count, |position, samples| {
        let length = if fixed == 0 {
            samples
                .map(|i| word(&sizes, 12 + i * 4).map(u64::from))
                .sum::<io::Result<u64>>()?
        } else {
            u64::from(fixed) * samples.len() as u64
        };
        if position < titles.end && position.checked_add(length).ok_or_else(invalid)? > titles.start
        {
            return Err(invalid());
        }
        Ok(())
    })
}

fn samples(sizes: &[u8], chunks: &[u8], positions: &[u64]) -> io::Result<Vec<Range<u64>>> {
    let fixed = word(sizes, 4)?;
    let count = word(sizes, 8)? as usize;
    if !(2..=65_535).contains(&count) {
        return Err(invalid());
    }
    let mut result = Vec::new();
    let mut total = 0_u64;
    let mut previous_end = 0;
    each_chunk(chunks, positions, count, |position, samples| {
        if position < previous_end {
            return Err(invalid());
        }
        let mut start = position;
        for i in samples {
            let size = if fixed == 0 {
                word(sizes, 12 + i * 4)?
            } else {
                fixed
            };
            let end = start.checked_add(u64::from(size)).ok_or_else(invalid)?;
            total += u64::from(size);
            if total > 16 << 20 {
                return Err(invalid());
            }
            result.push(start..end);
            start = end;
        }
        previous_end = start;
        Ok(())
    })?;
    Ok(result)
}

fn sample(file: &File, range: &Range<u64>) -> io::Result<(Vec<u8>, usize)> {
    let len = usize::try_from(range.end - range.start).map_err(|_| invalid())?;
    if !(2..=1 << 20).contains(&len) {
        return Err(invalid());
    }
    let mut bytes = vec![0; len];
    file.read_exact_at(&mut bytes, range.start)?;
    let end = 2 + usize::from(u16::from_be_bytes([bytes[0], bytes[1]]));
    if end > len {
        return Err(invalid());
    }
    Ok((bytes, end))
}

/// Only an unshifted, normal-speed edit plays at the times from the sample table.
fn check_timeline(track: &Track, reader: &mut Reader<'_>) -> io::Result<()> {
    for atom in track.atom.children(reader)? {
        if &atom.name != b"edts" {
            continue;
        }
        let list = one(&atom.children(reader)?, *b"elst").ok_or_else(invalid)?;
        let data = list.bytes(reader, 32)?;
        let start = match data.first() {
            Some(0) if data.len() == 20 => 12,
            Some(1) if data.len() == 28 => 16,
            _ => return Err(invalid()),
        };
        let rate = data.len() - 4;
        if word(&data, 4)? != 1
            || data[start..rate].iter().any(|&b| b != 0)
            || word(&data, rate)? != 1 << 16
        {
            return Err(invalid());
        }
    }
    Ok(())
}

impl Text {
    pub fn read(movie: &Movie, reader: &mut Reader<'_>, track: &Track) -> io::Result<Self> {
        check_timeline(track, reader)?;
        let parents = track.tables(reader)?;
        let [_, media, _, table] = parents;
        let header = one(&media.children(reader)?, *b"mdhd").ok_or_else(invalid)?;
        let rate = time_field(&header.bytes(reader, 128)?)?;
        let atoms = table.children(reader)?;
        let item = |name| one(&atoms, name).ok_or_else(invalid);
        let description = item(*b"stsd")?.bytes(reader, 1 << 20)?;
        if atoms.iter().any(|a| &a.name == b"ctts")
            || word(&description, 4)? != 1
            || description.get(12..16) != Some(b"text")
        {
            return Err(invalid());
        }
        let sizes = item(*b"stsz")?;
        let offsets = Offsets::read(reader, &atoms)?;
        let samples = samples(
            &sizes.bytes(reader, 1 << 20)?,
            &item(*b"stsc")?.bytes(reader, 1 << 20)?,
            &offsets.values,
        )?;
        let times = starts(
            &item(*b"stts")?.bytes(reader, 1 << 20)?,
            rate,
            samples.len(),
        )?;
        let mut songs = Songs::default();
        for (start, range) in times.into_iter().zip(&samples) {
            if !movie
                .file
                .iter()
                .any(|a| &a.name == b"mdat" && a.data <= range.start && range.end <= a.end)
            {
                return Err(invalid());
            }
            let (bytes, end) = sample(reader.get_ref(), range)?;
            let text = str::from_utf8(&bytes[2..end]).map_err(|_| invalid())?;
            songs.songs.push(titled(start, text));
        }
        let parents = [movie.moov]
            .into_iter()
            .chain(parents)
            .chain([sizes])
            .collect();
        Ok(Self {
            songs,
            sizes,
            parents,
            samples,
        })
    }

    pub fn changes(&self, movie: &Movie, file: &File, edits: &SongEdits) -> io::Result<Vec<Edit>> {
        // FFmpeg puts the titles before the sound. mp4chaps can give them an atom of
        // their own or place them after the sound. Keep the samples together in one edit.
        let first = self.samples.first().ok_or_else(invalid)?.start;
        let last = self.samples.last().ok_or_else(invalid)?.end;
        let media = movie
            .file
            .iter()
            .find(|a| {
                &a.name == b"mdat"
                    && (a.data == first || a.end == last)
                    && a.data <= first
                    && last <= a.end
            })
            .ok_or_else(invalid)?;
        let mut bytes = Vec::new();
        let mut samples = Vec::new();
        let mut sizes = vec![0; 8];
        sizes.extend(
            u32::try_from(self.samples.len())
                .map_err(|_| invalid())?
                .to_be_bytes(),
        );
        let mut end = first;
        for (number, range) in (1..).zip(&self.samples) {
            if range.start != end {
                return Err(invalid());
            }
            end = range.end;
            let (old, tail) = sample(file, range)?;
            let start = bytes.len();
            let shift = (start as u64)
                .checked_signed_diff(range.start - first)
                .ok_or_else(invalid)?;
            samples.push((range.start, shift));
            if let Some(text) = title(edits, number) {
                bytes.extend(
                    u16::try_from(text.len())
                        .map_err(|_| invalid())?
                        .to_be_bytes(),
                );
                bytes.extend(text.as_bytes());
                bytes.extend(&old[tail..]);
            } else {
                bytes.extend(old);
            }
            sizes.extend(
                u32::try_from(bytes.len() - start)
                    .map_err(|_| invalid())?
                    .to_be_bytes(),
            );
        }
        Ok(vec![
            Edit {
                range: first..end,
                bytes,
                parents: vec![*media],
                samples,
            },
            Edit {
                range: self.sizes.content(),
                bytes: sizes,
                parents: self.parents.clone(),
                samples: Vec::new(),
            },
        ])
    }
}
