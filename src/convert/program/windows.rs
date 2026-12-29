//! What running a program needs of Windows.

use std::{
    os::windows::process::CommandExt as _,
    process::{Child, Command},
};

use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};

/// Have a program leave the processor to others that need it, such as the player, and open no window
/// for its messages.
pub(super) fn prepare(command: &mut Command) {
    command.creation_flags((CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS).0);
}

pub(super) fn started(_child: &Child) {}
