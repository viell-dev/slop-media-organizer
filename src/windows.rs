//! What Windows has to know about the program before it starts.

use ::windows::Win32::System::{
    Console::{ATTACH_PARENT_PROCESS, AttachConsole},
    Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode},
};

/// Write to the console that the program was started from, if it was. Have a drive without a disc
/// fail to open, instead of Windows asking for the disc.
#[expect(unsafe_code, reason = "the standard library has no calls for this")]
pub(crate) fn prepare() {
    // SAFETY: Neither call has conditions. The first fails without such a console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        SetErrorMode(SEM_FAILCRITICALERRORS);
    }
}
