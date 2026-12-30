//! Whether a new file has all of the sound.

use std::{fs::File, io::Read as _, path::Path, sync::atomic::AtomicBool};

use super::{
    Program, Recipe, Sound, Target,
    encode::checksum,
    program::{Ended, Trouble},
};
use crate::{player::Part, tr};

/// How much of a file has to be missing before it counts, in seconds, if it says how long it is to the
/// sample. The app only keeps that in milliseconds.
const EXACT_LOSS: f64 = 0.005;

/// The same for another file that FFmpeg could not read without errors. The app only knows the length
/// of a lossy one to a frame or two.
const ROUGH_LOSS: f64 = 0.1;

/// The same for another file of which FFmpeg has not said anything.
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

/// Read the length from the new file and check the sound against the FLAC checksum when there is one.
fn checked_length(
    program: &Program,
    target: Target,
    new: &Path,
    stop: &AtomicBool,
) -> Result<f64, Trouble> {
    let failed = |reason: &str| Err(Trouble::Failed(reason.to_owned()));
    let length = match target {
        Target::Flac => {
            let Some(flac) = Flac::read(new) else {
                return failed(tr!(
                    // Translators: In “{file}: {reason}.”
                    "FFmpeg has not written a FLAC file"
                ));
            };
            if checksum(program, new, flac.bits, stop)? != flac.sum {
                let reason = tr!(
                    // Translators: In “{file}: {reason}.” “it” is the new file.
                    "the new file does not have the sound that was put into it"
                );
                return failed(reason);
            }
            seconds(flac.samples, flac.rate)
        }
        Target::Mp3 => match mp3_length(new) {
            Some(length) => length,
            None => {
                return failed(tr!(
                    // Translators: In “{file}: {reason}.” “its” refers to the new MP3 file.
                    "FFmpeg has not written an MP3 file with its length"
                ));
            }
        },
    };
    if length <= 0.0 {
        return failed(tr!(
            // Translators: In “{file}: {reason}.” “it” means the new file.
            "there is no sound in it"
        ));
    }
    Ok(length)
}

/// Check what FFmpeg has written. Returns what is wrong with it if the file is good enough all the
/// same, as a sentence.
pub(super) fn check(
    program: &Program,
    sound: &Sound,
    ended: &Ended,
    (recipe, new): (&Recipe, &Path),
    stop: &AtomicBool,
) -> Result<Option<String>, Trouble> {
    let failed = |reason: String| Err(Trouble::Failed(reason));
    if !ended.success {
        return failed(ended.reason());
    }
    let length = checked_length(program, recipe.target(), new, stop)?;
    let is_silent = ended.errors.trim().is_empty();
    let is_exact = sound.has_exact_length();
    // FFmpeg only counts what it can read. After a part that it cannot, it takes a song from a place
    // that is too late. The last one then is too short, which an exact length shows for certain. With
    // any other, it does not say where the damage is, and reads on for a moment after the song.
    let is_certain = |part: Part| part.end.is_none() && is_exact;
    let is_moved = !is_silent && sound.part.is_some_and(|part| !is_certain(part));
    if sound.is_lossless && is_moved {
        let reason = ended.reason();
        return failed(tr!(
            // Translators: In “{file}: {reason}.” “it” is the subtrack. {reason} is from FFmpeg.
            "the file is damaged in this subtrack, before it or shortly after it: {reason}",
            reason
        ));
    }
    if sound.is_lossless && !is_exact && !is_silent {
        // Without its length, nothing tells whether that matters.
        return failed(tr!(
            // Translators: In “{file}: {reason}.” {reason} here is from FFmpeg.
            "the file is damaged: {reason}",
            reason = ended.reason()
        ));
    }
    let missing = sound.length.as_secs_f64() - length;
    let allowed = match (is_exact, is_silent) {
        (true, _) => EXACT_LOSS,
        (false, false) => ROUGH_LOSS,
        (false, true) => SILENT_LOSS,
    };
    if missing <= allowed {
        return Ok(is_moved.then(|| {
            let reason = ended.reason();
            tr!(
                // Translators: {reason} is from FFmpeg.
                "The file seems to be damaged ({reason}). The new one may start and end in the \
                 wrong places.",
                reason
            )
        }));
    }
    let missing = if missing < 0.1 {
        tr!(
            // Translators: How much shorter the new file is.
            "less than 0.1 seconds"
        )
        .to_owned()
    } else {
        let seconds = if missing < 10.0 {
            format!("{missing:.1}")
        } else {
            format!("{missing:.0}")
        };
        tr!(
            // Translators: How much shorter the new file is, as in “1.5 seconds”.
            "{seconds} seconds",
            seconds
        )
    };
    if is_silent && recipe.options.has_filter() {
        // That can be what the user wants from it.
        return Ok(Some(tr!(
            // Translators: {missing} is a duration such as “2.5 seconds”.
            "The new file is {missing} shorter than this one, maybe because of the filter.",
            missing
        )));
    }
    if is_exact {
        return failed(tr!(
            // Translators: In “{file}: {reason}.” “it” means the file. {missing} is a duration.
            "the file is damaged, and {missing} of it cannot be read",
            missing
        ));
    }
    if is_silent {
        // The file ends too early, or it does not say how long it is and the app's guess is wrong.
        return Ok(Some(tr!(
            // Translators: {missing} is a duration such as “2.5 seconds”.
            "The new file is {missing} shorter than this one seems to be, which may be damaged.",
            missing
        )));
    }
    let reason = ended.reason();
    Ok(Some(tr!(
        // Translators: {missing} is a duration such as “2.5 seconds”.
        "The file seems to be damaged ({reason}). The new one is {missing} shorter.",
        reason,
        missing
    )))
}
