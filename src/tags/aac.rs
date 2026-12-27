//! Raw AAC (`.aac`), mostly recordings of radio stations: only frames of sound (ADTS), so that
//! nothing says how long all of it is.

use std::{
    io::{self, Read, Seek, SeekFrom},
    time::Duration,
};

use lofty::{file::FileType, properties::FileProperties};

use super::id3;

pub(super) const AAC: FileType = FileType::Custom("AAC");

/// How much a frame starts with that says something about it.
const HEADER: usize = 7;
/// The samples of each channel in a block of sound.
const SAMPLES: u64 = 1024;
const RATES: [u32; 13] = [
    96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
];
/// More than a frame and the start of the next one can have.
const AHEAD: usize = 1 << 14;
/// How much is read at once. On a network, many small parts take much longer.
const PART: u64 = 1 << 20;
/// How far into a file the first whole frame can be. A recording can start anywhere in one.
const JUNK: u64 = 1 << 16;
/// Frames in a row that do not happen by chance.
const ROW: usize = 3;

/// What a frame says at its start.
#[derive(Clone, Copy)]
struct Frame {
    /// What is the same in all frames of a sound.
    kind: [u8; 3],
    rate: u32,
    channels: u8,
    /// How many bytes it has.
    size: usize,
    blocks: u64,
}

impl Frame {
    /// The frame at the start of these bytes, if there is one. The layer is zero, which it never is
    /// in MP3.
    fn at(bytes: &[u8]) -> Option<Self> {
        let &[0xff, second, third, fourth, fifth, sixth, seventh, ..] = bytes else {
            return None;
        };
        let size = u16::from_be_bytes([fourth & 3, fifth]) << 3 | u16::from(sixth >> 5);
        let frame = Self {
            kind: [second, third, fourth & 0xf0],
            rate: *RATES.get(usize::from(third >> 2 & 15))?,
            channels: match (third & 1) << 2 | fourth >> 6 {
                7 => 8,
                channels => channels,
            },
            size: size.into(),
            blocks: u64::from(seventh & 3) + 1,
        };
        (second & 0xf6 == 0xf0 && frame.size > HEADER).then_some(frame)
    }

    /// Whether this many frames of one sound are here.
    fn row(mut bytes: &[u8], count: usize) -> bool {
        let mut kind = None;
        for _ in 0..count {
            let Some(frame) = Self::at(bytes) else {
                return false;
            };
            if *kind.get_or_insert(frame.kind) != frame.kind {
                return false;
            }
            bytes = bytes.get(frame.size..).unwrap_or_default();
        }
        true
    }
}

/// What is left of a sound that is looked at from its start to its end.
struct Rest<R> {
    sound: R,
    /// What was read of it, and how much of that is behind.
    bytes: Vec<u8>,
    behind: usize,
    /// Whether there is nothing more to read.
    ended: bool,
}

impl<R: Read> Rest<R> {
    /// What comes next, which is more than a frame unless less is left.
    fn next(&mut self) -> io::Result<&[u8]> {
        if !self.ended && self.bytes.len() < self.behind + AHEAD {
            let read = self.behind.min(self.bytes.len());
            // A tag can be longer than what was read.
            let skipped = (self.behind - read) as u64;
            io::copy(&mut self.sound.by_ref().take(skipped), &mut io::sink())?;
            self.bytes.drain(..read);
            self.behind = 0;
            let more = self
                .sound
                .by_ref()
                .take(PART)
                .read_to_end(&mut self.bytes)?;
            self.ended = (more as u64) < PART;
        }
        Ok(self.bytes.get(self.behind..).unwrap_or_default())
    }
}

/// Whether the file has raw AAC after its leading tags.
pub(super) fn is_aac(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    let start = id3::front(file)?;
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(JUNK).read_to_end(&mut bytes)?;
    Ok(has_frames(&bytes))
}

/// Whether there are frames in a row, also behind a part of one.
pub(super) fn has_frames(bytes: &[u8]) -> bool {
    (0..bytes.len()).any(|start| Frame::row(&bytes[start..], ROW))
}

/// Look at every frame of a sound, which is the only way to know how long it is.
///
/// Between them can be tags, in which stations send the time, and the parts of frames that a
/// recording or a cut has left. The player leaves these out as well.
///
/// The sample rate and the number of channels are those of the first frame. The sound can have
/// twice as many of both, which only the player knows.
pub(super) fn properties(sound: impl Read) -> io::Result<FileProperties> {
    let mut rest = Rest {
        sound,
        bytes: Vec::new(),
        behind: 0,
        ended: false,
    };
    let mut first = None;
    // The blocks of each sample rate, as a station can change that.
    let mut blocks = [0; RATES.len()];
    let mut size = 0;
    let mut in_row = false;
    loop {
        let bytes = rest.next()?;
        let frame = Frame::at(bytes).filter(|frame| {
            let last = || bytes.len() == frame.size;
            bytes.len() >= frame.size && (in_row || last() || Frame::row(bytes, 2))
        });
        if let Some(frame) = frame {
            first.get_or_insert(frame);
            let rate = RATES.iter().position(|rate| *rate == frame.rate);
            blocks[rate.unwrap_or_default()] += frame.blocks;
            size += frame.size as u64;
            rest.behind += frame.size;
            in_row = true;
        } else if let Some(tag) = id3::length(bytes) {
            rest.behind += tag;
        } else if bytes.is_empty() {
            break;
        } else {
            rest.behind += 1;
            in_row = false;
        }
    }
    let nanoseconds = blocks.iter().zip(RATES).map(|(blocks, rate)| {
        let samples = u128::from(blocks * SAMPLES);
        samples * 1_000_000_000 / u128::from(rate)
    });
    let length = u64::try_from(nanoseconds.sum::<u128>()).unwrap_or(u64::MAX);
    let length = Duration::from_nanos(length);
    Ok(FileProperties::new(
        length,
        None,
        (!length.is_zero()).then(|| super::bitrate(size, length)),
        first.map(|frame| frame.rate),
        None,
        first.map(|frame| frame.channels).filter(|count| *count > 0),
        None,
    ))
}
