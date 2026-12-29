//! The files that another program has put on the clipboard, such as the Explorer.

use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, thread, time::Duration};

use windows::{
    Win32::{
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
            },
            Ole::CF_HDROP,
        },
        UI::Shell::{DragQueryFileW, HDROP},
    },
    core::Result as Outcome,
};

/// The clipboard, which no other program can use until this is dropped.
struct Clipboard;

impl Clipboard {
    #[expect(unsafe_code, reason = "the crate has no safe way")]
    fn open() -> Outcome<Self> {
        let mut tries = 25;
        loop {
            // SAFETY: It needs no window to be read.
            match unsafe { OpenClipboard(None) } {
                Ok(()) => return Ok(Self),
                // Another program has it, which is often one that looks at everything that is copied.
                Err(_) if tries > 0 => tries -= 1,
                Err(error) => return Err(error),
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Clipboard {
    #[expect(unsafe_code, reason = "the crate has no safe way")]
    fn drop(&mut self) {
        // SAFETY: This thread has opened it. If it fails, there is nothing left to close.
        _ = unsafe { CloseClipboard() };
    }
}

/// The paths of the files. There are none if the clipboard has something else.
#[expect(unsafe_code, reason = "the crate has no safe way")]
pub(super) fn copied_files() -> Outcome<Vec<PathBuf>> {
    let format = CF_HDROP.0.into();
    let _clipboard = Clipboard::open()?;
    // SAFETY: This only takes a number.
    if unsafe { IsClipboardFormatAvailable(format) }.is_err() {
        return Ok(Vec::new());
    }
    // SAFETY: The clipboard is open, and stays so until the end of this function.
    let files = HDROP(unsafe { GetClipboardData(format) }?.0);
    // SAFETY: Data in this format is a list of files. Without a buffer, this gives the length of a
    // path, or how many there are.
    let length = |place| unsafe { DragQueryFileW(files, place, None) };
    let paths = (0..length(u32::MAX)).map(|place| {
        // The path ends with a zero.
        let mut path = vec![0; length(place) as usize + 1];
        // SAFETY: The function gets the length of the buffer too.
        let written = unsafe { DragQueryFileW(files, place, Some(&mut path)) };
        OsString::from_wide(&path[..written as usize]).into()
    });
    Ok(paths.collect())
}
