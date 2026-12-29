//! Making copies of songs in another format, with FFmpeg as the program that does it.
//!
//! No file that is there is changed or replaced. The app writes the tags of the new files itself, and
//! checks what it can: that all of a lossless file could be read, and that a new FLAC file has
//! precisely the sound that the encoder was given.

use std::path::PathBuf;

use crate::{rename::Replacements, tags::Custom};

mod check;
mod encode;
mod plan;
mod program;
mod recipe;
mod rip;
mod sound;
mod target;
#[cfg(test)]
mod tests;
mod work;

pub use plan::{Fate, Place, Plan, Row, Selection, noun};
pub use program::{Broken, Origin, Program, Search};
pub use recipe::{
    Bitrate, Channels, Depth, Encoding, Flac, MP3_BITRATES, MP3_RATES, Mp3, Options, Recipe, Taken,
};
pub use rip::{Disc, Naming, Ripping};
pub use sound::Sound;
pub use target::Target;
pub use work::{Done, Event, Work};

/// The settings of the user that new files depend on.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// The tags with their fields.
    pub custom: Custom,
    /// The library folders.
    pub libraries: Vec<PathBuf>,
    /// What cannot be in a name.
    pub replacements: Replacements,
}

/// The name of the folder at the top of a library folder for new files.
pub const FOLDER: &str = "converted";
