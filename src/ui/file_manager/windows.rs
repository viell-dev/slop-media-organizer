//! Opening folders without GTK, which would start `Album.exe` if that is beside the folder `Album`.

use std::path::Path;

use gtk::gio;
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
    let folder = HSTRING::from(folder.join("").as_path());
    let opened = gio::spawn_blocking(move || explore(&folder)).await;
    let opened = opened.expect("opening a folder does not panic");
    opened.map_err(|error| error.message())
}

#[expect(unsafe_code, reason = "the crate has no safe way")]
fn explore(folder: &HSTRING) -> Outcome<()> {
    let _apartment = Apartment::new();
    let mut request = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).expect("the size fits"),
        // The thread can end right after this, and the app itself says what went wrong.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: The size is that of the structure, and the path in it ends with a zero and outlives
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
        assert!(explore(&HSTRING::from(path.join("").as_path())).is_err());
    }
}
