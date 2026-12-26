use std::{
    ffi::{CStr, c_void},
    ptr,
};

use windows::{
    Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    core::{PCSTR, w},
};

pub(super) fn address(name: &CStr) -> *mut c_void {
    #[expect(unsafe_code, reason = "the bindings of GTK have no OpenGL")]
    // SAFETY: The name ends in NUL. The library stays, as GTK uses it.
    let found = unsafe {
        let library = GetModuleHandleW(w!("libepoxy-0.dll")).ok();
        library.and_then(|library| GetProcAddress(library, PCSTR(name.as_ptr().cast())))
    };
    found.map_or(ptr::null_mut(), |found| found as *mut c_void)
}
