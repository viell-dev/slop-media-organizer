//! What a file sounds like, as far as that matters for a copy in another format.

use std::{path::Path, time::Duration};

use super::{
    Bitrate, Channels, Depth, Encoding, Target,
    recipe::{MP3_BITRATES, MP3_RATES},
};
use crate::{
    player::Part,
    rename::is_lossless,
    tags::{self, Format},
    tr, tr_count,
};

/// The highest sample rate that DSD is turned into. Above it, there is little but noise.
const DSD_RATE: u32 = 88_200;

/// The highest sample rate of any other sound. Files of `WavPack` can have DSD too.
const PCM_RATE: u32 = 768_000;

/// The most channels that MP3 has.
pub(super) const MP3_CHANNELS: u8 = 2;

/// The most bits of a sample that the app puts into a FLAC file.
pub(super) const FLAC_BITS: u8 = 24;

/// What a file sounds like.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Sound {
    /// The format of the file.
    pub format: Format,
    /// Whether nothing got lost when it was made. That is not so if the file does not say.
    pub is_lossless: bool,
    /// The bits of each sample, if it has such.
    pub bits: Option<u8>,
    /// Samples per second.
    pub rate: Option<u32>,
    /// The number of channels.
    pub channels: Option<u8>,
    /// How long it is.
    pub length: Duration,
    /// How many bytes the file has, or about how many it has for this part.
    pub size: u64,
    /// Which part of the file this is, if it is not all of it.
    pub part: Option<Part>,
}

/// The numbers of the sound in a new file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Shape {
    pub rate: Option<u32>,
    /// Those of FLAC. MP3 has none.
    pub bits: Option<u8>,
    pub channels: Option<u8>,
}

/// A sample rate or a tone, such as `44.1 kHz`.
#[must_use]
pub fn kilohertz(rate: u32) -> String {
    tr!("{rate} kHz", rate = f64::from(rate) / 1000.0)
}

fn bit_depth(bits: u8) -> String {
    tr!(
        // Translators: Audio bit depth, as in “24 bit”.
        "{bits} bit",
        bits
    )
}

fn channel_count(channels: u8) -> String {
    if channels == 1 {
        tr!("mono").to_owned()
    } else {
        tr_count!("{channels} channel", "{channels} channels", channels)
    }
}

impl Sound {
    /// Read a file.
    ///
    /// # Errors
    /// Returns why there is no sound to convert in it, as a sentence without a full stop.
    pub(super) fn read(path: &Path) -> Result<Self, String> {
        let file = tags::summary(path).map_err(|error| error.reason())?;
        match file.format {
            Format::Video(_) => {
                return Err(tr!("Only songs can be converted, and no videos").to_owned());
            }
            Format::Cd => {
                return Err(tr!(
                    // Translators: “It” is the file being converted. Rip Songs is a command.
                    "It is on a CD, which Rip Songs is for"
                )
                .to_owned());
            }
            _ => {}
        }
        let known = is_lossless(file.format);
        let known = known.or_else(|| tags::has_lossless_sound(path, file.format).ok()?);
        let bits = file.properties.bit_depth();
        let bits = bits.or_else(|| tags::other_bits(path, file.format).ok()?);
        Ok(Self {
            format: file.format,
            is_lossless: known == Some(true),
            bits: bits.filter(|bits| *bits > 0),
            rate: file.properties.sample_rate().filter(|rate| *rate > 0),
            channels: file.properties.channels().filter(|count| *count > 0),
            length: file.properties.duration(),
            size: file.size,
            part: None,
        })
    }

    /// One of the songs within it.
    pub(super) fn within(self, part: Part) -> Self {
        let length = part.length(Some(self.length)).unwrap_or(self.length);
        let millis = |length: Duration| length.as_millis().max(1);
        let size = u128::from(self.size) * millis(length) / millis(self.length);
        Self {
            length,
            size: u64::try_from(size).unwrap_or(self.size),
            part: Some(part),
            ..self
        }
    }

    /// Whether a file still has the sound that it had. Its tags can have another size.
    pub(super) fn is_still(&self, known: &Self) -> bool {
        let known = Self {
            size: self.size,
            ..known.clone()
        };
        *self == known
    }

    /// Whether it is a file of this format already, and no song within one.
    pub(super) fn is(&self, target: Target) -> bool {
        self.part.is_none() && self.format == target.format()
    }

    /// What it is in a few words, such as `FLAC, 44.1 kHz, 16 bit`.
    #[must_use]
    pub fn about(&self) -> String {
        let mut about = vec![self.format.label().to_owned()];
        if let Some(rate) = self.rate {
            about.push(kilohertz(rate));
        }
        if self.is_lossless {
            about.extend(self.bits.map(bit_depth));
        } else if let Some(rate) = u128::from(self.size * 8).checked_div(self.length.as_millis()) {
            about.push(tr!("{rate} kbit/s", rate));
        }
        let channels = self.channels.filter(|count| *count > 2);
        about.extend(channels.map(channel_count));
        about.join(", ")
    }

    /// What is different about a new file, in a few words such as `48 kHz, 2 channels`. The rest is as
    /// it is now, as far as its format has that.
    #[must_use]
    pub fn becomes(&self, encoding: Encoding) -> Option<String> {
        let shape = self.shape(encoding);
        let rate = shape.rate.filter(|_| shape.rate != self.rate);
        let bits = shape
            .bits
            .filter(|bits| self.bits.is_some_and(|old| old != *bits));
        let channels = shape.channels.filter(|_| shape.channels != self.channels);
        let new = [
            rate.map(kilohertz),
            bits.map(bit_depth),
            channels.map(channel_count),
        ];
        let new: Vec<_> = new.into_iter().flatten().collect();
        (!new.is_empty()).then(|| new.join(", "))
    }

    /// Whether the length is that of the sound to the sample. Matroska and Windows Media files only say
    /// how long everything in them is together, and some files say nothing.
    pub(super) fn has_exact_length(&self) -> bool {
        self.is_lossless
            && !self.length.is_zero()
            && !matches!(self.format, Format::MatroskaAudio | Format::Wma)
    }

    fn is_dsd(&self) -> bool {
        matches!(self.format, Format::Dsf | Format::Dsdiff)
            || self.bits == Some(1)
            || self.rate.is_some_and(|rate| rate > PCM_RATE)
    }

    /// The numbers that the sound gets in a new file.
    pub(super) fn shape(&self, encoding: Encoding) -> Shape {
        match encoding {
            Encoding::Flac(flac) => Shape {
                rate: flac.rate.or(if self.is_dsd() {
                    Some(DSD_RATE)
                } else {
                    self.rate
                }),
                bits: match self.bits {
                    _ if flac.depth == Depth::Bits24 => Some(FLAC_BITS),
                    _ if flac.depth != Depth::Same => Some(16),
                    _ if self.is_dsd() => Some(FLAC_BITS),
                    _ if !self.is_lossless => Some(16),
                    Some(..=16) => Some(16),
                    Some(_) => Some(FLAC_BITS),
                    None => None,
                },
                channels: self.channels,
            },
            Encoding::Mp3(mp3) => Shape {
                rate: mp3.rate.or(self.rate.map(|rate| match rate {
                    _ if MP3_RATES.contains(&rate) => rate,
                    // A whole fraction loses the least.
                    _ if rate % 11_025 == 0 => 44_100,
                    _ => 48_000,
                })),
                bits: None,
                channels: match mp3.channels {
                    Channels::Mono => Some(1),
                    Channels::Joint | Channels::Separate => {
                        self.channels.map(|count| count.min(MP3_CHANNELS))
                    }
                },
            },
        }
    }

    /// Whether a FLAC file can have precisely this sound.
    pub(super) fn fits_flac(&self) -> bool {
        !self.is_lossless || !self.is_dsd() && self.bits.is_none_or(|bits| bits <= FLAC_BITS)
    }

    /// Whether a FLAC file with these numbers lacks a part of this sound.
    pub(super) fn is_more_than(&self, shape: Shape) -> bool {
        let is_less =
            |new: Option<u32>, old: Option<u32>| new.zip(old).is_some_and(|(new, old)| new < old);
        self.is_lossless
            && (is_less(shape.rate, self.rate)
                || is_less(shape.bits.map(u32::from), self.bits.map(u32::from)))
    }

    /// The highest bitrate that an MP3 file with this sound can have, in kbit/s. Lower sample rates
    /// have lower limits.
    pub(super) fn mp3_limit(&self, encoding: Encoding) -> u16 {
        match self.shape(encoding).rate {
            Some(..=12_000) => 64,
            Some(..=24_000) => 160,
            _ => MP3_BITRATES[0],
        }
    }

    /// About how many bytes the new file is going to have, without its pictures.
    pub(super) fn estimate(&self, encoding: Encoding) -> u64 {
        let shape = self.shape(encoding);
        let millis = u64::try_from(self.length.as_millis()).unwrap_or(u64::MAX);
        let of = |bits: u64| millis.saturating_mul(bits) / 8000;
        let channels = u64::from(shape.channels.unwrap_or(MP3_CHANNELS));
        match encoding {
            Encoding::Mp3(mp3) => {
                let rate = u64::from(mp3.bitrate.usual()) * 1000;
                let limit = u64::from(self.mp3_limit(encoding)) * 1000;
                match mp3.bitrate {
                    Bitrate::Variable(_) if channels == 1 => of(limit.min(rate / 2)),
                    _ => of(limit.min(rate)),
                }
            }
            Encoding::Flac(_) => {
                let bits = u64::from(shape.bits.unwrap_or(16));
                let all = of(u64::from(shape.rate.unwrap_or(44_100)) * bits * channels);
                let usual = all / 10 * 6;
                // Another lossless format has about the size that FLAC gets, and more bits that are all
                // zero take no space.
                if self.is_lossless && shape.rate <= self.rate {
                    usual.min(self.size)
                } else {
                    usual
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::{Flac, Recipe};

    fn usual(target: Target) -> Encoding {
        Recipe::usual(target).encoding
    }

    pub(in crate::convert) fn sound(format: Format, is_lossless: bool) -> Sound {
        Sound {
            format,
            is_lossless,
            bits: is_lossless.then_some(16),
            rate: Some(44_100),
            channels: Some(2),
            length: Duration::from_mins(4),
            size: 30_000_000,
            part: None,
        }
    }

    #[test]
    fn a_new_file_has_what_its_format_can_hold() {
        let song = sound(Format::Wav, true);
        let shape = |sound: &Sound, target| {
            let shape = sound.shape(usual(target));
            (shape.rate.unwrap(), shape.bits, shape.channels.unwrap())
        };
        assert_eq!(shape(&song, Target::Flac), (44_100, Some(16), 2));
        assert_eq!(shape(&song, Target::Mp3), (44_100, None, 2));
        for (rate, bits, channels, flac, mp3) in [
            (96_000, 24, 6, (96_000, Some(24), 6), (48_000, None, 2)),
            (88_200, 32, 1, (88_200, Some(24), 1), (44_100, None, 1)),
            (22_050, 8, 1, (22_050, Some(16), 1), (22_050, None, 1)),
            (2_822_400, 1, 2, (88_200, Some(24), 2), (44_100, None, 2)),
        ] {
            let sound = Sound {
                bits: Some(bits),
                rate: Some(rate),
                channels: Some(channels),
                ..song.clone()
            };
            assert_eq!(shape(&sound, Target::Flac), flac);
            assert_eq!(shape(&sound, Target::Mp3), mp3);
            assert_eq!(sound.fits_flac(), [8, 24].contains(&bits));
        }
        let precise = Sound {
            bits: Some(24),
            rate: Some(96_000),
            channels: Some(6),
            ..song.clone()
        };
        assert_eq!(song.becomes(usual(Target::Mp3)), None);
        assert_eq!(precise.becomes(usual(Target::Flac)), None);
        let what = precise.becomes(usual(Target::Mp3)).unwrap();
        assert_eq!(what, "48 kHz, 2 channels");
        let float = Sound {
            bits: Some(32),
            ..song.clone()
        };
        assert_eq!(float.becomes(usual(Target::Flac)).unwrap(), "24 bit");
        let lossy = sound(Format::Mp3, false);
        assert_eq!(shape(&lossy, Target::Flac), (44_100, Some(16), 2));
        assert!(lossy.fits_flac());
    }

    #[test]
    fn sizes_are_about_right() {
        let wav = Sound {
            size: 42_336_044,
            ..sound(Format::Wav, true)
        };
        assert_eq!(wav.estimate(usual(Target::Mp3)), 7_350_000);
        assert_eq!(wav.estimate(usual(Target::Flac)), 25_401_600);
        let mono = Sound {
            channels: Some(1),
            ..wav.clone()
        };
        assert_eq!(mono.estimate(usual(Target::Mp3)), 3_675_000);
        let small = Sound {
            size: 9_000_000,
            ..sound(Format::MonkeysAudio, true)
        };
        assert_eq!(small.estimate(usual(Target::Flac)), 9_000_000);
        // Neither does it get larger with less in it, but it does with more.
        let precise = Sound {
            bits: Some(24),
            rate: Some(96_000),
            size: 40_000_000,
            ..small.clone()
        };
        let flac = |depth, rate| {
            Encoding::Flac(Flac {
                level: 8,
                depth,
                rate,
            })
        };
        assert_eq!(precise.estimate(flac(Depth::Bits16, None)), 40_000_000);
        let rate = Some(48_000);
        assert_eq!(precise.estimate(flac(Depth::Bits16, rate)), 27_648_000);
        assert_eq!(small.estimate(flac(Depth::Bits24, None)), 9_000_000);
        assert_eq!(small.estimate(flac(Depth::Same, Some(96_000))), 55_296_000);
        // A lossy file only gets larger.
        let lossy = Sound {
            size: 9_000_000,
            ..sound(Format::Mp3, false)
        };
        assert_eq!(lossy.estimate(usual(Target::Flac)), 25_401_600);
    }
}
