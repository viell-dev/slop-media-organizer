//! The library, the tag editor and the player as far as they need no display.

pub mod disc;
pub mod folder;
pub mod grid;
pub mod issues;
pub mod languages;
pub mod library;
pub mod loudness;
#[cfg_attr(windows, path = "mounts/windows.rs")]
pub mod mounts;
pub mod natural;
pub mod order;
pub mod paths;
pub mod player;
pub mod rename;
pub mod reorder;
mod stat;
pub mod synthetic;
pub mod tags;
#[cfg(test)]
mod testing;
#[cfg(not(windows))]
pub mod update;

/// The name of the program and of its folders, which `--version` prints as well.
pub const PROGRAM: &str = env!("CARGO_PKG_NAME");

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
