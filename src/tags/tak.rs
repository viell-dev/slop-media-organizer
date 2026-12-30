//! TAK records the length and sample format in the stream information block. The APE tag
//! at the end of the file is independent of these blocks and of the compressed sound.

use super::{Error, Result, bitrate};
use crate::tr_mark;
use lofty::properties::FileProperties;
use std::{
    io::{self, Read},
    time::Duration,
};

fn damaged() -> Error {
    Error::Unreadable("Damaged TAK header".into())
}

/// CRC-24 of the block, without its type and size.
fn crc24(bytes: &[u8]) -> [u8; 3] {
    let crc = bytes.iter().fold(0xb7_04ce, |sum, byte| {
        (0..8).fold(sum ^ (u32::from(*byte) << 16), |sum, _| {
            let polynomial = if sum & 0x80_0000 == 0 { 0 } else { 0x186_4cfb };
            (sum << 1) ^ polynomial
        })
    });
    let [a, b, c, _] = crc.to_le_bytes();
    [a, b, c]
}

pub(super) fn properties(mut sound: impl Read, size: u64) -> Result<FileProperties> {
    let mut header = [0; 4];
    sound.read_exact(&mut header)?;
    if &header != b"tBaK" {
        return Err(damaged());
    }
    loop {
        sound.read_exact(&mut header)?;
        let [kind, a, b, c] = header;
        let length = u32::from_le_bytes([a, b, c, 0]);
        match kind & 0x7f {
            0 => return Err(damaged()), // End of metadata without stream information.
            1 => {
                // Ten bytes, an optional channel layout and three bytes of checksum.
                let mut block = [0; 26];
                let length = length as usize;
                if !(13..=block.len()).contains(&length) {
                    return Err(damaged());
                }
                sound.read_exact(&mut block[..length])?;
                let (data, sum) = block[..length].split_at(length - 3);
                if crc24(data) != sum {
                    return Err(damaged());
                }
                return stream(data, size);
            }
            _ => {
                io::copy(&mut sound.by_ref().take(length.into()), &mut io::sink())?;
            }
        }
    }
}

fn stream(data: &[u8], size: u64) -> Result<FileProperties> {
    // Bits run from the low end. The codec, profile and frame duration take the first 14.
    let mut bytes = [0; 16];
    bytes[..10].copy_from_slice(&data[..10]);
    let info = u128::from_le_bytes(bytes);
    let codec = info & 63;
    let samples = (info >> 14) & ((1 << 35) - 1);
    let kind = (info >> 49) & 7;
    let rate = 6000 + ((info >> 52) & 0x3_ffff) as u32;
    let bits = 8 + ((info >> 70) & 31) as u8;
    let channels = 1 + ((info >> 75) & 15) as u8;
    // FFmpeg decodes the mono/stereo and multichannel codecs of TAK 2.
    let max_channels = match codec {
        2 => 2,
        4 => 6,
        _ => {
            return Err(Error::UnsupportedFormat(tr_mark!(
                "This version of TAK is not supported"
            )));
        }
    };
    if kind != 0 || !matches!(bits, 8 | 16 | 24) || channels > max_channels {
        return Err(Error::UnsupportedFormat(tr_mark!(
            "This TAK sample format is not supported"
        )));
    }
    let nanos = samples * 1_000_000_000 / u128::from(rate);
    let length = Duration::from_nanos(u64::try_from(nanos).map_err(|_| damaged())?);
    Ok(FileProperties::new(
        length,
        None,
        (!length.is_zero()).then(|| bitrate(size, length)),
        Some(rate),
        Some(bits),
        Some(channels),
        None,
    ))
}
