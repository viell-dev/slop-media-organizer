//! Listings on Linux, which have only names. The system keeps what a network share told along with
//! them for about a second, so a version costs little right after the listing and a lot later.

use std::{io, path::Path};

use super::{Entry, plain};

/// Nothing needs to be known of a drive to list its folders.
#[derive(Clone, Copy, Default)]
pub(crate) struct Drive(());

pub(super) fn list(folder: &Path, drive: Drive) -> io::Result<Vec<io::Result<Entry>>> {
    plain(folder, drive)
}
