//! The **Rename Files** window, which shows what the selected files are going to be called with a
//! template, and the windows in which templates are made. The parts of a computed column are edited
//! in the same way.

mod editor;
mod part;
pub(super) mod parts;
pub(super) mod picker;
mod templates;
mod tree;
mod window;

use std::{collections::HashSet, path::PathBuf};

use media_organizer::{
    rename::{Failure, Last, Plan, Refused, Replacements, Song},
    tags::Custom,
};

pub(super) use self::{
    templates::Templates,
    window::{RenameFiles, open},
};

/// What the window is opened with.
pub(super) struct Opening {
    /// The selected files.
    pub(super) songs: Vec<Song>,
    pub(super) custom: Custom,
    /// The library folders.
    pub(super) folders: Vec<PathBuf>,
    /// Folders that are never removed, and whose other files belong to no album.
    pub(super) shared: HashSet<PathBuf>,
    pub(super) replacements: Replacements,
    /// The file with the templates.
    pub(super) templates: PathBuf,
    /// The last rename, if it can be undone.
    pub(super) last: Option<Last>,
    /// Whether one that was interrupted is still halfway.
    pub(super) halfway: bool,
}

/// What the window has the library do with the names of files.
#[derive(Debug)]
pub(super) enum Renaming {
    /// Carry out a plan. What there is to do for it is found where the work is done, as that reads
    /// the folders of discs.
    Do(Box<Plan>),
    /// Undo the last rename.
    Undo,
    /// Put back or finish one that was interrupted.
    Recover,
    /// Leave the files of an interrupted rename as they are.
    Abandon,
}

/// What came of that.
#[derive(Debug)]
pub(super) enum Renamed {
    /// The files have their new names, or their old ones again, and the library has followed.
    Done {
        /// What there is to know about files that were left out, or that are left.
        notes: Vec<String>,
        /// Whether this has undone the last rename.
        undone: bool,
    },
    /// Nothing was renamed, as the plan is not to be carried out.
    Refused(Refused),
    /// Nothing was renamed.
    Failed(Failure),
    /// The last rename cannot be undone, for these reasons.
    NotUndone(Vec<String>),
    /// No rename is halfway anymore. Files of an interrupted one have their old names again, or all
    /// have the new ones.
    Recovered,
    /// An interrupted rename is forgotten.
    Abandoned,
}
