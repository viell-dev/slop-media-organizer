//! What there is to choose about new files besides their format.

use super::Target;
use crate::tr;

/// The bitrates that MP3 has for its higher sample rates, in kbit/s, the best first.
pub const MP3_BITRATES: [u16; 14] = [
    320, 256, 224, 192, 160, 128, 112, 96, 80, 64, 56, 48, 40, 32,
];

/// The sample rates that MP3 has, the highest first.
pub const MP3_RATES: [u32; 9] = [
    48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8000,
];

/// What each step of the variable bitrate often comes to for two channels, in kbit/s.
const MP3_QUALITIES: [u16; 10] = [245, 225, 190, 175, 165, 130, 115, 100, 85, 65];

/// The highest level of FLAC that every player has to support.
const FLAC_STREAMABLE: u8 = 10;

/// How the sound is changed.
const FILTER: &str = "-af";

/// The options of LAME that are not among the settings, or not with every value.
const MP3_OPTIONS: [&str; 4] = ["-cutoff", "-reservoir", "-copyright", "-original"];

/// The same for FLAC.
const FLAC_OPTIONS: [&str; 12] = [
    "-frame_size",
    "-lpc_type",
    "-lpc_passes",
    "-lpc_coeff_precision",
    "-min_prediction_order",
    "-max_prediction_order",
    "-prediction_order_method",
    "-min_partition_order",
    "-max_partition_order",
    "-ch_mode",
    "-exact_rice_parameters",
    "-multi_dim_quant",
];

/// How new files are made.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Recipe {
    /// The format, with what its encoder is told.
    pub encoding: Encoding,
    /// What else FFmpeg is told.
    pub options: Options,
    /// Whether they get the tags and the subtracks.
    pub tags: bool,
    /// Whether they get the pictures.
    pub pictures: bool,
    /// Whether files that have the format already are converted too. They are in any case if all of
    /// the files have it.
    pub again: bool,
    /// What becomes of a file whose new name something else has.
    pub taken: Taken,
}

/// More options for FFmpeg.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Options {
    /// The filter for the sound, or several with commas between them.
    pub(super) filter: Option<String>,
    /// The options for the encoder, each followed by its value.
    pub(super) encoder: Vec<String>,
}

/// A format with what its encoder is told.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Encoding {
    /// FLAC.
    Flac(Flac),
    /// MP3.
    Mp3(Mp3),
}

/// What there is to choose for FLAC.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Flac {
    /// How much effort goes into making the file small, from 0 to 12. The sound is the same.
    pub level: u8,
    /// The bits of each sample.
    pub depth: Depth,
    /// Samples per second, if not those of the file.
    pub rate: Option<u32>,
}

/// How many bits the samples of a FLAC file get.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Depth {
    /// As many as the file has, up to 24.
    Same,
    /// 24 bits.
    Bits24,
    /// 16 bits, with a little noise that hides where the others were cut off.
    Bits16,
    /// 16 bits. The others are cut off.
    Bits16Plain,
}

/// What there is to choose for MP3.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Mp3 {
    /// How large the files get.
    pub bitrate: Bitrate,
    /// What becomes of the two channels.
    pub channels: Channels,
    /// How long LAME looks for the best way to store the sound, from 0 for the longest to 9.
    pub effort: Option<u8>,
    /// Samples per second, if not those of the file.
    pub rate: Option<u32>,
    /// The highest tone in the file, in hertz.
    pub cutoff: Option<u32>,
}

/// How LAME decides on the size of an MP3 file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Bitrate {
    /// As much as each part of the sound needs for this quality, from 0 for the best to 9.
    Variable(u8),
    /// Always this many kbit/s.
    Constant(u16),
    /// This many kbit/s on average.
    Average(u16),
}

/// How the channels of an MP3 file are stored.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Channels {
    /// Together where that takes less space.
    Joint,
    /// Each on its own.
    Separate,
    /// Mixed into one.
    Mono,
}

/// What becomes of a file whose new name something else has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Taken {
    /// It is left out.
    LeaveOut,
    /// The new file gets a number after its name.
    Number,
}

impl Recipe {
    /// What the app does if nobody chooses anything else.
    #[must_use]
    pub const fn usual(target: Target) -> Self {
        Self {
            encoding: match target {
                Target::Flac => Encoding::Flac(Flac {
                    level: 8,
                    depth: Depth::Same,
                    rate: None,
                }),
                Target::Mp3 => Encoding::Mp3(Mp3 {
                    bitrate: Bitrate::Variable(0),
                    channels: Channels::Joint,
                    effort: None,
                    rate: None,
                    cutoff: None,
                }),
            },
            options: Options {
                filter: None,
                encoder: Vec::new(),
            },
            tags: true,
            pictures: true,
            again: false,
            taken: Taken::LeaveOut,
        }
    }

    /// The format of the new files.
    #[must_use]
    pub const fn target(&self) -> Target {
        match self.encoding {
            Encoding::Flac(_) => Target::Flac,
            Encoding::Mp3(_) => Target::Mp3,
        }
    }
}

impl Flac {
    /// Whether every player has to support files like this.
    pub(super) const fn is_streamable(&self) -> bool {
        self.level <= FLAC_STREAMABLE
    }
}

impl Bitrate {
    /// About how many kbit/s that comes to for two channels.
    #[must_use]
    pub fn usual(self) -> u16 {
        match self {
            Self::Variable(quality) => MP3_QUALITIES[usize::from(quality).min(9)],
            Self::Constant(rate) | Self::Average(rate) => rate,
        }
    }
}

impl Options {
    /// Read what a user has written. Texts with spaces are in quotation marks.
    ///
    /// # Errors
    /// Returns what is wrong with the text, as a sentence.
    pub fn read(text: &str, target: Target) -> Result<Self, String> {
        let known = match target {
            Target::Flac => &FLAC_OPTIONS[..],
            Target::Mp3 => &MP3_OPTIONS,
        };
        let mut read = Self::default();
        let mut words = words(text)?.into_iter();
        while let Some(word) = words.next() {
            // All of the sound is meant in any case.
            let name = word.strip_suffix(":a").unwrap_or(&word);
            let is_filter = [FILTER, "-filter"].contains(&name);
            // FFmpeg takes what belongs to no option for the name of one more file to write, and it
            // would replace a file with that name. So the app has to know that a value follows.
            if !is_filter && !known.contains(&name) {
                return Err(tr!(
                    // Translators: {word} is what the user typed. {options} lists FFmpeg options.
                    "“{word}” is no option that can be used here. There are {options}.",
                    word,
                    options = format!("{FILTER}, {}", known.join(", "))
                ));
            }
            let Some(value) = words.next() else {
                return Err(tr!("A value is missing after “{word}”.", word));
            };
            if is_filter {
                read.filter = Some(value);
            } else {
                read.encoder.extend([name.to_owned(), value]);
            }
        }
        Ok(read)
    }

    /// Whether the sound goes through a filter, which can do anything to it.
    #[must_use]
    pub const fn has_filter(&self) -> bool {
        self.filter.is_some()
    }
}

/// Divide a text into words.
fn words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for character in text.chars() {
        match character {
            _ if quote == Some(character) => quote = None,
            '"' | '\'' if quote.is_none() => {
                quote = Some(character);
                word.get_or_insert_default();
            }
            _ if character.is_whitespace() && quote.is_none() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(character),
        }
    }
    if quote.is_some() {
        return Err(tr!("A quotation mark is missing in the options.").to_owned());
    }
    words.extend(word);
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_pairs_of_a_known_name_and_a_value() {
        let read = |text| Options::read(text, Target::Mp3).unwrap();
        assert_eq!(read(" "), Options::default());
        let all = read("-reservoir 0  -af \"volume = -3dB\" -cutoff:a '17500'");
        assert_eq!(all.encoder, ["-reservoir", "0", "-cutoff", "17500"]);
        assert_eq!(all.filter.as_deref(), Some("volume = -3dB"));
        // The last one counts, as in FFmpeg.
        let last = read("-af one -filter:a 'two \"2\"'");
        assert_eq!(last.filter.as_deref(), Some("two \"2\""));
        assert!(last.has_filter() && last.encoder.is_empty());
        // Whatever follows an option is its value.
        assert_eq!(read("-original -y").encoder, ["-original", "-y"]);
        assert_eq!(read("-original ''").encoder, ["-original", ""]);
    }

    #[test]
    fn no_option_can_name_one_more_file() {
        for (wrong, reason) in [
            ("new.mp3", "“new.mp3” is no option"),
            ("-vn new.mp3", "“-vn” is no option"),
            ("-reservoir 0 new.mp3", "“new.mp3” is no option"),
            ("-reservoir 0 1", "“1” is no option"),
            ("-lpc_type cholesky", "“-lpc_type” is no option"),
            ("-filter:v null", "“-filter:v” is no option"),
            ("-reservoir", "A value is missing after “-reservoir”."),
            ("-af \"volume=2", "A quotation mark is missing"),
        ] {
            let error = Options::read(wrong, Target::Mp3).unwrap_err();
            assert!(error.starts_with(reason), "{error}");
        }
        let error = Options::read("-vn", Target::Mp3).unwrap_err();
        let known = "There are -af, -cutoff, -reservoir, -copyright, -original.";
        assert!(error.ends_with(known), "{error}");
        assert!(Options::read("-lpc_type cholesky", Target::Flac).is_ok());
    }
}
