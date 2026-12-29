//! What running a program needs of Windows.

use std::{
    os::windows::process::CommandExt as _,
    process::{Child, Command},
};

use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW,
};

/// Have a program go before others if it has a limit, or else leave the processor to them, and open
/// no window for its messages.
///
/// While all processors were busy, FFmpeg took up to 12 seconds to say its version with the usual
/// priority, and a tenth of a second with a higher one.
pub(super) fn prepare(command: &mut Command, has_limit: bool) {
    let priority = if has_limit {
        ABOVE_NORMAL_PRIORITY_CLASS
    } else {
        BELOW_NORMAL_PRIORITY_CLASS
    };
    command.creation_flags((CREATE_NO_WINDOW | priority).0);
}

pub(super) fn started(_child: &Child, _has_limit: bool) {}
