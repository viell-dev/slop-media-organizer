//! Files that another program keeps from this one. Only Windows lets a program do that.

use std::{
    io, thread,
    time::{Duration, Instant},
};

use crate::issues::is_in_use;

/// How long a backup, a scan for viruses or the like may take with a file that the app needs now.
const PATIENCE: Duration = Duration::from_secs(3);

const PAUSE: Duration = Duration::from_millis(50);

/// Do something with a file, and try again for a while if another program keeps it.
///
/// # Errors
/// Returns the last error of `attempt`.
pub fn patiently<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let start = Instant::now();
    loop {
        match attempt() {
            Err(error) if is_in_use(&error) && start.elapsed() < PATIENCE => thread::sleep(PAUSE),
            result => return result,
        }
    }
}
