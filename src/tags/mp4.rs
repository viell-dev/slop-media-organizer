//! Tell sound from video in MP4 and find the tracks referenced as chapters.

mod atoms;
pub(super) mod chapters;
mod quicktime;
mod rewrite;

use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

use atoms::{Atom, invalid, one, time_field};

/// What the tracks of an MP4 file are.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Tracks {
    /// Whether there is sound.
    pub sound: bool,
    /// Whether there is a video. The pictures of the chapters of an audiobook or a podcast are none.
    pub video: bool,
}

pub(super) struct Movie {
    file: Vec<Atom>,
    complete: bool,
    moov: Atom,
    atoms: Vec<Atom>,
    tracks: Vec<Track>,
}

struct Track {
    atom: Atom,
    number: Option<u32>,
    kind: Option<[u8; 4]>,
    chapters: Vec<u32>,
    mdia: Option<Atom>,
}

impl Movie {
    fn read(reader: &mut (impl Read + Seek)) -> io::Result<Option<Self>> {
        let end = reader.seek(SeekFrom::End(0))?;
        let mut file = Vec::new();
        let mut index = None;
        let mut start = 0;
        while let Some(mut atom) = Atom::at(reader, start, end)? {
            if file.len() >= 65_536 {
                return Err(invalid());
            }
            // A partial download can have the whole index and the chapter samples.
            // Keep the part we can read, but never move data in an incomplete file.
            if atom.end > end {
                if &atom.name == b"mdat" {
                    atom.end = end;
                    file.push(atom);
                }
                break;
            }
            // Fragments have no part in identifying the tracks. There may be thousands.
            if &atom.name == b"moof" {
                break;
            }
            if &atom.name == b"moov" {
                if index.is_some() {
                    return Ok(None);
                }
                let atoms = atom.children(reader)?;
                let fragmented = atoms.iter().any(|a| &a.name == b"mvex");
                index = Some((atom, atoms));
                if fragmented {
                    break;
                }
            }
            start = atom.end;
            file.push(atom);
        }
        let Some((moov, atoms)) = index else {
            return Ok(None);
        };
        let complete = start == end;
        let tracks = atoms.iter().filter(|a| &a.name == b"trak");
        let tracks = tracks
            .map(|&a| Track::read(a, reader))
            .collect::<io::Result<_>>()?;
        Ok(Some(Self {
            file,
            complete,
            moov,
            atoms,
            tracks,
        }))
    }

    fn chapter(&self, track: &Track) -> bool {
        track
            .number
            .is_some_and(|id| self.tracks.iter().any(|t| t.chapters.contains(&id)))
    }

    pub(super) fn tracks(&self) -> Tracks {
        let mut found = Tracks::default();
        for track in &self.tracks {
            match track.kind.as_ref() {
                Some(b"soun") => found.sound = true,
                Some(b"vide") if !self.chapter(track) => found.video = true,
                _ => {}
            }
        }
        found
    }
}

impl Track {
    fn read(atom: Atom, reader: &mut (impl Read + Seek)) -> io::Result<Self> {
        let parts = atom.children(reader)?;
        let number = one(&parts, *b"tkhd")
            .map(|header| time_field(&header.bytes(reader, 256)?))
            .transpose()?;
        let mdia = one(&parts, *b"mdia");
        let mut kind = None;
        if let Some(media) = mdia
            && let Some(handler) = one(&media.children(reader)?, *b"hdlr")
            && handler.end - handler.data >= 12
        {
            atoms::seek(reader, handler.data + 8)?;
            let mut name = [0; 4];
            reader.read_exact(&mut name)?;
            kind = Some(name);
        }
        let mut chapters = Vec::new();
        if let Some(references) = one(&parts, *b"tref") {
            for reference in references
                .children(reader)?
                .iter()
                .filter(|a| &a.name == b"chap")
            {
                let bytes = reference.bytes(reader, 1 << 20)?;
                chapters.extend(bytes.as_chunks().0.iter().copied().map(u32::from_be_bytes));
            }
        }
        Ok(Self {
            atom,
            number,
            kind,
            chapters,
            mdia,
        })
    }

    fn tables(&self, reader: &mut (impl Read + Seek)) -> io::Result<[Atom; 4]> {
        let mdia = self.mdia.ok_or_else(invalid)?;
        let minf = one(&mdia.children(reader)?, *b"minf").ok_or_else(invalid)?;
        let stbl = one(&minf.children(reader)?, *b"stbl").ok_or_else(invalid)?;
        Ok([self.atom, mdia, minf, stbl])
    }
}

/// Keep the file with its index so the chapter reader uses the very same tracks.
pub(super) fn inspect(path: &Path) -> io::Result<Option<(File, Movie)>> {
    let mut file = File::open(path)?;
    let movie = match Movie::read(&mut BufReader::new(&file)) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
            ) =>
        {
            None
        }
        result => result?,
    };
    file.rewind()?;
    Ok(movie.map(|movie| (file, movie)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_small_movie_index_needs_one_read_and_no_walk_through_fragments() -> io::Result<()> {
        struct Count<'a>(Cursor<&'a [u8]>, usize);
        impl Read for Count<'_> {
            fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
                self.1 += 1;
                self.0.read(bytes)
            }
        }
        impl Seek for Count<'_> {
            fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
                self.0.seek(to)
            }
        }
        for bytes in [
            &include_bytes!("tests/chapters.m4b")[..],
            &include_bytes!("tests/fragmented.m4a")[..],
            &include_bytes!("tests/fragments-after-start.m4a")[..],
        ] {
            let mut reader = BufReader::new(Count(Cursor::new(bytes), 0));
            let movie = Movie::read(&mut reader)?.unwrap();
            assert_eq!(reader.get_ref().1, 1);
            assert!(!movie.file.iter().any(|a| &a.name == b"moof"));
        }
        Ok(())
    }
}
