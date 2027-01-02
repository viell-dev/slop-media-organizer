//! What renaming needs of the system, in the way that each one has it.

#[cfg_attr(windows, path = "system/windows.rs")]
#[cfg_attr(not(windows), path = "system/unix.rs")]
mod own;

#[cfg(windows)]
pub(crate) use own::sync_drive;
pub(crate) use own::{can_change, left, longest_name};
pub(super) use own::{
    create, keep_attributes, mount, rename, reopen, reserve, symlink, sync, sync_folder,
};

/// The longest name that most drives take, in bytes. Windows counts units of UTF-16 instead, of
/// which no text has more than bytes.
pub(super) const LONGEST_NAME: usize = 255;

/// The longest path that the system takes, also in bytes.
pub(crate) const LONGEST_PATH: usize = if cfg!(windows) { 32_000 } else { 4095 };
