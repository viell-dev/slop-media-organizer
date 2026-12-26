//! Paths of any bytes.

use std::{
    ffi::OsString,
    fmt::Write,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

pub(super) fn spelled(path: &Path) -> PathBuf {
    path.to_owned()
}

pub(super) fn trouble(_path: &Path) -> Option<&'static str> {
    None
}

pub(super) fn within<'a>(path: &'a Path, folder: &Path) -> Option<&'a Path> {
    path.strip_prefix(folder).ok()
}

pub(super) fn leads_away(_path: &Path, _folder: &Path) -> bool {
    false
}

pub(super) fn has_other_case(_folder: &Path, _path: &Path) -> bool {
    false
}

pub(super) fn to_bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_bytes()
}

#[expect(clippy::unnecessary_wraps, reason = "Windows cannot have all of them")]
pub(super) fn from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    Some(OsString::from_vec(bytes).into())
}

/// An address, as libmpv takes only Unicode text and file names need not be that.
pub(super) fn for_player(path: &Path) -> String {
    let mut address = "file://".to_owned();
    for &byte in to_bytes(path) {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            address.push(char::from(byte));
        } else {
            write!(address, "%{byte:02X}").expect("writing to a string works");
        }
    }
    address
}
