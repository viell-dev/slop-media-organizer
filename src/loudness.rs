//! How loud files are, and the `ReplayGain` values that follow from it.
//!
//! The loudness is that of EBU R128, which is measured by ITU-R BS.1770. `ReplayGain` 2.0 says how
//! the values follow from it.

use std::{path::Path, sync::atomic::AtomicBool};

use ebur128::{Channel, EbuR128, Mode};

use crate::{
    player::{Format, decode},
    tags::decibels,
};

/// How loud a file is with its gain, in LUFS.
const TARGET: f64 = -18.0;

/// What was measured of the sound of a file.
#[derive(Debug)]
pub struct Loudness {
    meter: EbuR128,
    /// The highest sample, which is 1 where the sound is as loud as most files can have it.
    peak: f32,
}

/// The `ReplayGain` values of a file, or of several that are measured as one, as they are stored.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Values {
    /// How much louder or softer to play it, such as `-6.02 dB`.
    pub gain: String,
    /// The highest sample.
    pub peak: String,
    /// How much its loudness changes.
    pub range: String,
    /// How loud it is with the gain.
    pub reference: String,
}

impl Loudness {
    /// Measure the file at `path`, an absolute path, or its start if `stop` is set meanwhile.
    ///
    /// # Errors
    ///
    /// Returns why the file cannot be played.
    pub fn measure(path: &Path, stop: &AtomicBool) -> Result<Self, String> {
        let mut loudness = decode(path, stop, Self::start, Self::add)?;
        // Several megabytes for the last three seconds of sound. The least that it takes instead
        // leaves what was measured before as it is.
        let _ = loudness.meter.change_parameters(1, 1000);
        Ok(loudness)
    }

    fn start(format: Format) -> Option<Self> {
        let channels = u32::from(format.channels);
        let mut meter = EbuR128::new(channels, format.rate, Mode::I | Mode::LRA).ok()?;
        if format.speakers.count_ones() == channels {
            let bits = (0..u32::BITS).map(|bit| 1 << bit);
            let speakers = bits.filter(|bit| format.speakers & bit != 0).map(channel);
            meter.set_channel_map(&speakers.collect::<Vec<_>>()).ok()?;
        }
        Some(Self { meter, peak: 0.0 })
    }

    /// What is measured of a tone with samples up to `level`, in stereo.
    #[cfg(test)]
    pub(crate) fn of_tone(level: f32) -> Self {
        let format = Format {
            channels: 2,
            rate: 48_000,
            speakers: 0x3,
        };
        let samples = (0..u16::MAX).flat_map(|index| {
            let sample = (f32::from(index % 48) / 48.0 * std::f32::consts::TAU).sin();
            [level * sample; 2]
        });
        let mut loudness = Self::start(format).expect("the format is known");
        loudness.add(&samples.collect::<Vec<_>>());
        loudness
    }

    fn add(&mut self, samples: &[f32]) {
        self.peak = samples
            .iter()
            .map(|sample| sample.abs())
            .fold(self.peak, f32::max);
        // It can only fail for an incomplete frame, of which there is none.
        let _ = self.meter.add_frames_f32(samples);
    }
}

/// What a speaker, by its bit in a WAV file, counts for in the loudness: those beside and behind
/// the listener count more, and the one for low sounds does not count at all.
fn channel(bit: u32) -> Channel {
    match bit {
        0x1 => Channel::Left,
        0x2 => Channel::Right,
        0x4 => Channel::Center,
        // To the left at the back, and at the side.
        0x10 | 0x200 => Channel::LeftSurround,
        0x20 | 0x400 => Channel::RightSurround,
        _ => Channel::Unused,
    }
}

impl Values {
    /// The values of files that are measured as if they were one long file, in any order. There are
    /// none if they are silent, or if none of them is long enough to be measured, which takes 0.4
    /// seconds.
    #[must_use]
    pub fn of<'a>(files: impl IntoIterator<Item = &'a Loudness>) -> Option<Self> {
        let files: Vec<_> = files.into_iter().collect();
        let meters = || files.iter().map(|file| &file.meter);
        let loudness = EbuR128::loudness_global_multiple(meters()).ok()?;
        let range = EbuR128::loudness_range_multiple(meters()).ok()?;
        let peak = files.iter().map(|file| file.peak).fold(0.0, f32::max);
        (loudness.is_finite() && peak.is_finite()).then(|| Self {
            gain: decibels(TARGET - loudness),
            peak: format!("{peak:.6}"),
            range: decibels(range),
            reference: format!("{TARGET:.2} LUFS"),
        })
    }
}

#[cfg(test)]
mod tests;
