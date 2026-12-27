//! Looking for libdvdcss.

use windows::{
    Win32::{Foundation::FreeLibrary, System::LibraryLoader::LoadLibraryW},
    core::w,
};

/// Whether the library is where libdvdread looks for it.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
pub(super) fn has_library() -> bool {
    // SAFETY: The name ends in NUL. What the library does when it is loaded is what it does for the
    // player as well, and nothing keeps the handle after it is freed.
    unsafe {
        let library = LoadLibraryW(w!("libdvdcss-2.dll"));
        library.is_ok_and(|library| FreeLibrary(library).is_ok())
    }
}
