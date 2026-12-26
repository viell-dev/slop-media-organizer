use std::ffi::{CStr, c_void};

pub(super) fn address(name: &CStr) -> *mut c_void {
    #[expect(unsafe_code, reason = "the bindings of GTK have no OpenGL")]
    // SAFETY: The name ends in NUL.
    unsafe {
        libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr())
    }
}
