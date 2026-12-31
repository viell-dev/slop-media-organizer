//! What Windows has to know about the program before it starts, and what it knows about it.

use std::time::Duration;

use ::windows::{
    Win32::{
        Foundation::FILETIME,
        System::{
            Console::{ATTACH_PARENT_PROCESS, AttachConsole},
            Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetErrorMode},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
        UI::{
            Shell::SetCurrentProcessExplicitAppUserModelID,
            WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
        },
    },
    core::{PCWSTR, w},
};

/// What Windows knows the app by. The installer gives it to the entry in the Start menu, where
/// Windows then finds the name of the app, such as for its media controls.
const ID: PCWSTR = w!("io.github.viell_dev.MediaOrganizer");

/// Write to the console that the program was started from, if it was. Have a drive without a disc
/// fail to open, instead of Windows asking for the disc. Have its windows belong to the app in the
/// Start menu. If the user has started it, a copy of the app that is open already may come to the front,
/// which Windows does not let it do by itself.
#[expect(unsafe_code, reason = "the standard library has no calls for this")]
pub(crate) fn prepare() {
    // SAFETY: The ID is a constant with its end. The other calls have no conditions. The first fails
    // without such a console.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        SetErrorMode(SEM_FAILCRITICALERRORS);
        let _ = SetCurrentProcessExplicitAppUserModelID(ID);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// When this process was started, on the clock of Windows.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
pub(crate) fn started() -> Option<Duration> {
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: The handle is of this process and needs no closing. The times are written to variables.
    let read = unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &raw mut created,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        )
    };
    read.ok()?;
    let steps = u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime);
    Some(Duration::from_micros(steps / 10))
}
