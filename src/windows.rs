//! What Windows has to know about the program before it starts.

use ::windows::{
    Win32::{
        System::{
            Console::{ATTACH_PARENT_PROCESS, AttachConsole},
            Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode},
        },
        UI::Shell::SetCurrentProcessExplicitAppUserModelID,
    },
    core::{PCWSTR, w},
};

/// What Windows knows the app by. The installer gives it to the entry in the Start menu, where
/// Windows then finds the name of the app, such as for its media controls.
const ID: PCWSTR = w!("io.github.viell_dev.MediaOrganizer");

/// Write to the console that the program was started from, if it was. Have a drive without a disc
/// fail to open, instead of Windows asking for the disc. Have its windows belong to the app in the
/// Start menu.
#[expect(unsafe_code, reason = "the standard library has no calls for this")]
pub(crate) fn prepare() {
    // SAFETY: The ID is a constant with its end. The other calls have no conditions. The first fails
    // without such a console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        SetErrorMode(SEM_FAILCRITICALERRORS);
        let _ = SetCurrentProcessExplicitAppUserModelID(ID);
    }
}
