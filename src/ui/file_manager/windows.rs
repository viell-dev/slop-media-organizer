//! Opening folders and web pages without GTK. It would start `Album.exe` if that is beside the
//! folder `Album`, and it needs a program of `GLib` for web pages, which the packages do not have.

use std::path::Path;

use gtk::{gio, prelude::*};
use media_organizer::apartment::Apartment;
use windows::{
    Win32::UI::{
        Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
    core::{HSTRING, PCWSTR, Result as Outcome},
};

/// Show what is in a folder.
pub(super) async fn open(_: &gtk::Window, folder: &Path) -> Result<(), String> {
    // With the separator at its end, the path can only be that of a folder.
    start(HSTRING::from(folder.join("").as_path())).await
}

/// Open a web page.
pub(super) async fn browse(_: &impl IsA<gtk::Widget>, address: &str) -> Result<(), String> {
    start(HSTRING::from(address)).await
}

async fn start(what: HSTRING) -> Result<(), String> {
    let opened = gio::spawn_blocking(move || execute(&what)).await;
    let opened = opened.expect("opening something does not panic");
    opened.map_err(|error| error.message())
}

#[expect(unsafe_code, reason = "the crate has no safe way")]
fn execute(what: &HSTRING) -> Outcome<()> {
    let _apartment = Apartment::new();
    let mut request = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).expect("the size fits"),
        // The thread can end right after this, and the app itself says what went wrong.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(what.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: The size is that of the structure, and the text in it ends with a zero and outlives
    // the call.
    unsafe { ShellExecuteExW(&raw mut request) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This fails without a window of Windows, and does not start the program.
    #[test]
    fn a_program_is_not_taken_for_a_folder() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Album");
        std::fs::write(path.with_extension("cmd"), "@exit").unwrap();
        assert!(execute(&HSTRING::from(path.join("").as_path())).is_err());
    }
}
