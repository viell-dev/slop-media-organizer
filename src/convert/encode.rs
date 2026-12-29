//! What FFmpeg is told to do.

use std::{ffi::OsString, fs, io, path::Path, sync::atomic::AtomicBool, time::Duration};

use super::{
    Bitrate, Channels, Depth, Encoding, Program, Recipe, Sound,
    program::{Ended, Trouble, run},
    sound::MP3_CHANNELS,
};
use crate::{player::Part, tags::hidden_start};

/// What FFmpeg may open. Some files, such as those with a list of others, could have it look
/// elsewhere.
const PROTOCOLS: &str = "file,pipe,subfile";

/// How many samples FLAC files have in each of their blocks, as with the encoder of FLAC itself.
/// Without this, FFmpeg 9 takes as many as it happens to have at first. That can be so few that the
/// file gets several times as large, or more than every player can play.
const FLAC_BLOCK: &str = "4096";

/// The address of a file, so that nothing in its name counts as one.
fn address(path: &Path, start: Option<u64>) -> OsString {
    let mut address = OsString::from(match start {
        Some(start) => format!("subfile,,start,{start},end,0,,:"),
        None => "file:".to_owned(),
    });
    address.push(path);
    address
}

/// What tells FFmpeg to read the sound of a file and nothing else in it.
fn input(sound: &Sound, path: &Path) -> io::Result<Vec<OsString>> {
    let mut input = vec!["-protocol_whitelist", PROTOCOLS, "-threads", "1"];
    if sound.is_lossless {
        // Without this, FFmpeg takes parts of a FLAC file that are not what was once written.
        input.extend(["-err_detect", "crccheck+explode"]);
    }
    let mut input: Vec<_> = input.into_iter().map(OsString::from).collect();
    let start = hidden_start(path);
    // Such an address is opened as it is, where Windows needs a full path without shortcuts.
    let path = if start.is_some() {
        fs::canonicalize(path)?
    } else {
        path.to_owned()
    };
    input.extend(["-i".into(), address(&path, start)]);
    input.extend(["-map", "0:a:0"].map(Into::into));
    Ok(input)
}

/// What leaves out all of a file but a part of it. FFmpeg reads what is before that too: starting there
/// is not exact in all formats, and the first moments of a lossy file need those before.
fn cut(part: Part) -> String {
    let seconds = |moment: Duration| format!("{:.6}", moment.as_secs_f64());
    let start = seconds(part.start);
    let end = part.end.map(seconds);
    let end = end.map_or_default(|end| format!(":end={end}"));
    format!("atrim=start={start}{end},asetpts=PTS-STARTPTS")
}

/// What tells FFmpeg how to make a file from this sound.
fn output(sound: &Sound, recipe: &Recipe) -> Vec<String> {
    let shape = sound.shape(recipe.encoding);
    let rate = shape.rate.filter(|_| shape.rate != sound.rate);
    let mut filters: Vec<_> = recipe.options.filter.iter().cloned().collect();
    let mut output = Vec::new();
    let mut add = |options: &[&str]| output.extend(options.iter().map(|&option| option.to_owned()));
    // The app writes the tags, and those of FFmpeg would only say what it is.
    add(&["-map_metadata", "-1", "-map_chapters", "-1"]);
    add(&["-fflags", "+bitexact", "-flags:a", "+bitexact"]);
    add(&["-threads", "1"]);
    if let Some(rate) = rate {
        add(&["-ar", &rate.to_string()]);
    }
    match recipe.encoding {
        Encoding::Flac(flac) => {
            add(&["-c:a", "flac", "-frame_size", FLAC_BLOCK]);
            add(&["-compression_level", &flac.level.to_string()]);
            // Lossy sound has no bits of its own, and neither has any that was changed.
            let is_exact = sound.is_lossless && rate.is_none() && filters.is_empty();
            let fits = is_exact && sound.bits.is_some_and(|bits| bits <= 16);
            if shape.bits == Some(16) && flac.depth != Depth::Bits16Plain && !fits {
                // Both happen in one step, as the noise has to come last.
                let rate = rate.map_or_default(|rate| format!("osr={rate}:"));
                filters.push(format!("aresample={rate}osf=s16:dither_method=triangular"));
            }
            match shape.bits {
                Some(16) => add(&["-sample_fmt", "s16"]),
                Some(bits) => {
                    let bits = bits.to_string();
                    add(&["-sample_fmt", "s32", "-bits_per_raw_sample", &bits]);
                }
                None => {}
            }
        }
        Encoding::Mp3(mp3) => {
            match mp3.channels {
                Channels::Mono => add(&["-ac", "1"]),
                _ if sound.channels.is_none_or(|count| count > MP3_CHANNELS) => add(&["-ac", "2"]),
                _ => {}
            }
            add(&["-c:a", "libmp3lame"]);
            let kilobits = |rate: u16| format!("{rate}k");
            match mp3.bitrate {
                Bitrate::Variable(quality) => add(&["-q:a", &quality.to_string()]),
                Bitrate::Constant(rate) => add(&["-b:a", &kilobits(rate)]),
                Bitrate::Average(rate) => add(&["-abr", "1", "-b:a", &kilobits(rate)]),
            }
            if mp3.channels == Channels::Separate {
                add(&["-joint_stereo", "0"]);
            }
            if let Some(effort) = mp3.effort {
                add(&["-compression_level", &effort.to_string()]);
            }
            if let Some(cutoff) = mp3.cutoff {
                add(&["-cutoff", &cutoff.to_string()]);
            }
            // The app adds the tag. The first frame says how long the sound is.
            add(&["-id3v2_version", "0", "-write_xing", "1"]);
        }
    }
    if let Some(part) = sound.part {
        filters.insert(0, cut(part));
    }
    if !filters.is_empty() {
        // FFmpeg would only take the last one of several options for them.
        output.extend(["-af".to_owned(), filters.join(",")]);
    }
    // Those of the user count, wherever both say something.
    output.extend(recipe.options.encoder.iter().cloned());
    output.extend(["-f", recipe.target().extension()].map(str::to_owned));
    output
}

/// How far FFmpeg is in the sound, in microseconds, if a line of its progress says so.
fn time_in(line: &str) -> Option<u64> {
    line.strip_prefix("out_time_us=")?.parse().ok()
}

/// Write the sound of a file into a new one. `progress` hears how much of it is done, from 0 to 1.
pub(super) fn encode(
    program: &Program,
    (sound, from): (&Sound, &Path),
    (recipe, to): (&Recipe, &Path),
    stop: &AtomicBool,
    mut progress: impl FnMut(f64) + Send,
) -> Result<Ended, Trouble> {
    let input = input(sound, from).map_err(|error| Trouble::Failed(error.to_string()))?;
    let mut command = program.command();
    command.args(["-nostats", "-stats_period", "0.2", "-progress", "pipe:1"]);
    command.args(input);
    command.args(output(sound, recipe));
    // The file is there already, with nothing in it, so that nothing else takes its name.
    command.arg("-y").arg(address(to, None));
    let length = sound.length.as_secs_f64() * 1e6;
    run(command, stop, None, move |line| {
        if let Some(time) = time_in(line)
            && length > 0.0
        {
            #[expect(clippy::cast_precision_loss, reason = "it is only shown")]
            progress((time as f64 / length).min(1.0));
        }
    })
}

/// Read a FLAC file, and return the MD5 checksum of all its samples with this many bits as text.
pub(super) fn checksum(
    program: &Program,
    flac: &Path,
    bits: u8,
    stop: &AtomicBool,
) -> Result<String, Trouble> {
    let mut command = program.command();
    command.args(["-protocol_whitelist", PROTOCOLS, "-threads", "1"]);
    command.args(["-err_detect", "crccheck+explode"]);
    // It has another extension until it is finished.
    command.args(["-f", "flac", "-i"]).arg(address(flac, None));
    command.args(["-map", "0:a:0", "-c:a"]);
    command.arg(if bits <= 16 { "pcm_s16le" } else { "pcm_s24le" });
    command.args(["-f", "md5", "pipe:1"]);
    let mut sum = None;
    let ended = run(command, stop, None, |line| {
        sum = line.strip_prefix("MD5=").map(str::to_owned);
    })?;
    match sum {
        Some(sum) if ended.success && ended.errors.is_empty() => Ok(sum),
        _ => Err(Trouble::Failed(ended.reason())),
    }
}
