//! Paths of Unicode, in any case.

use std::{
    ffi::OsStr,
    fs,
    path::{Component, Path, PathBuf, Prefix},
};

pub(super) fn spelled(path: &Path) -> PathBuf {
    let path = ordinary(path);
    let Ok(real) = fs::canonicalize(&path) else {
        return path;
    };
    let real = ordinary(&real);
    // Before a link or a short name, the real path is another one.
    let is_same = |given: &OsStr, real: &OsStr| folded(given.as_ref()) == folded(real.as_ref());
    let names = path.iter().rev().zip(real.iter().rev());
    let same = names.take_while(|(given, real)| is_same(given, real));
    let same = same.count();
    let given = path.iter().take(path.iter().count() - same);
    let real = real.iter().skip(real.iter().count() - same);
    given.chain(real).collect()
}

/// A path with its drive as `C:` or its share as `\\server\share`. Windows also has longer forms,
/// which most programs do not know.
fn ordinary(path: &Path) -> PathBuf {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return path.to_owned();
    };
    let drive = match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            format!("{}:", char::from(letter.to_ascii_uppercase()))
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            format!(r"\\{}\{}", server.display(), share.display())
        }
        _ => return path.to_owned(),
    };
    let mut ordinary = PathBuf::from(drive);
    ordinary.extend(parts);
    ordinary
}

/// A path to compare with others whatever their case. This is close to what drives do, whose own
/// tables of letters differ.
fn folded(path: &Path) -> PathBuf {
    path.to_string_lossy().to_lowercase().into()
}

/// File choosers and other parts of GTK only take Unicode. Linux and some programs can also give
/// files names that Windows takes for others, unless it gets a path in its [longest form](unlimited):
/// it finds `Album` by `Album.`, and a device by `nul`.
pub(super) fn trouble(path: &Path) -> Option<&'static str> {
    if path.to_str().is_none() {
        return Some("its name is not valid Unicode");
    }
    let path = Path::new(r"C:\").join(path);
    let found = std::path::absolute(&path).ok();
    (found? != path).then_some("Windows takes its name for another one")
}

pub(super) fn within<'a>(path: &'a Path, folder: &Path) -> Option<&'a Path> {
    let mut parts = path.components();
    let mut folders = folder.components();
    let is_same = |part: Component<'_>, own: Component<'_>| {
        folded(part.as_os_str().as_ref()) == folded(own.as_os_str().as_ref())
    };
    folders
        .all(|folder| parts.next().is_some_and(|part| is_same(part, folder)))
        .then_some(parts)
        .map(|rest| rest.as_path())
}

pub(super) fn leads_away(path: &Path, folder: &Path) -> bool {
    let place = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(_) | Prefix::VerbatimDisk(_) => None,
            _ => Some(folded(prefix.as_os_str().as_ref())),
        },
        _ => None,
    };
    place(path).is_some_and(|there| Some(there) != place(folder))
}

pub(super) fn has_other_case(folder: &Path, path: &Path) -> bool {
    let Ok(real) = fs::canonicalize(folder.join(path)) else {
        return false;
    };
    let mut names = path.iter().rev().zip(real.iter().rev());
    names.any(|(known, real)| known != real && folded(known.as_ref()) == folded(real.as_ref()))
}

pub(super) fn to_bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_encoded_bytes()
}

pub(super) fn from_bytes(bytes: Vec<u8>) -> Option<PathBuf> {
    String::from_utf8(bytes).ok().map(PathBuf::from)
}

pub(super) fn for_player(path: &Path) -> String {
    unlimited(path)
}

pub(super) fn unlimited(path: &Path) -> String {
    // This form only has backslashes.
    let path: PathBuf = path.components().collect();
    let path = path.to_string_lossy();
    if path.starts_with(r"\\?\") {
        path.into_owned()
    } else if let Some(share) = path.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{share}")
    } else {
        format!(r"\\?\{path}")
    }
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};

    use super::{super::check, *};
    use crate::{paths::absolute, testing::symlink};

    #[test]
    fn a_path_has_the_case_that_the_drive_has() {
        let dir = tempfile::tempdir().unwrap();
        // The folder for temporary files can have a short name.
        let dir = ordinary(&dir.path().canonicalize().unwrap());
        let real = dir.join("Björk").join("Début");
        fs::create_dir_all(&real).unwrap();
        for given in ["Björk/Début", "björk/DÉBUT", r"BJÖRK\.\début\"] {
            assert_eq!(absolute(&dir.join(given)).unwrap(), real, "{given}");
        }
        let text = real.to_str().unwrap();
        let (drive, rest) = text.split_at(1);
        for given in [
            format!("{}{rest}", drive.to_lowercase()),
            format!(r"\\?\{}", text.to_lowercase()),
        ] {
            assert_eq!(absolute(Path::new(&given)).unwrap(), real, "{given}");
        }
        // What is not there stays as it was given, and so does a link.
        let gone = dir.join("gone");
        assert_eq!(absolute(&gone).unwrap(), gone);
        let link = dir.join("Link");
        symlink(&real, &link).unwrap();
        assert_eq!(absolute(&link).unwrap(), link);
        fs::create_dir(real.join("CD 1")).unwrap();
        assert_eq!(absolute(&link.join("cd 1")).unwrap(), link.join("CD 1"));

        let share = Path::new(r"\\?\UNC\server\Music\Album");
        assert_eq!(ordinary(share), Path::new(r"\\server\Music\Album"));
        assert_eq!(ordinary(Path::new(r"\\?\c:\")), Path::new(r"C:\"));
    }

    #[test]
    fn a_path_gets_the_form_without_a_limit_once() {
        for (path, long) in [
            ("C:/Music/a.flac", r"\\?\C:\Music\a.flac"),
            (r"\\server\Music\a.flac", r"\\?\UNC\server\Music\a.flac"),
        ] {
            assert_eq!(unlimited(Path::new(path)), long);
            assert_eq!(unlimited(Path::new(long)), long);
        }
    }

    #[test]
    fn case_does_not_tell_folders_apart() {
        let folder = Path::new(r"C:\Music");
        for path in [r"C:\Music", r"c:\music\Album", r"C:\MUSIC\a.flac"] {
            assert!(within(Path::new(path), folder).is_some(), "{path}");
        }
        for path in [r"C:\Musicals", r"D:\Music", r"C:\"] {
            assert_eq!(within(Path::new(path), folder), None, "{path}");
        }
        let song = Path::new(r"c:\MUSIC\Album\Song.flac");
        assert_eq!(within(song, folder), Some(Path::new(r"Album\Song.flac")));

        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("Album")).unwrap();
        fs::write(dir.path().join("Album/Song.flac"), b"").unwrap();
        for (path, other) in [
            ("Album/Song.flac", false),
            ("Album/song.flac", true),
            ("album/Song.flac", true),
            ("Album/gone.flac", false),
        ] {
            assert_eq!(has_other_case(dir.path(), Path::new(path)), other, "{path}");
        }
    }

    #[test]
    fn names_that_gtk_or_windows_do_not_find_cannot_be_used() {
        for path in [
            r"C:\Music\日本",
            r"\\server\Music\a.flac",
            ".a",
            "a.b",
            "nulls",
        ] {
            check(Path::new(path)).unwrap();
        }
        for path in [
            r"C:\Music\Album.",
            "Album.",
            "Album ",
            r"Album.\a.flac",
            "nul",
        ] {
            assert!(check(Path::new(path)).is_err(), "{path}");
        }
        for path in [r"C:\Music\Album.", r"\\?\C:\Music\Album.\CD 1"] {
            assert!(absolute(Path::new(path)).is_err(), "{path}");
        }
        let name = OsString::from_wide(&[0x61, 0xd800]);
        assert!(check(&Path::new(r"C:\Music").join(name)).is_err());
        assert_eq!(from_bytes(vec![b'a', 0xff]), None);
    }

    #[test]
    fn only_other_computers_are_away() {
        let (local, share) = (Path::new(r"C:\Music"), Path::new(r"\\server\Music\Album"));
        for path in [r"D:\a.flac", r"\a.flac", "a.flac"] {
            assert!(!leads_away(Path::new(path), local), "{path}");
        }
        let there = Path::new(r"\\SERVER\music\a.flac");
        assert!(leads_away(there, local) && !leads_away(there, share));
        assert!(leads_away(Path::new(r"\\other\Music\a.flac"), share));
    }

    #[test]
    fn the_player_gets_paths_of_any_length() {
        for (path, given) in [
            (r"C:\Music\a%20b.flac", r"\\?\C:\Music\a%20b.flac"),
            (r"C:/Music\a.flac", r"\\?\C:\Music\a.flac"),
            (r"\\server\Music\a.flac", r"\\?\UNC\server\Music\a.flac"),
        ] {
            assert_eq!(for_player(Path::new(path)), given);
        }
    }
}
