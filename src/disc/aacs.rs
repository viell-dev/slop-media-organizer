//! The copy protections of Blu-ray discs, AACS and BD+. Players only read them with libraries that
//! the app cannot come with, and with keys. Only libmpv's log says which of that is missing.

use crate::tr_mark;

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
