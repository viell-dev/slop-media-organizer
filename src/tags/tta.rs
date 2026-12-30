//! True Audio stores the sample count and rate in its 22-byte header.

use super::{Error, Result, bitrate, crc32};
use crate::tr_mark;
use lofty::{file::FileType, properties::FileProperties};
use std::{io::Read, time::Duration};

pub(super) const TTA: FileType = FileType::Custom("TTA");

fn damaged() -> Error {
    Error::Unreadable("Damaged True Audio header".into())
}

pub(super) fn properties(mut sound: impl Read, size: u64) -> Result<FileProperties> {
    let mut header = [0; 22];
    if size < 22 {
        return Err(damaged());
    }
    sound.read_exact(&mut header)?;
    let short = |at| u16::from_le_bytes([header[at], header[at + 1]]);
    let word = |at| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
    if !header.starts_with(b"TTA1") || crc32(&header[..18]) != word(18) {
        return Err(damaged());
    }
    match short(4) {
        1 => {}
        2 => {
            return Err(Error::UnsupportedFormat(tr_mark!(
                "Password-protected True Audio is not supported"
            )));
        }
        _ => {
            return Err(Error::UnsupportedFormat(tr_mark!(
                "This kind of True Audio is not supported"
            )));
        }
    }
    let (channels, bits) = (short(6), short(8));
    let (rate, samples) = (word(10), word(14));
    if samples == 0 || !(1..=1_000_000).contains(&rate) {
        return Err(damaged());
    }
    // The channel counts and sample widths that FFmpeg decodes.
    if !(1..=16).contains(&channels) || !(1..=24).contains(&bits) {
        return Err(Error::UnsupportedFormat(tr_mark!(
            "This True Audio sample format is not supported"
        )));
    }
    let duration = Duration::from_nanos(u64::from(samples) * 1_000_000_000 / u64::from(rate));
    Ok(FileProperties::new(
        duration,
        None,
        Some(bitrate(size, duration)),
        Some(rate),
        u8::try_from(bits).ok(),
        u8::try_from(channels).ok(),
        None,
    ))
}
