//! The copy protections of Blu-ray discs, AACS and BD+. Players only read them with libraries that
//! the app cannot come with, and with keys. Only libmpv's log says which of that is missing.

use std::path::Path;

use crate::tr_mark;

/// Linux lists the drives here that programs can send commands to, once its part for that is there.
const DRIVES: &str = "/sys/class/scsi_generic";

/// The number that Linux has given to all drives for discs.
#[cfg(target_os = "linux")]
const DISC_DRIVES: u32 = 11;

const NO_LIBRARY: &str = tr_mark!(
    // Translators: In “The file cannot be played: {reason}”. “It” is the Blu-ray disc.
    "it is copy-protected, and neither the library libaacs nor that of \
     MakeMKV was found"
);
const NO_FILE: &str = tr_mark!(
    // Translators: In “The file cannot be played: {reason}”. “It” is the Blu-ray disc.
    "it is copy-protected, and the library libaacs has found no file with keys, \
     KEYDB.cfg"
);
const NO_KEY: &str = tr_mark!(
    // Translators: In “The file cannot be played: {reason}”. “It” is the Blu-ray disc.
    "it is copy-protected, and the file KEYDB.cfg has no key for it"
);
const REFUSED: &str = tr_mark!(
    // Translators: In “The file cannot be played: {reason}”. “It” is the Blu-ray disc.
    "it is copy-protected, the file KEYDB.cfg has no key for it, and the drive \
     does not give one out"
);
/// The library of `MakeMKV` does not say why it could not open a disc.
const LOCKED: &str = tr_mark!(
    // Translators: In “The file cannot be played: {reason}”. “It” is the Blu-ray disc.
    "it is copy-protected, and could not be unlocked. With MakeMKV, its own key \
     can be missing or out of date"
);
const NO_DRIVES: &str = tr_mark!(
    // Translators: In “The file cannot be played: {reason}”. “It” is the Blu-ray disc. Keep “sg”.
    "it is copy-protected, and could not be unlocked. MakeMKV needs the kernel \
     module sg to find a drive, and it is not loaded"
);
const NO_BD_PLUS: &str = tr_mark!(
    // Translators: In “The file cannot be played: {reason}”. “It” is the Blu-ray disc.
    "it has the second copy protection BD+, and the library libbdplus was not \
     found"
);
const BD_PLUS: &str = tr_mark!(
    // Translators: In “The file cannot be played: {reason}”. “It” is the Blu-ray disc.
    "it has the second copy protection BD+, and the library libbdplus could not \
     undo that"
);

/// What libmpv says about a disc, and what is missing then.
const CAUSES: [(&str, &str); 10] = [
    ("cannot find libaacs", NO_LIBRARY),
    ("AACS error: missing config file", NO_FILE),
    ("AACS error: no matching processing key", NO_KEY),
    ("AACS error: no matching device key", NO_KEY),
    // It is a copy, and the drive with the disc could have helped.
    ("AACS error: MMC open failed", NO_KEY),
    ("AACS error: no valid certificate", REFUSED),
    ("AACS error: certificate has been revoked", REFUSED),
    ("AACS error", LOCKED),
    ("cannot find libbdplus", NO_BD_PLUS),
    ("Cannot decrypt BD+", BD_PLUS),
];

/// Why a disc could not be opened, if a message of libmpv says that a protection is the cause.
pub(crate) fn cause(message: &str) -> Option<&'static str> {
    let mut causes = CAUSES.into_iter();
    let cause = causes.find(|(known, _)| message.contains(known));
    cause.map(|(_, cause)| cause)
}

/// The same cause, or a more exact one that has to do with the place of the disc.
pub(super) fn narrowed(cause: &'static str, place: &Path) -> &'static str {
    if cause == LOCKED && is_in_drive(place) && !Path::new(DRIVES).exists() {
        NO_DRIVES
    } else {
        cause
    }
}

#[cfg(target_os = "linux")]
fn is_in_drive(place: &Path) -> bool {
    let found = rustix::fs::stat(place);
    found.is_ok_and(|found| rustix::fs::major(found.st_dev) == DISC_DRIVES)
}

/// Other systems let `MakeMKV` find every drive.
#[cfg(not(target_os = "linux"))]
fn is_in_drive(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_that_is_not_in_a_drive_does_not_wait_for_the_drives() {
        let folder = tempfile::tempdir().unwrap();
        for cause in [LOCKED, NO_KEY] {
            assert_eq!(narrowed(cause, folder.path()), cause);
        }
    }
}
