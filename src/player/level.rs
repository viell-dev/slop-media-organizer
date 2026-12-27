//! How much louder or softer a file is to be played, so that all are about equally loud.

use libmpv2::Mpv;

/// Which of the gain values that a scanner has stored evens out how loud the files are. A file
/// without them plays at its own level.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ReplayGain {
    /// None: each file plays at its own level.
    #[default]
    Off,
    /// The one of the song, so that all songs are about equally loud.
    Track,
    /// The one of the album, so that its songs keep their differences, or else the song's.
    Album,
}

/// A gain with the peak that belongs to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// How much louder it is to be, in decibels.
    gain: f64,
    /// The loudest sample, where 1 is the most that can be played without distortion.
    peak: Option<f64>,
}

impl Level {
    /// The level that these texts of tags give, such as `-6.50 dB` and `0.988`.
    #[must_use]
    pub fn from_texts(gain: Option<&str>, peak: Option<&str>) -> Option<Self> {
        Some(Self {
            gain: number(gain?)?,
            peak: peak.and_then(number),
        })
    }

    /// How many times as loud a file is to be with it.
    fn factor(self) -> f64 {
        let factor = 10_f64.powf(self.gain / 20.0);
        // Louder than this would distort the loudest sample.
        let most = self.peak.filter(|&peak| peak > 0.0).map(f64::recip);
        most.map_or(factor, |most| factor.min(most))
    }
}

/// The stored levels of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels {
    /// The one of the song.
    pub track: Option<Level>,
    /// The one of its album.
    pub album: Option<Level>,
}

impl ReplayGain {
    /// How many times as loud a file is to be. Values that the library has go before those that
    /// libmpv finds in this track of the file, as not every file can store them.
    pub(super) fn factor(self, stored: Levels, mpv: &Mpv, track: &str) -> f64 {
        let level = match self {
            Self::Off => return 1.0,
            _ if stored == Levels::default() => self.in_file(mpv, track),
            Self::Track => stored.track,
            Self::Album => stored.album.or(stored.track),
        };
        level.map_or(1.0, Level::factor)
    }

    /// The level by the values that libmpv has for this track of a file. It has converted those of
    /// Opus files, and has the song's as the album's where a file has none for that. Before mpv
    /// 0.40, there are none without a peak.
    fn in_file(self, mpv: &Mpv, track: &str) -> Option<Level> {
        let album = (self == Self::Album).then(|| of_album(mpv)).flatten();
        album.or_else(|| {
            let kind = if self == Self::Album {
                "album"
            } else {
                "track"
            };
            let value = |name| {
                let name = format!("{track}/replaygain-{kind}-{name}");
                mpv.get_property::<f64>(&name).ok()
            };
            Some(Level {
                gain: value("gain")?,
                peak: value("peak"),
            })
        })
    }
}

/// The level of the album in the tags of a file. If a file has none for the song, libmpv leaves
/// these out for some formats, and older versions have a gain of 0 for others.
fn of_album(mpv: &Mpv) -> Option<Level> {
    let text = |name| {
        let text = mpv.get_property::<String>(&format!("metadata/by-key/{name}"));
        text.ok()
    };
    let gain = text("REPLAYGAIN_ALBUM_GAIN");
    let peak = text("REPLAYGAIN_ALBUM_PEAK");
    Level::from_texts(gain.as_deref(), peak.as_deref()).or_else(|| {
        // It is counted in parts of a decibel, and brings a file to -23 LUFS instead of -18.
        let gain = number(&text("R128_ALBUM_GAIN")?)?;
        Some(Level {
            gain: gain / 256.0 + 5.0,
            peak: None,
        })
    })
}

/// The number that a text starts with, before its unit.
fn number(text: &str) -> Option<f64> {
    let mut parts = text
        .trim_ascii_start()
        .split(|c: char| c == 'd' || c.is_whitespace());
    let number: f64 = parts.next()?.parse().ok()?;
    number.is_finite().then_some(number)
}
