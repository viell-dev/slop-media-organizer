//! Choose one language for both the app and GTK, before starting any thread.

use gtk::glib;
use media_organizer::{PROGRAM, translation::Language};

use super::{appearance::Appearance, key_file};

/// Read only the appearance here. Taking over the index and the other settings, if necessary,
/// is for the process that owns the library.
#[expect(
    unsafe_code,
    reason = "gettext takes the language from the process environment"
)]
pub(super) fn start() {
    let path = glib::user_config_dir().join(PROGRAM).join("settings.ini");
    let language = Appearance::load(&key_file::read(&path))
        .language
        .unwrap_or_else(Language::system);
    language.start();
    // SAFETY: No other thread uses the environment before GTK starts.
    if let Err(error) = unsafe { glib::setenv("LANGUAGE", language.key, true) } {
        eprintln!("Could not set the language for GTK: {error}");
    }
}

/// GTK sets the folder when it starts. In an AppImage that folder was on the build machine.
/// Windows already finds share/locale relative to the DLLs, and a system GTK has its own files.
#[cfg(unix)]
#[expect(unsafe_code, reason = "only gettext has this setting")]
pub(super) fn appimage() {
    use std::{
        env,
        ffi::{CString, c_char},
        os::unix::ffi::OsStrExt,
        path::PathBuf,
    };

    unsafe extern "C" {
        fn bindtextdomain(domain: *const c_char, directory: *const c_char) -> *mut c_char;
    }

    if media_organizer::update::appimage().is_none() {
        return;
    }
    let Some(directory) = env::var_os("APPDIR") else {
        return;
    };
    let folder = PathBuf::from(directory).join("usr/share/locale");
    let path = CString::new(folder.as_os_str().as_bytes()).expect("paths have no NUL");
    for domain in [c"gtk40", c"glib20"] {
        // SAFETY: Both strings are terminated and live through the call. gettext copies the path.
        unsafe {
            bindtextdomain(domain.as_ptr(), path.as_ptr());
        }
    }
}
