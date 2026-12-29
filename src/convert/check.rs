//! Whether a new file has all of the sound.

use std::{fs::File, io::Read as _, path::Path, sync::atomic::AtomicBool};

use super::{
    Program, Sound, Target,
    encode::checksum,
    program::{Ended, Trouble},
};

/// How much of a file that FFmpeg could not read without errors has to be missing before it counts, in
/// seconds. A lossless file says how long it is to the sample, but the app only knows that roughly.
const LOSSLESS_LOSS: f64 = 0.005;

/// The same for a lossy file. The app only knows its length to a frame or two.
const LOSSY_LOSS: f64 = 0.1;

/// The same for a file of which FFmpeg has not said anything.
const SILENT_LOSS: f64 = 0.5;

/// What the header of a new FLAC file says.
struct Flac {
    rate: u32,
    bits: u8,
    samples: u64,
    /// The MD5 checksum of all samples, as text.
    sum: String,
}

impl Flac {
    fn read(path: &Path) -> Option<Self> {
        let mut start = [0; 42];
        File::open(path).ok()?.read_exact(&mut start).ok()?;
        // The marker, and a block with the numbers of the stream, which always comes first.
        if &start[..4] != b"fLaC" || start[4] & 0x7f != 0 {
            return None;
        }
        let numbers = u64::from_be_bytes(start[18..26].try_into().ok()?);
        Some(Self {
            rate: u32::try_from(numbers >> 44).ok()?,
            bits: u8::try_from(numbers >> 36 & 31).ok()? + 1,
            samples: numbers & ((1 << 36) - 1),
            sum: hex(&start[26..]),
        })
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    for byte in bytes {
        write!(text, "{byte:02x}").expect("writing to a string works");
    }
    text
}

/// How long the sound of a new MP3 file is in seconds, as its first frame says.
fn mp3_length(path: &Path) -> Option<f64> {
    let mut start = [0; 256];
    File::open(path).ok()?.read_exact(&mut start).ok()?;
    if start[0] != 0xff || start[1] & 0xe0 != 0xe0 {
        return None;
    }
    // MPEG 1, 2 and 2.5 have different rates, and the last two have half as much in a frame.
    let version = start[1] >> 3 & 3;
    let rate = *[44_100, 48_000, 32_000].get(usize::from(start[2] >> 2 & 3))?;
    let (rate, frame) = match version {
        3 => (rate, 1152),
        2 => (rate / 2, 576),
        0 => (rate / 4, 576),
        _ => return None,
    };
    let info = start
        .windows(4)
        .position(|four| matches!(four, b"Xing" | b"Info"))?;
    let tag = start.get(info..info + 144)?;
    // It says how many frames follow, a size, a table to seek with and the quality.
    if tag[7] & 15 != 15 {
        return None;
    }
    let frames = u32::from_be_bytes(tag[8..12].try_into().ok()?);
    // LAME adds how many samples at the start and at the end are not a part of the sound.
    let gaps = &tag[120 + 21..][..3];
    let before = u32::from(gaps[0]) << 4 | u32::from(gaps[1]) >> 4;
    let after = u32::from(gaps[1] & 15) << 8 | u32::from(gaps[2]);
    let samples = (u64::from(frames) * frame).saturating_sub(u64::from(before + after));
    Some(seconds(samples, rate))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "no recording has that many samples"
)]
fn seconds(samples: u64, rate: u32) -> f64 {
    samples as f64 / f64::from(rate.max(1))
}

/// Check what FFmpeg has written. Returns what is wrong with it if the file is good enough all the
/// same, as a sentence.
pub(super) fn check(
    program: &Program,
    sound: &Sound,
    ended: &Ended,
    (target, new): (Target, &Path),
    stop: &AtomicBool,
) -> Result<Option<String>, Trouble> {
    let failed = |reason: String| Err(Trouble::Failed(reason));
    if !ended.success {
        return failed(ended.reason());
    }
    let length = match target {
        Target::Flac => {
            let Some(flac) = Flac::read(new) else {
                return failed("FFmpeg has not written a FLAC file".to_owned());
            };
            if checksum(program, new, flac.bits, stop)? != flac.sum {
                let reason = "the new file does not have the sound that was put into it";
                return failed(reason.to_owned());
            }
            seconds(flac.samples, flac.rate)
        }
        Target::Mp3 => match mp3_length(new) {
            Some(length) => length,
            None => return failed("FFmpeg has not written an MP3 file with its length".to_owned()),
        },
    };
    if length <= 0.0 {
        return failed("there is no sound in it".to_owned());
    }
    let missing = sound.length.as_secs_f64() - length;
    let allowed = match (ended.errors.trim().is_empty(), sound.is_lossless) {
        (true, _) => SILENT_LOSS,
        (false, true) => LOSSLESS_LOSS,
        (false, false) => LOSSY_LOSS,
    };
    if missing <= allowed {
        return Ok(None);
    }
    let missing = match missing {
        ..0.1 => "less than 0.1 seconds".to_owned(),
        0.1..10.0 => format!("{missing:.1} seconds"),
        _ => format!("{missing:.0} seconds"),
    };
    if sound.is_lossless {
        return failed(format!(
            "the file is damaged, and {missing} of it cannot be read"
        ));
    }
    if ended.errors.trim().is_empty() {
        // The file ends too early, or it does not say how long it is and the app's guess is wrong.
        return Ok(Some(format!(
            "The new file is {missing} shorter than this one seems to be, which may be damaged."
        )));
    }
    let reason = ended.reason();
    Ok(Some(format!(
        "The file seems to be damaged ({reason}). The new one is {missing} shorter."
    )))
}
