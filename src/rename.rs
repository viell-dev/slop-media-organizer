//! Naming files after their tags, and moving or copying them into folders named after those.

use std::path::Path;

mod folders;
mod lists;
mod name;
mod plan;
mod replace;
mod system;
mod template;
pub mod text;
mod value;
mod work;

pub use plan::{Plan, Refused, Row, Selection, Song};
pub use replace::{Found, Replacement, Replacements, shorten};
pub use template::{
    Action, Case, Condition, Content, Level, Missing, Part, Place, Template, Test, When, Written,
    outline,
};
pub use value::{Kind, Value, is_lossless};
pub use work::{Control, Done, Failure, HALFWAY, Last, Progress, Recovered, Renames, Work};

pub(crate) use name::level;
pub(crate) use plan::{is_there, linked, names_for};
#[cfg(windows)]
pub(crate) use system::sync_drive;
pub(crate) use system::{LONGEST_PATH, can_change, left, longest_name};

/// A path in a form in which names that only differ in capitals are the same, as they are on Windows
/// and macOS.
pub(crate) fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn parent(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// The nearest folder that is there, from this one up.
pub(crate) fn existing(folder: &Path) -> &Path {
    let mut folders = folder.ancestors();
    folders.find(|folder| folder.exists()).unwrap_or(folder)
}
