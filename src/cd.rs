//! Reading the songs of a music CD from its drive.
//!
//! A music CD has no files, and no checks for its sound. Where it is scratched, a drive can give
//! wrong sound without an error, and other wrong sound the next time. So a song can be read until
//! two readings of each part of it agree.
//!
//! Two things are in the way of that. Some drives start a few samples beside the place that they are
//! asked for, and not always as many, so the readings have to be lined up. And drives keep what they
//! have just read, and would only repeat it, so each reading is longer than what they can keep.

mod compare;
mod song;
#[cfg_attr(windows, path = "cd/windows.rs")]
#[cfg_attr(not(windows), path = "cd/unix.rs")]
mod system;
#[cfg(test)]
mod tests;
#[cfg(any(windows, test))]
mod text;

use std::{
    fs::{self, File},
    io::{self, Write},
    ops::Range,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use compare::{MARGIN, Merged, Take, merge};
pub(crate) use song::Song;
pub use system::Drive;
#[cfg(windows)]
pub(crate) use text::Texts;

/// The two samples of 16 bits for the same moment, one for each side. A WAV file has the same bytes.
pub type Frame = [u8; 4];

/// How many frames a sector has.
pub const FRAMES: u32 = 588;

/// How many sectors a second has.
const SECTORS_IN_A_SECOND: u32 = 75;

/// How many bytes of sound a sector has.
const SECTOR: u64 = size_of::<[Frame; FRAMES as usize]>() as u64;

/// How many sectors a drive is asked for at once. With more than 64 KiB, some do not answer Windows.
const AT_ONCE: u32 = 27;

/// How many sectors are read at least before the same ones are read again. This is a minute, or
/// 10 MB, and drives keep at most 8 MB.
const PART: u32 = 60 * SECTORS_IN_A_SECOND;

/// How often a part is read at most, and one of its sectors that the drive cannot read. Each of
/// those can take the drive several seconds.
const MOST: usize = 5;
const MOST_FAILURES: usize = 2;

/// What is between the last track of the first session and the first one of the second session.
const BETWEEN_SESSIONS: u32 = 11_400;

/// A track of a CD. Its place is in sectors, of which a second has 75.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Track {
    /// Its number on the disc.
    pub number: u8,
    /// Its first sector.
    pub start: u32,
    /// How many sectors it has.
    pub length: u32,
    /// Whether it has files in place of a song.
    pub data: bool,
}

/// What is on a CD, which also tells one from another.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Contents {
    /// All tracks in their order.
    pub tracks: Vec<Track>,
}

/// What a drive says about the disc in it.
#[derive(Debug, Default)]
struct Table {
    /// The number of each track, its first sector and whether it has files.
    tracks: Vec<(u8, u32, bool)>,
    /// Where the last track ends.
    end: u32,
    /// Where the last session starts, if there are several.
    session: Option<u32>,
}

/// Reading one song into a WAV file.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reading<'a> {
    /// What is on the disc with the song.
    pub contents: &'a Contents,
    /// The number of its track.
    pub number: u8,
    /// The new file.
    pub to: &'a Path,
    /// Whether to read each part until two readings of it agree, or only once.
    pub again: bool,
}

/// How reading a song went.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Outcome {
    /// How often it was read, or the part of it that was read most often.
    pub readings: usize,
    /// The places that never were the same twice.
    pub doubtful: Vec<Range<Duration>>,
    /// The places that the drive could not read, where the file is silent.
    pub lost: Vec<Range<Duration>>,
}

/// Why reading ended early.
#[derive(Debug, Eq, PartialEq)]
enum End {
    Stopped,
    Failed(String),
}

/// A drive, or what stands for one in tests.
pub trait Source {
    /// What is on the disc in it.
    ///
    /// # Errors
    ///
    /// Fails if there is none.
    fn contents(&self) -> io::Result<Contents>;

    /// Fill `sound` with the sectors from `start` on.
    ///
    /// # Errors
    ///
    /// Fails if the drive cannot read them all.
    fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()>;
}

impl Track {
    /// How long the song is.
    #[must_use]
    pub fn duration(&self) -> Duration {
        duration(self.length)
    }

    /// How many bytes the song has as a WAV file.
    pub(crate) fn size(&self) -> u64 {
        header(self.length).len() as u64 + u64::from(self.length) * SECTOR
    }

    fn end(&self) -> u32 {
        self.start + self.length
    }
}

impl Contents {
    /// The tracks that are songs.
    pub(crate) fn songs(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter().filter(|track| !track.data)
    }

    /// The sectors around a song that have sound as well, from other songs.
    fn around(&self, song: &Track) -> Range<u32> {
        let mut runs = self.tracks.chunk_by(|one, next| {
            let songs = !one.data && !next.data;
            songs && one.end() == next.start
        });
        let run = runs.find(|run| run.contains(song)).unwrap_or_default();
        let end = run.last().map_or(song.end(), Track::end);
        run.first().map_or(song.start, |first| first.start)..end
    }
}

impl From<Table> for Contents {
    fn from(table: Table) -> Self {
        let starts = table.tracks.iter().map(|&(_, start, _)| start);
        let ends = starts.skip(1).chain([table.end]);
        let tracks = table.tracks.iter().zip(ends);
        let tracks = tracks.map(|(&(number, start, data), end)| {
            let gap = table.session.is_some_and(|session| session == end);
            let end = end.saturating_sub(if gap { BETWEEN_SESSIONS } else { 0 });
            Track {
                number,
                start,
                length: end.saturating_sub(start),
                data,
            }
        });
        Self {
            tracks: tracks.collect(),
        }
    }
}

impl Drive {
    /// What is on the disc in the drive.
    ///
    /// # Errors
    ///
    /// Fails if there is none, or none that the drive knows.
    pub fn contents(&self) -> io::Result<Contents> {
        self.table().map(Contents::from)
    }
}

impl Source for Drive {
    fn contents(&self) -> io::Result<Contents> {
        self.contents()
    }

    fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()> {
        self.read(start, sound)
    }
}

impl Reading<'_> {
    /// Read the song, and tell meanwhile how much of it is done, which is 1 at the end. Return `None`
    /// if `stop` was set. The new file is only there if all of it was read.
    ///
    /// # Errors
    ///
    /// Returns why there is no new file: another one has its name or it cannot be written, or the disc
    /// is no longer in the drive.
    pub(crate) fn run<S: Source + ?Sized>(
        &self,
        drive: &S,
        stop: &AtomicBool,
        tell: impl FnMut(f64),
    ) -> Result<Option<Outcome>, String> {
        let mut file = File::create_new(self.to).map_err(|error| error.to_string())?;
        let outcome = self.read(drive, &mut file, stop, tell);
        drop(file);
        if outcome.is_err() {
            let _ = fs::remove_file(self.to);
        }
        match outcome {
            Ok(outcome) => Ok(Some(outcome)),
            Err(End::Stopped) => Ok(None),
            Err(End::Failed(reason)) => Err(reason),
        }
    }

    fn read<S: Source + ?Sized>(
        &self,
        source: &S,
        file: &mut impl Write,
        stop: &AtomicBool,
        tell: impl FnMut(f64),
    ) -> Result<Outcome, End> {
        let mut songs = self.contents.tracks.iter().filter(|track| !track.data);
        let song = songs.find(|song| song.number == self.number);
        let song = song.ok_or_else(|| End::from("the disc has no such song"))?;
        file.write_all(&header(song.length))?;
        let parts = (song.length / PART).max(1);
        let mut reader = Reader {
            source,
            contents: self.contents,
            around: self.contents.around(song),
            enough: if self.again { 2 } else { 1 },
            stop,
            tell,
            parts,
            done: 0,
        };
        let mut outcome = Outcome::default();
        let (mut doubtful, mut lost) = (Vec::new(), Vec::new());
        let mut before = Vec::new();
        for part in 0..parts {
            let first = |part| song.start + share(song.length, part, parts);
            let range = first(part)..first(part + 1);
            let (merged, readings) = reader.part(&range, &before)?;
            let sound = merged.sound;
            file.write_all(sound.as_flattened())?;
            let from = range.start - song.start;
            doubtful.extend(merged.doubtful.iter().map(|sector| from + sector));
            lost.extend(merged.lost.iter().map(|sector| from + sector));
            outcome.readings = outcome.readings.max(readings);
            let tail = sound.len().saturating_sub((MARGIN * FRAMES) as usize);
            before = sound[tail..].to_vec();
        }
        outcome.doubtful = places(&doubtful);
        outcome.lost = places(&lost);
        Ok(outcome)
    }
}

/// What reads the parts of a song.
struct Reader<'a, S: ?Sized, T> {
    source: &'a S,
    contents: &'a Contents,
    /// The sectors that can be read, which is more than the song.
    around: Range<u32>,
    /// How many readings have to agree.
    enough: usize,
    stop: &'a AtomicBool,
    tell: T,
    parts: u32,
    /// How many of the parts are done.
    done: u32,
}

impl<S: Source + ?Sized, T: FnMut(f64)> Reader<'_, S, T> {
    /// Read a part of the song that follows this sound. Return also how often it was read.
    fn part(&mut self, range: &Range<u32>, before: &[Frame]) -> Result<(Merged, usize), End> {
        let mut takes = Vec::with_capacity(self.enough);
        loop {
            takes.push(self.take(range, &takes)?);
            if takes.len() < self.enough {
                continue;
            }
            let merged = merge(before, &takes, range.end - range.start, self.enough);
            let open = merged.doubtful.iter().chain(&merged.lost);
            let mut open = open.filter(|sector| !given_up(&takes, i64::from(**sector)));
            if self.enough == 1 || takes.len() == MOST || open.next().is_none() {
                self.check()?;
                self.done += 1;
                (self.tell)(f64::from(self.done) / f64::from(self.parts));
                return Ok((merged, takes.len()));
            }
        }
    }

    /// Read a part once more. If it is short, this reads more than that, so that the drive has
    /// forgotten the start when that is read again.
    fn take(&mut self, range: &Range<u32>, earlier: &[Take]) -> Result<Take, End> {
        let mut take = Take::new(range.end - range.start);
        let wanted = range.start.saturating_sub(MARGIN)..range.end + MARGIN;
        let wanted = wanted.start.max(self.around.start)..wanted.end.min(self.around.end);
        let end = self.around.end.min(wanted.end.max(wanted.start + PART));
        let start = self
            .around
            .start
            .max(wanted.start.min(end.saturating_sub(PART)));
        let mut buffer = vec![Frame::default(); (AT_ONCE * FRAMES) as usize];
        for first in (start..end).step_by(AT_ONCE as usize) {
            if self.stop.load(Ordering::Relaxed) {
                return Err(End::Stopped);
            }
            let sectors = first..end.min(first + AT_ONCE);
            let sound = &mut buffer[..sectors.len() * FRAMES as usize];
            // Counted from the start of the part, as `Take` does.
            let place = |sector: u32| i64::from(sector) - i64::from(range.start);
            let is_open = |sector| !given_up(earlier, place(sector));
            if sectors.clone().all(is_open) && self.source.read(first, sound).is_ok() {
                for (sector, sound) in sectors.zip(sound.chunks(FRAMES as usize)) {
                    take.put(place(sector), Some(sound));
                }
            } else {
                self.check()?;
                for sector in sectors.filter(|sector| wanted.contains(sector)) {
                    if self.stop.load(Ordering::Relaxed) {
                        return Err(End::Stopped);
                    }
                    let sound = &mut sound[..FRAMES as usize];
                    let is_read = is_open(sector) && self.source.read(sector, sound).is_ok();
                    take.put(place(sector), is_read.then_some(&*sound));
                }
            }
            self.tell(
                earlier.len(),
                f64::from(first - start) / f64::from(end - start),
            );
        }
        Ok(take)
    }

    /// Tell how much of the song is done, given how often its part was read before, and how much of it
    /// is read now. More readings than usual do not count.
    fn tell(&mut self, readings: usize, share: f64) {
        let share = match (readings, self.enough) {
            (0, 1) => share,
            (0, _) => share / 2.0,
            (1, _) => f64::midpoint(1.0, share),
            _ => 1.0,
        };
        (self.tell)((f64::from(self.done) + share) / f64::from(self.parts));
    }

    /// Fail if the disc is not in the drive any more.
    fn check(&self) -> Result<(), End> {
        match self.source.contents() {
            Ok(contents) if contents == *self.contents => Ok(()),
            Ok(_) => Err(End::from("another disc is in the drive now")),
            Err(_) => Err(End::from("the disc is no longer in the drive")),
        }
    }
}

impl From<&str> for End {
    fn from(reason: &str) -> Self {
        Self::Failed(reason.to_owned())
    }
}

/// From writing the new file. What reading the disc fails with is not passed on.
impl From<io::Error> for End {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

/// Whether the drive could not read a sector of a part so often that it is not asked again.
fn given_up(takes: &[Take], sector: i64) -> bool {
    takes.iter().filter(|take| take.is_lost(sector)).count() >= MOST_FAILURES
}

/// Where this one of equal parts of something starts.
fn share(length: u32, part: u32, parts: u32) -> u32 {
    let start = u64::from(length) * u64::from(part) / u64::from(parts);
    u32::try_from(start).expect("a part of a length is not longer than it")
}

fn duration(sectors: u32) -> Duration {
    Duration::from_secs(1) * sectors / SECTORS_IN_A_SECOND
}

/// The places that these sectors of a song are at. Those within a second of each other are one.
fn places(sectors: &[u32]) -> Vec<Range<Duration>> {
    let near = |one: &u32, next: &u32| next - one <= SECTORS_IN_A_SECOND;
    let places = sectors.chunk_by(near);
    places
        .map(|place| duration(place[0])..duration(place[place.len() - 1] + 1))
        .collect()
}

/// What a WAV file with so many sectors of sound starts with.
fn header(sectors: u32) -> Vec<u8> {
    const RATE: u32 = 44_100;
    const CHANNELS: u16 = 2;
    const BITS: u16 = 16;
    const FRAME: u16 = CHANNELS * BITS / 8;
    let sound = sectors * FRAMES * u32::from(FRAME);
    let mut header = Vec::with_capacity(44);
    header.extend(b"RIFF");
    header.extend((36 + sound).to_le_bytes());
    header.extend(b"WAVEfmt ");
    header.extend(16_u32.to_le_bytes());
    // This stands for samples as they are.
    header.extend(1_u16.to_le_bytes());
    header.extend(CHANNELS.to_le_bytes());
    header.extend(RATE.to_le_bytes());
    header.extend((RATE * u32::from(FRAME)).to_le_bytes());
    header.extend(FRAME.to_le_bytes());
    header.extend(BITS.to_le_bytes());
    header.extend(b"data");
    header.extend(sound.to_le_bytes());
    header
}
