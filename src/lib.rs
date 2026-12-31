//! The library, the tag editor and the player as far as they need no display.

#[cfg(windows)]
pub mod apartment;
pub mod cd;
pub mod convert;
pub mod delete;
pub mod disc;
mod encoding;
pub mod environment;
pub mod folder;
pub mod grid;
pub mod held;
pub mod incoming;
pub mod issues;
pub mod languages;
pub mod library;
pub mod loudness;
pub mod lyrics;
pub mod menu_entry;
#[cfg_attr(windows, path = "mounts/windows.rs")]
pub mod mounts;
pub mod musicbrainz;
pub mod natural;
pub mod order;
pub mod paths;
mod pending;
pub mod player;
pub mod rename;
pub mod reorder;
mod stat;
pub mod subtracks;
pub mod synthetic;
pub mod tags;
pub mod tempo;
#[cfg(test)]
mod testing;
pub mod translation;
pub mod update;
pub mod visualizer;

/// The name of the program and of its folders, which `--version` prints as well.
pub const PROGRAM: &str = env!("CARGO_PKG_NAME");

/// What desktops know the app by.
pub const APP_ID: &str = "io.github.viell_dev.MediaOrganizer";

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
