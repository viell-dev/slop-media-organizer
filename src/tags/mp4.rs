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

struct Movie {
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
        let (file, complete) = Atom::file(reader, end)?;
        let Some(moov) = one(&file, *b"moov") else {
            return Ok(None);
        };
        let atoms = moov.children(reader)?;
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
            reader.seek(SeekFrom::Start(handler.data + 8))?;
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

/// Look for the tracks of an MP4 file. One without a list of them, or with a broken one, has none.
pub(crate) fn tracks(path: &Path) -> io::Result<Tracks> {
    let file = File::open(path)?;
    let movie = match Movie::read(&mut BufReader::new(file)) {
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
    let mut found = Tracks::default();
    if let Some(movie) = movie {
        for track in &movie.tracks {
            match track.kind.as_ref() {
                Some(b"soun") => found.sound = true,
                Some(b"vide") if !movie.chapter(track) => found.video = true,
                _ => {}
            }
        }
    }
    Ok(found)
}
