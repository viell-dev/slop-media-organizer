//! The sound of a file as samples, as fast as they can be had.

use std::{
    io::{self, PipeReader, Read},
    os::fd::AsRawFd,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};

use libmpv2::{Mpv, events::Event};

use super::{address, only_sound, reason};
use crate::issues::access_reason;

/// How long to wait for libmpv before looking whether to stop, in seconds.
const LOOK: f64 = 0.1;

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
/// The error says why the file cannot be played, or not to its end.
pub(crate) fn decode<T: Send>(
    path: &Path,
    stop: &AtomicBool,
    start: impl FnOnce(Format) -> Option<T> + Send,
    take: impl Fn(&mut T, &[f32]) + Send,
) -> Result<T, String> {
    let unusable = || "its sound has a form that the app does not know".to_owned();
    let (reader, writer) = io::pipe().map_err(|error| error.to_string())?;
    let mpv = Mpv::with_initializer(|options| {
        only_sound(&options)?;
        options.set_option("ao", "pcm")?;
        options.set_option("ao-pcm-waveheader", true)?;
        let file = format!("/proc/self/fd/{}", writer.as_raw_fd());
        options.set_option("ao-pcm-file", file.as_str())?;
        options.set_option("audio-format", "float")?;
        // Otherwise more than two channels become two.
        options.set_option("audio-channels", "auto")
    });
    let mpv = mpv.map_err(|error| reason(&error))?;
    thread::scope(|scope| {
        let reading = scope.spawn(move || read(reader, stop, start, take));
        mpv.command("loadfile", &[&address(path)])
            .map_err(|error| reason(&error))?;
        let ended = loop {
            if stop.load(Ordering::Relaxed) {
                break Ok(());
            }
            match mpv.wait_event(LOOK) {
                Some(Ok(Event::EndFile(_))) => break Ok(()),
                Some(Err(error)) => break Err(reason(&error)),
                Some(Ok(_)) | None => {}
            }
        };
        // Nothing can write any more after these, so that the reading comes to its end.
        drop(mpv);
        drop(writer);
        let result = reading.join().expect("reading samples does not panic");
        if let Err(error) = std::fs::File::open(path) {
            return Err(access_reason(&error));
        }
        ended?;
        result.ok_or_else(unusable)
    })
}

fn read<T>(
    mut reader: PipeReader,
    stop: &AtomicBool,
    start: impl FnOnce(Format) -> Option<T>,
    take: impl Fn(&mut T, &[f32]),
) -> Option<T> {
    let mut header = [0; HEADER];
    reader.read_exact(&mut header).ok()?;
    let format = Format::read(&header)?;
    let mut target = start(format)?;
    let frame = usize::from(format.channels) * size_of::<f32>();
    let mut bytes = Vec::new();
    let mut samples = Vec::new();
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
    }
    Some(target)
}
