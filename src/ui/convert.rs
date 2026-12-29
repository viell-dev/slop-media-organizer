//! The **Convert Files** window, which makes copies of the selected files in another format.

mod advanced;
mod table;
mod widgets;
mod window;

use std::path::PathBuf;

use media_organizer::{library::RenamedFiles, rename::Song, tags::Custom};

pub(super) use self::window::open;

#[cfg(test)]
pub(super) use self::advanced::tests::the_usual_settings_come_first;

/// What the window is opened with.
pub(super) struct Opening {
    /// The selected files.
    pub(super) songs: Vec<Song>,
    /// Where it gets the settings from.
    pub(super) settings: Box<dyn Fn() -> Settings>,
    /// Opens the page of the settings about the programs over a window, and calls back once other
    /// settings are in use.
    pub(super) change: Change,
    /// The file with the choices of the advanced view.
    pub(super) choices: PathBuf,
    /// Takes the new files.
    pub(super) made: Box<dyn Fn(RenamedFiles)>,
}

type Change = Box<dyn Fn(&gtk::Window, Box<dyn Fn()>)>;

/// The settings that a conversion depends on.
#[derive(Default)]
pub(super) struct Settings {
    pub(super) custom: Custom,
    /// The library folders.
    pub(super) libraries: Vec<PathBuf>,
    /// The program that the user has chosen.
    pub(super) program: Option<PathBuf>,
    /// The folder for programs.
    pub(super) programs: PathBuf,
}
