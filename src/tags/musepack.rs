//! Musepack files (`.mpc`) of versions 7 and 8. `FFmpeg` cannot decode those from before 2001.
//!
//! They have an APE tag at their end, like `WavPack` files. What this reads is how long the sound
//! is, as `FFmpeg` only counts whole packets of version 8, of which one has more than a second.

use std::{
    io::{self, Read},
    path::Path,
    time::Duration,
};

use lofty::properties::FileProperties;

const RATES: [u32; 4] = [44100, 48000, 37800, 32000];
/// The samples of each channel in a frame.
const SAMPLES: u64 = 1152;
/// What the decoder adds at the start, which is only taken off the last frame where the file says
/// how long that is.
const DELAY: u64 = 481;

/// The names that such files end in.
pub(super) const EXTENSIONS: [&str; 3] = ["MPC", "MP+", "MPP"];

/// Whether the sound starts like this.
pub(super) fn starts(bytes: [u8; 4]) -> bool {
    match &bytes {
        b"MPCK" => true,
        [b'M', b'P', b'+', version] => version & 15 == 7,
        _ => false,
    }
}

/// Whether a file with this name and start is one that cannot be decoded. Those have no mark, only
/// their version among other numbers.
pub(super) fn is_old(path: &Path, bytes: [u8; 4]) -> bool {
    let version = u32::from_le_bytes(bytes) >> 11 & 0x3ff;
    is_named(path) && (4..=6).contains(&version)
}

/// Whether a file has a name like these.
pub(super) fn is_named(path: &Path) -> bool {
    let extension = path.extension();
    let mut known = EXTENSIONS.into_iter();
    known.any(|known| extension.is_some_and(|own| own.eq_ignore_ascii_case(known)))
}

/// Read what a sound of this many bytes says about itself.
pub(super) fn properties(mut sound: impl Read, size: u64) -> io::Result<FileProperties> {
    let start = read(&mut sound, 4)?;
    let (samples, rate, channels) = if start == b"MPCK" {
        packets(&mut sound)?
    } else if start.starts_with(b"MP+") {
        frames(&mut sound)?
    } else {
        return Err(DAMAGED.into());
    };
    let nanoseconds = u128::from(samples) * 1_000_000_000 / u128::from(rate);
    let length = Duration::from_nanos(u64::try_from(nanoseconds).unwrap_or(u64::MAX));
    Ok(FileProperties::new(
        length,
        None,
        (!length.is_zero()).then(|| super::bitrate(size, length)),
        Some(rate),
        None,
        Some(channels),
        None,
    ))
}

/// The samples of each channel, their rate and the channels.
type Sound = (u64, u32, u8);

const DAMAGED: io::ErrorKind = io::ErrorKind::InvalidData;

fn read(file: &mut impl Read, count: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(count).read_to_end(&mut bytes)?;
    if bytes.len() as u64 == count {
        Ok(bytes)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

/// Read the header of version 7, which always has two channels.
fn frames(file: &mut impl Read) -> io::Result<Sound> {
    let header = read(file, 20)?;
    let number = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    let (frames, last) = (u64::from(number(0)), number(16));
    let missing = if last >> 31 == 1 {
        SAMPLES.saturating_sub(u64::from(last >> 20 & 0x7ff))
    } else {
        DELAY
    };
    let samples = (frames * SAMPLES).saturating_sub(missing);
    Ok((samples, RATES[usize::from(header[6] & 3)], 2))
}

/// Read the packets of version 8 up to the one that says how much sound there is, or all of them if
/// it does not know that.
fn packets(file: &mut impl Read) -> io::Result<Sound> {
    let mut sound = None;
    let mut frames = 0;
    let mut in_packet = 0;
    loop {
        let key = match read(file, 2) {
            Ok(key) => key,
            // A file that is cut off has the sound up to there.
            Err(_) if sound.is_some() => break,
            Err(error) => return Err(error),
        };
        let (size, bytes) = number(file)?;
        let size = size.checked_sub(2 + bytes).ok_or(DAMAGED)?;
        match &key[..] {
            b"SH" => {
                let header = read(file, size)?;
                let header = &mut &header[..];
                // A checksum and the version.
                read(header, 5)?;
                let ((samples, _), (silence, _)) = (number(header)?, number(header)?);
                let rest = read(header, 2)?;
                let rate = *RATES.get(usize::from(rest[0] >> 5)).ok_or(DAMAGED)?;
                let channels = (rest[1] >> 4) + 1;
                if samples > 0 {
                    return Ok((samples.saturating_sub(silence), rate, channels));
                }
                in_packet = 1 << (2 * (rest[1] & 7));
                sound = Some((rate, channels));
            }
            b"SE" => break,
            _ => {
                if key == b"AP" {
                    frames += in_packet;
                }
                io::copy(&mut file.by_ref().take(size), &mut io::sink())?;
            }
        }
    }
    let (rate, channels) = sound.ok_or(DAMAGED)?;
    Ok((frames * SAMPLES, rate, channels))
}

/// Read a number with seven bits in each byte, and how many bytes it has.
fn number(file: &mut impl Read) -> io::Result<(u64, u64)> {
    let mut number = 0;
    for count in 1..=9 {
        let byte = read(file, 1)?[0];
        number = number << 7 | u64::from(byte & 0x7f);
        if byte < 0x80 {
            return Ok((number, count));
        }
    }
    Err(DAMAGED.into())
}
