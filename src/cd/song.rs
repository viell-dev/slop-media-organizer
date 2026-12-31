//! A song of a CD as the bytes of a WAV file, for what wants to read one, such as the player.

use std::{
    io::{self, BufRead, Read, Seek, SeekFrom},
    path::Path,
    time::{Duration, Instant},
};

use super::{
    AT_ONCE, Contents, Drive, FRAMES, Frame, SECTOR, Source, Track, emphasis::Treble, header,
};

/// Nobody can put another disc in within this time.
const TO_CHANGE: Duration = Duration::from_secs(2);

/// A song of a CD that can be read from any place on, as a CD player plays it. Each part of it is only
/// read once, and is silent if the drive cannot read it.
#[derive(Debug)]
pub(crate) struct Song<S> {
    source: S,
    contents: Contents,
    track: Track,
    header: Vec<u8>,
    /// How many bytes the file has.
    size: u64,
    /// The next byte to give away.
    place: u64,
    /// The sound that was read last, and which byte of the file it starts at.
    sound: Vec<Frame>,
    start: u64,
    /// When that was.
    pub(super) read: Instant,
    treble: Treble,
}

impl Song<Drive> {
    /// The song with this number on the CD that a folder stands for.
    pub(crate) fn open(folder: &Path, number: u8) -> io::Result<Self> {
        Self::new(Drive::open(folder)?, number)
    }
}

impl<S: Source> Song<S> {
    /// This fails if the start of the song cannot be read, which says more than silence does.
    pub(super) fn new(source: S, number: u8) -> io::Result<Self> {
        let contents = source.contents()?;
        let track = contents.songs().find(|song| song.number == number);
        let track = *track.ok_or(io::ErrorKind::NotFound)?;
        let mut song = Self {
            source,
            contents,
            track,
            header: header(track.length),
            size: track.size(),
            place: 0,
            sound: Vec::new(),
            start: 0,
            read: Instant::now(),
            treble: Treble::default(),
        };
        song.read_from(0)?;
        Ok(song)
    }

    /// How many bytes the file has.
    pub(crate) fn size(&self) -> u64 {
        self.size
    }

    /// The byte of the file that a sector of the song starts at.
    fn sector(&self, sector: u32) -> u64 {
        self.header.len() as u64 + u64::from(sector) * SECTOR
    }

    /// Read the sound from a sector of the song on, which is silent if that fails.
    fn read_from(&mut self, sector: u32) -> io::Result<()> {
        let sectors = AT_ONCE.min(self.track.length - sector);
        let start = self.track.start + sector;
        let end = self.start + self.sound.as_flattened().len() as u64;
        if self.track.emphasis && self.sector(sector) != end {
            self.treble = Treble::at(start, &self.source, &self.contents);
        }
        self.sound.clear();
        self.sound
            .resize((sectors * FRAMES) as usize, Frame::default());
        self.start = self.sector(sector);
        let read = self.source.read(start, &mut self.sound);
        self.read = Instant::now();
        if read.is_err() {
            self.sound.fill(Frame::default());
        }
        if self.track.emphasis {
            self.treble.turn_down(&mut self.sound);
        }
        read
    }
}

impl<S: Source> BufRead for Song<S> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if self.place >= self.size() {
            return Ok(&[]);
        }
        let Some(sound) = self.place.checked_sub(self.header.len() as u64) else {
            let place = usize::try_from(self.place).map_err(io::Error::other)?;
            return Ok(&self.header[place..]);
        };
        let end = self.start + self.sound.as_flattened().len() as u64;
        if !(self.start..end).contains(&self.place) {
            // The drive reads any disc that is in it, as after a pause.
            if self.read.elapsed() > TO_CHANGE
                && let Ok(contents) = self.source.contents()
                && contents != self.contents
            {
                self.sound.clear();
                return Err(io::Error::other("another disc is in the drive now"));
            }
            let sector = u32::try_from(sound / SECTOR).map_err(io::Error::other)?;
            // A scratch is no reason to stop, but another disc is.
            if let Err(error) = self.read_from(sector)
                && self.source.contents().ok().as_ref() != Some(&self.contents)
            {
                self.sound.clear();
                return Err(error);
            }
        }
        let skipped = usize::try_from(self.place - self.start).map_err(io::Error::other)?;
        Ok(&self.sound.as_flattened()[skipped..])
    }

    fn consume(&mut self, amount: usize) {
        self.place += amount as u64;
    }
}

impl<S: Source> Read for Song<S> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let read = self.fill_buf()?.read(into)?;
        self.consume(read);
        Ok(read)
    }
}

impl<S: Source> Seek for Song<S> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::End(by) => self.size().checked_add_signed(by),
            SeekFrom::Current(by) => self.place.checked_add_signed(by),
        };
        self.place = place.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.place)
    }
}
