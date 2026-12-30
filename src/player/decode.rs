//! The sound of a file as samples, as fast as they can be had.

#[cfg_attr(windows, path = "decode/windows.rs")]
#[cfg_attr(not(windows), path = "decode/unix.rs")]
mod system;

use std::{
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};

use libmpv2::{Error, Mpv, events::Event, mpv_error};

use super::{
    only_sound,
    opened::{self, News},
    reason, source,
};
use crate::{
    disc,
    folder::clock,
    issues::access_reason,
    tags::{self, is_dsd},
    tr,
};

/// How long to wait for libmpv before looking whether to stop, in seconds.
const LOOK: f64 = 0.1;

/// How many seconds can be missing at the end of a file. Some state their length roughly.
const MISSING: f64 = 2.0;

/// The samples per second that DSD is measured with. It has loud noise above what can be heard,
/// which counted as sound would make a quiet song seem much louder than it is.
const DSD_RATE: i64 = 48_000;

/// The samples per second of a file that is decoded [to be shown](Purpose::Show).
pub(super) const RATE: u32 = 48_000;

/// What the samples are for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Purpose {
    /// All of them, as the file has them.
    Measure,
    /// The whole file mixed down to one channel at the rate of the tempo detectors.
    Tempo,
    /// Those from this position on, as one channel with [`RATE`].
    Show(Duration),
}

/// What libmpv writes in front of the samples, as in a WAV file.
const HEADER: usize = 68;

/// How the samples of a file are to be understood.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Format {
    pub channels: u16,
    /// The samples per second of each channel.
    pub rate: u32,
    /// A bit for each channel, which says where its speaker stands, as in WAV files.
    pub speakers: u32,
}

impl Format {
    fn read(header: &[u8; HEADER]) -> Option<Self> {
        let short = |at| u16::from_le_bytes([header[at], header[at + 1]]);
        let long = |at| u32::from(short(at)) | u32::from(short(at + 2)) << 16;
        // Float samples of 32 bits.
        let known = header.starts_with(b"RIFF")
            && header[60..].starts_with(b"data")
            && (short(34), long(44)) == (32, 3);
        let format = Self {
            channels: short(22),
            rate: long(24),
            speakers: long(40),
        };
        (known && format.channels > 0 && format.rate > 0).then_some(format)
    }
}

/// Decode the file at `path`, an absolute path. `start` gets the format and makes something of it
/// that `take` then gives the samples to, those of all channels in turn. It ends early once `stop`
/// is set.
///
/// The error says why the file cannot be played, or not to its end. For MP3 files, the end is where
/// they end, as their length can be an estimate.
pub(crate) fn decode<T: Send>(
    path: &Path,
    stop: &AtomicBool,
    purpose: Purpose,
    start: impl FnOnce(Format) -> Option<T> + Send,
    take: impl Fn(&mut T, &[f32]) + Send,
) -> Result<T, String> {
    if disc::kind(path).is_ok_and(|disc| disc.is_some()) {
        return Err(tr!(
            // Translators: In “Not measured: {reason}”.
            "discs cannot be measured yet"
        )
        .to_owned());
    }
    let unusable = || {
        tr!(
            // Translators: In “Not measured: {reason}”. “its” refers to the file.
            "its sound has a form that the app does not know"
        )
        .to_owned()
    };
    let measures = !matches!(purpose, Purpose::Show(_));
    let dsd = purpose == Purpose::Measure && is_dsd(path);
    let (reader, sink) = system::pipe().map_err(|error| error.to_string())?;
    let mpv = Mpv::with_initializer(|options| {
        only_sound(&options)?;
        options.set_option("ao", "pcm")?;
        options.set_option("ao-pcm-waveheader", true)?;
        options.set_option("ao-pcm-file", sink.path().as_str())?;
        options.set_option("audio-format", "float")?;
        if dsd {
            options.set_option("audio-samplerate", DSD_RATE)?;
        }
        if purpose == Purpose::Tempo {
            options.set_option("audio-samplerate", i64::from(crate::tempo::RATE))?;
            return options.set_option("audio-channels", "mono");
        }
        if let Purpose::Show(from) = purpose {
            options.set_option("start", from.as_secs_f64().to_string().as_str())?;
            options.set_option("hr-seek", "yes")?;
            options.set_option("audio-samplerate", i64::from(RATE))?;
            return options.set_option("audio-channels", "mono");
        }
        // Otherwise more than two channels become two.
        options.set_option("audio-channels", "auto")
    });
    let mpv = mpv.and_then(|mpv| source::add_own(&mpv).map(|()| mpv));
    let mpv = mpv.map_err(|error| reason(&error))?;
    if stop.load(Ordering::Relaxed) {
        return Err(tr!(
            // Translators: In “Not measured: {reason}”. “it” is the measurement that was stopped.
            "it is not needed any more"
        )
        .to_owned());
    }
    if measures {
        // By the time the FileLoaded event is read, the file can be closed again and its
        // length gone. Have libmpv wait for us to read it.
        opened::wait(&mpv).map_err(|error| reason(&error))?;
    }
    thread::scope(|scope| {
        let reading = scope.spawn(move || read(reader, stop, start, take));
        mpv.command("loadfile", &[&source::address(path)])
            .map_err(|error| reason(&error))?;
        let mut length = None;
        let ended = loop {
            if stop.load(Ordering::Relaxed) {
                break Ok(());
            }
            match opened::next(&mpv, LOOK) {
                Some(News::Opened(opened)) => {
                    length = stated_length(&mpv, path);
                    opened.go_on(&mpv);
                }
                Some(News::Event(Ok(Event::EndFile(_)))) => break Ok(()),
                // It can still have a picture, which is not asked for here.
                Some(News::Event(Err(Error::Raw(mpv_error::NothingToPlay)))) => {
                    break Err(tr!(
                        // Translators: In “Not measured: {reason}”. “it” is the file.
                        "it has no sound that can be played"
                    )
                    .to_owned());
                }
                Some(News::Event(Err(error))) => break Err(reason(&error)),
                Some(_) | None => {}
            }
        };
        // Nothing can write any more after these, so that the reading comes to its end.
        drop(mpv);
        drop(sink);
        let result = reading.join().expect("reading samples does not panic");
        if !measures {
            ended?;
            return result.map(|(result, _)| result).ok_or_else(unusable);
        }
        if let Err(error) = source::check(path) {
            return Err(access_reason(&error));
        }
        ended?;
        let (result, heard) = result.ok_or_else(unusable)?;
        match length {
            // libmpv says nothing of damaged sound, or of a drive that is gone.
            Some(length) if heard + MISSING < length && !stop.load(Ordering::Relaxed) => {
                let [heard, length] = [heard, length].map(|seconds| clock(whole(seconds)));
                Err(tr!(
                    // Translators: In “Not measured: {reason}”. The audio ends early, e.g. after 0:01 of 0:04.
                    "it ends after {heard} of {length}",
                    heard,
                    length
                ))
            }
            _ => Ok(result),
        }
    })
}

/// How many seconds the file that libmpv has opened has, by what it states.
fn stated_length(mpv: &Mpv, path: &Path) -> Option<f64> {
    let container: String = mpv.get_property("file-format").ok()?;
    if container == "mp3" {
        return None;
    }
    let length = tags::stated_length(path, &container).map(|length| length.as_secs_f64());
    length.or_else(|| mpv.get_property("duration").ok())
}

fn whole(seconds: f64) -> u64 {
    Duration::try_from_secs_f64(seconds).map_or(0, |time| time.as_secs())
}

/// Return what came of the samples, and how many seconds they are.
fn read<T>(
    mut reader: impl Read,
    stop: &AtomicBool,
    start: impl FnOnce(Format) -> Option<T>,
    take: impl Fn(&mut T, &[f32]),
) -> Option<(T, f64)> {
    let mut header = [0; HEADER];
    reader.read_exact(&mut header).ok()?;
    let format = Format::read(&header)?;
    let mut target = start(format)?;
    let frame = usize::from(format.channels) * size_of::<f32>();
    let mut bytes = Vec::new();
    let mut samples = Vec::new();
    let mut heard = 0.0;
    while !stop.load(Ordering::Relaxed) {
        bytes.clear();
        let mut part = reader.by_ref().take((frame << 14) as u64);
        // An error is the end as well.
        let _ = part.read_to_end(&mut bytes);
        let (whole, _) = bytes[..bytes.len() - bytes.len() % frame].as_chunks();
        if whole.is_empty() {
            break;
        }
        samples.clear();
        samples.extend(whole.iter().map(|sample| f32::from_le_bytes(*sample)));
        take(&mut target, &samples);
        let frames = u32::try_from(samples.len() / usize::from(format.channels)).ok()?;
        heard += f64::from(frames) / f64::from(format.rate);
    }
    Some((target, heard))
}
