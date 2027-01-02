//! Paths of any bytes.

use std::{
    ffi::{OsStr, OsString},
    fmt::Write,
    fs,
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

pub(super) fn has_other_case(folder: &Path, path: &Path) -> bool {
    let mut folder = folder.to_owned();
    let mut changed = false;
    for known in path {
        let Some(name) = listed(&folder, known) else {
            return false;
        };
        changed |= name != known;
        folder.push(name);
    }
    changed
}

/// A share or a USB drive can still find the file by its old name. Only the listing tells
/// whether that name itself is there, as it can be beside another link to the same file.
fn listed(folder: &Path, known: &OsStr) -> Option<OsString> {
    let lower = |name: &OsStr| {
        name.to_str()
            .map_or_else(|| name.to_ascii_lowercase(), |s| s.to_lowercase().into())
    };
    let wanted = lower(known);
    let mut other = None;
    for item in fs::read_dir(folder).ok()? {
        let name = item.ok()?.file_name();
        if name == known {
            return Some(name);
        }
        if lower(&name) == wanted {
            other = Some(name);
        }
    }
    other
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Give the check the old path as if the drive still found the file by it.
    #[test]
    fn a_file_or_a_folder_can_have_other_capitals() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("Album/Disc")).unwrap();
        fs::write(root.join("Album/Disc/Été.flac"), []).unwrap();
        for (path, other) in [
            ("Album/Disc/Été.flac", false),
            ("Album/Disc/été.flac", true),
            ("Album/disc/Été.flac", true),
            ("ALBUM/Disc/Été.flac", true),
            ("album/DISC/ÉTÉ.flac", true),
            ("album/Disc/gone.flac", false),
            ("album/Disc/Été.flac/song.flac", false),
        ] {
            assert_eq!(has_other_case(root, Path::new(path)), other, "{path}");
        }
    }

    #[test]
    fn two_links_that_differ_only_in_capitals_are_both_there() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let [one, other] = ["Song.flac", "song.flac"].map(Path::new);
        fs::write(root.join(one), []).unwrap();
        if root.join(other).exists() {
            // This drive already finds the file by both names.
            assert!(has_other_case(root, other));
            return;
        }
        fs::hard_link(root.join(one), root.join(other)).unwrap();
        assert!(!has_other_case(root, one));
        assert!(!has_other_case(root, other));
    }

    #[test]
    fn names_need_not_be_unicode() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let [one, other, different] =
            [b"\xffa", b"\xffA", b"\xfeA"].map(|bytes| Path::new(OsStr::from_bytes(bytes)));
        fs::write(root.join(one), []).unwrap();
        assert!(has_other_case(root, other));
        assert!(!has_other_case(root, different));
    }
}
