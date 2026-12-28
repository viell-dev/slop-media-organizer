//! What a thread needs before it asks the Explorer's part of Windows.

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

/// Lets a thread ask the Explorer's part of Windows, until it is dropped.
pub struct Apartment {
    entered: bool,
}

impl Apartment {
    /// Enter it with this thread.
    #[expect(unsafe_code, reason = "the crate has no safe way")]
    #[expect(clippy::new_without_default, reason = "it is not a value")]
    #[must_use]
    pub fn new() -> Self {
        // SAFETY: The thread leaves the apartment again below.
        let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            entered: entered.is_ok(),
        }
    }
}

impl Drop for Apartment {
    #[expect(unsafe_code, reason = "the crate has no safe way")]
    fn drop(&mut self) {
        if self.entered {
            // SAFETY: This goes with the successful call above, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}
