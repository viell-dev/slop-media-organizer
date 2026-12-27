//! Looking for libdvdcss.

/// Whether the library is where libdvdread looks for it.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
pub(super) fn has_library() -> bool {
    // SAFETY: The name ends in NUL. What the library does when it is loaded is what it does for the
    // player as well, and nothing keeps the handle after it is closed.
    unsafe {
        let library = libc::dlopen(c"libdvdcss.so.2".as_ptr(), libc::RTLD_LAZY);
        !library.is_null() && libc::dlclose(library) == 0
    }
}
