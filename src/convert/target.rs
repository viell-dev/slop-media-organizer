//! The formats that files can be converted to.

use crate::tags::Format;

/// A format that the app can make.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Target {
    /// FLAC at level 8.
    Flac,
    /// MP3 with the best variable bitrate.
    Mp3,
}

impl Target {
    /// All of them, in the order that they are offered.
    pub const ALL: [Self; 2] = [Self::Flac, Self::Mp3];

    /// What it is called.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Flac => "FLAC",
            Self::Mp3 => "MP3",
        }
    }

    /// What it is good for.
    #[must_use]
    pub const fn about(self) -> &'static str {
        match self {
            Self::Flac => {
                "Lossless: the sound stays exactly as it is. Files are about half as large as WAV."
            }
            Self::Mp3 => {
                "Lossy: small files that play everywhere. Best variable quality (V0), often about \
                 245 kbit/s."
            }
        }
    }

    /// Whether it keeps the sound as it is.
    #[must_use]
    pub const fn is_lossless(self) -> bool {
        matches!(self, Self::Flac)
    }

    /// The format that the new files have.
    #[must_use]
    pub const fn format(self) -> Format {
        match self {
            Self::Flac => Format::Flac,
            Self::Mp3 => Format::Mp3,
        }
    }

    /// The extension of the new files, and FFmpeg's name of the format.
    pub(super) const fn extension(self) -> &'static str {
        match self {
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
        }
    }

    /// FFmpeg's name of what makes it. Some builds do not have all of them.
    pub(super) const fn encoder(self) -> &'static str {
        match self {
            Self::Flac => "flac",
            Self::Mp3 => "libmp3lame",
        }
    }
}
