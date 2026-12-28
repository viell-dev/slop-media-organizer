//! File names inside CUE sheets and album playlists.

use std::{
    borrow::Cow,
    collections::HashMap,
    ffi::OsStr,
    path::{Component, Path, PathBuf},
};

use gtk::glib;

use super::parent;
use crate::{
    encoding::{Encoding, decode},
    paths,
    subtracks::file_name,
};

pub(super) fn is_playlist(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("m3u") || ext.eq_ignore_ascii_case("m3u8"))
}

/// The files getting new paths, indexed by their old paths. A playlist entry can only match
/// one of the selected songs. Never look up a path from a playlist on disk.
#[derive(Default)]
pub(super) struct Moves {
    songs: HashMap<PathBuf, PathBuf>,
    others: HashMap<PathBuf, PathBuf>,
}

pub(super) fn key(path: &Path) -> Cow<'_, Path> {
    if cfg!(windows) {
        PathBuf::from(super::key(path)).into()
    } else {
        path.into()
    }
}

impl Moves {
    pub fn add(&mut self, from: &Path, to: &Path, song: bool) {
        if from == to {
            return;
        }
        let map = if song {
            &mut self.songs
        } else {
            &mut self.others
        };
        map.insert(key(from).into_owned(), to.to_owned());
    }

    /// A CUE sheet can name a companion, or move away from a recording that stays.
    fn for_sheet(&self, file: &Path) -> PathBuf {
        let path = key(file);
        self.songs
            .get(&*path)
            .or_else(|| self.others.get(&*path))
            .cloned()
            .unwrap_or_else(|| file.to_owned())
    }
}

/// A file that gets other names in it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Rewrite {
    pub before: Vec<u8>,
    pub after: Vec<u8>,
}

/// What became of the names.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Followed {
    /// The new text, or `None` if it stays as it is.
    pub after: Option<Vec<u8>>,
    /// Unmatched names whose encoding is a guess.
    pub unsure: bool,
    /// An M3U8 file that is not UTF-8.
    pub invalid: bool,
    /// New names that cannot be written, each with the file as it is now.
    pub unwritable: Vec<(PathBuf, String)>,
}

/// Have the names follow the files. A CUE sheet can look for another extension. A playlist
/// can only check for a name in its own folder, to warn about an uncertain encoding.
pub(super) fn follow(
    bytes: &[u8],
    (old, new): (&Path, &Path),
    mut find: impl FnMut(&Path, bool) -> Option<PathBuf>,
    moved: &Moves,
) -> Followed {
    let mut followed = Followed::default();
    let playlist = is_playlist(old);
    if playlist && moved.songs.is_empty() {
        return followed;
    }
    let (encoding, text) = decode(bytes);
    if encoding != Encoding::Utf8
        && old
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("m3u8"))
    {
        followed.invalid = true;
        return followed;
    }
    let (from, to) = (parent(old), parent(new));
    let mut written = String::with_capacity(text.len());
    for line in text.split_inclusive(['\r', '\n']) {
        let range = if playlist {
            entry(line)
        } else {
            file_name(line)
        };
        let Some((start, end)) = range else {
            written.push_str(line);
            continue;
        };
        let name = &line[start..end];
        let changed = if playlist {
            in_playlist(name, from, to, moved)
        } else {
            in_sheet(name, from, to, moved, &mut find, &mut followed.unsure)
        };
        let Some((file, replacement)) = changed else {
            if playlist
                && encoding == Encoding::Windows
                && !followed.unsure
                && !name.is_ascii()
                && !name.contains(['/', '\\', ':'])
            {
                followed.unsure = find(&from.join(name), true).is_none();
            }
            written.push_str(line);
            continue;
        };
        if !encoding.has(&replacement)
            || replacement.contains(['\n', '\r'])
            || !playlist && replacement.contains('"')
        {
            followed.unwritable.push((file, replacement));
            written.push_str(line);
            continue;
        }
        written.push_str(&line[..start]);
        // An unquoted name in a CUE sheet ends with the first space.
        let bare = !playlist && !line[..start].ends_with('"') && replacement.contains([' ', '\t']);
        let mark = if bare { "\"" } else { "" };
        written.extend([mark, &replacement, mark]);
        written.push_str(&line[end..]);
    }
    followed.unsure &= encoding == Encoding::Windows;
    followed.after = (written != text).then(|| encoding.encode(&written));
    followed
}

fn in_sheet(
    name: &str,
    from: &Path,
    to: &Path,
    moved: &Moves,
    find: &mut impl FnMut(&Path, bool) -> Option<PathBuf>,
    unsure: &mut bool,
) -> Option<(PathBuf, String)> {
    let path = lexical(&from.join(name.replace('\\', "/")));
    if paths::leads_away(&path, from) {
        return None;
    }
    let exact = find(&path, true);
    let same = exact.is_some();
    let Some(file) = exact.or_else(|| find(&path, false)) else {
        *unsure |= !name.is_ascii();
        return None;
    };
    let mut target = moved.for_sheet(&file);
    if !same && let Some(extension) = path.extension() {
        // Players also look for a recording converted from the one named in the sheet.
        target.set_extension(extension);
    }
    if target == path && (from == to || Path::new(name).is_absolute()) {
        return None;
    }
    let relative = relative(to, &target);
    Some((file, slashes(&relative)))
}

/// A playlist has one path per line. A leading # introduces a comment or a directive.
fn entry(line: &str) -> Option<(usize, usize)> {
    let rest = line.trim_start_matches(['\u{feff}', ' ', '\t']);
    let name = rest.trim_end_matches(['\r', '\n', ' ', '\t']);
    if name.is_empty() || name.starts_with('#') || name.contains('\0') {
        return None;
    }
    let start = line.len() - rest.len();
    Some((start, start + name.len()))
}

fn in_playlist(name: &str, from: &Path, to: &Path, moved: &Moves) -> Option<(PathBuf, String)> {
    let address = name
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("file://"));
    let path = if address {
        let (path, host) = glib::filename_from_uri(name).ok()?;
        if host.is_some_and(|host| !host.eq_ignore_ascii_case("localhost")) {
            return None;
        }
        path
    } else {
        if name.contains("://") || name.starts_with("//") || name.starts_with(r"\\") {
            return None;
        }
        PathBuf::from(name.replace('\\', "/"))
    };
    let file = lexical(&from.join(&path));
    let target = moved.songs.get(&*key(&file))?;
    if lexical(&to.join(&path)) == *target {
        return None;
    }
    let written = if address {
        glib::filename_to_uri(target, None).ok()?.to_string()
    } else {
        let path = if path.is_absolute() {
            Cow::Borrowed(target.as_path())
        } else {
            relative(to, target)
        };
        let mut text = slashes(&path);
        // A new name may look like a comment. Give it an explicit folder.
        if text.starts_with(['#', ' ', '\t']) {
            text.insert_str(0, "./");
        }
        if name.contains('\\') && !name.contains('/') {
            text = text.replace('/', "\\");
        }
        text
    };
    Some((file, written))
}

fn slashes(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

/// A path without `.` and `..`.
fn lexical(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                plain.pop();
            }
            _ => plain.push(component),
        }
    }
    plain
}

/// The path from a folder to a file.
fn relative<'a>(folder: &Path, file: &'a Path) -> Cow<'a, Path> {
    if let Ok(within) = file.strip_prefix(folder) {
        return within.into();
    }
    let shared = folder.iter().zip(file.iter());
    let shared = shared.take_while(|(folder, file)| folder == file).count();
    if shared == 0 {
        // On Windows, no path leads to another drive.
        return file.into();
    }
    let up = folder.iter().skip(shared).map(|_| OsStr::new(".."));
    up.chain(file.iter().skip(shared))
        .collect::<PathBuf>()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::slashes;

    /// The files that are there, with where they go.
    const FILES: [(&str, &str); 3] = [
        ("/m/Old/01.flac", "/m/New/1. One.flac"),
        ("/m/Old/Björk.flac", "/m/New/Björk – “Jóga”.flac"),
        ("/m/Old/stays.flac", "/m/Old/stays.flac"),
    ];

    fn follow_to(sheet: &[u8], new: &str) -> Followed {
        let find = |path: &Path, same: bool| {
            let key = |path: &Path| {
                let path = if same {
                    path.to_owned()
                } else {
                    path.with_extension("")
                };
                slashes(path).to_lowercase()
            };
            let mut files = FILES.iter().map(|(from, _)| PathBuf::from(from));
            files.find(|file| key(file) == key(path))
        };
        let mut moved = Moves::default();
        for (from, to) in FILES {
            moved.add(Path::new(from), Path::new(to), true);
        }
        follow(
            sheet,
            (Path::new("/m/Old/a.cue"), Path::new(new)),
            find,
            &moved,
        )
    }

    fn followed(sheet: &str, new: &str) -> Option<String> {
        let followed = follow_to(sheet.as_bytes(), new);
        assert_eq!(followed.unwritable, []);
        followed
            .after
            .map(|sheet| String::from_utf8(sheet).unwrap())
    }

    #[test]
    fn names_follow_their_files_and_nothing_else_changes() {
        let sheet = "\u{feff}REM FILE \"01.flac\"\r\nTITLE \"FILE 01.flac\"\n  file \"01.FLAC\" WAVE\r\n\
                     \tTRACK 01 AUDIO\r\nFILE \"stays.flac\" WAVE\nFILE \"gone.flac\" WAVE";
        let expected = "\u{feff}REM FILE \"01.flac\"\r\nTITLE \"FILE 01.flac\"\n  file \"1. One.flac\" WAVE\r\n\
                        \tTRACK 01 AUDIO\r\nFILE \"../Old/stays.flac\" WAVE\nFILE \"gone.flac\" WAVE";
        assert_eq!(followed(sheet, "/m/New/a.cue").unwrap(), expected);
        assert!(!follow_to(sheet.as_bytes(), "/m/New/a.cue").unsure);
        // It can stay while its files go.
        let stays = expected
            .replace("1. One", "../New/1. One")
            .replace("../Old/", "");
        assert_eq!(followed(sheet, "/m/Old/b.cue").unwrap(), stays);
        assert_eq!(followed("FILE \"stays.flac\" WAVE", "/m/Old/b.cue"), None);
    }

    /// To look there would tell the other computer who the user is.
    #[cfg(windows)]
    #[test]
    fn a_sheet_does_not_lead_to_another_computer() {
        for name in [r"\\server\Old\01.flac", "//server/Old/01.flac"] {
            let sheet = format!("FILE \"{name}\" WAVE\nFILE \"01.flac\" WAVE");
            let find = |path: &Path, _: bool| {
                let folder = path.parent().map(slashes);
                assert_eq!(folder.as_deref(), Some("/m/Old"));
                None
            };
            let paths = (Path::new("/m/Old/a.cue"), Path::new("/m/New/a.cue"));
            let followed = follow(sheet.as_bytes(), paths, find, &Moves::default());
            assert!(followed.after.is_none() && followed.unwritable.is_empty());
        }
    }

    #[test]
    fn a_name_can_have_a_folder_or_another_extension() {
        for (line, expected) in [
            ("FILE \".\\01.flac\" WAVE", "FILE \"1. One.flac\" WAVE"),
            ("FILE \"../Old/01.flac\" WAVE", "FILE \"1. One.flac\" WAVE"),
            ("FILE \"/m/Old/01.flac\" WAVE", "FILE \"1. One.flac\" WAVE"),
            // The sheet of a file that was converted since.
            ("FILE \"01.wav\" WAVE", "FILE \"1. One.wav\" WAVE"),
            ("FILE 01.flac WAVE\n", "FILE \"1. One.flac\" WAVE\n"),
        ] {
            assert_eq!(followed(line, "/m/New/a.cue").unwrap(), expected);
        }
        for line in [
            "FILE",
            "FILE \"\" WAVE",
            "FILE \"01.flac",
            "FILES \"01.flac\" WAVE",
            "",
        ] {
            assert_eq!(
                follow_to(line.as_bytes(), "/m/New/a.cue"),
                Followed::default()
            );
        }
    }

    #[test]
    fn playlists_only_use_the_planned_paths() {
        let folder = std::env::current_dir().unwrap().join("Old");
        let playlist = folder.join("a.m3u");
        let old = folder.join("Übung.flac");
        let new = folder.join("#One + two.flac");
        let mut moved = Moves::default();
        moved.add(&old, &new, true);
        moved.add(&folder.join("cover.jpg"), &folder.join("new.jpg"), false);
        let change = |bytes: &[u8]| {
            let find = |_: &Path, _: bool| panic!("a playlist does not look for files");
            follow(bytes, (&playlist, &playlist), find, &moved).after
        };
        let before = "\u{feff}Übung.flac\r\n# Übung.flac\n\n.\\Übung.flac\n../Old/Übung.flac\r";
        let after =
            "\u{feff}./#One + two.flac\r\n# Übung.flac\n\n.\\#One + two.flac\n./#One + two.flac\r";
        for encoding in [
            Encoding::Utf8,
            Encoding::Utf16 { big: false },
            Encoding::Utf16 { big: true },
        ] {
            assert_eq!(
                change(&encoding.encode(before)).unwrap(),
                encoding.encode(after)
            );
        }
        let mixed = change("üBUNG.FLAC".as_bytes());
        if cfg!(windows) {
            assert_eq!(mixed.unwrap(), b"./#One + two.flac");
        } else {
            assert_eq!(mixed, None);
        }
        let address = glib::filename_to_uri(&old, None).unwrap();
        let other = address.replacen("file://", "file://elsewhere", 1);
        let names = format!(
            "https://example.org/Übung.flac\n{other}\nfile:///%zz\n#EXTINF:7,Übung.flac\n\
             Übung.wav\ncover.jpg\nabsent.flac\nfile:///\0\n"
        );
        assert_eq!(change(names.as_bytes()), None);
        let text = change(address.as_bytes()).unwrap();
        let text = str::from_utf8(&text).unwrap();
        assert!(text.contains("%23One%20"));
        assert_eq!(glib::filename_from_uri(text).unwrap().0, new);
    }

    #[test]
    fn a_sheet_keeps_its_encoding() {
        let windows = b"FILE \"Bj\xf6rk.flac\" WAVE\r\nPERFORMER \"\x80\x81\xe9\"";
        let expected =
            b"FILE \"Bj\xf6rk \x96 \x93J\xf3ga\x94.flac\" WAVE\r\nPERFORMER \"\x80\x81\xe9\"";
        assert_eq!(follow_to(windows, "/m/New/a.cue").after.unwrap(), expected);
        for big in [false, true] {
            let encode = |text: &str| Encoding::Utf16 { big }.encode(text);
            let sheet = encode("\u{feff}FILE \"01.flac\" WAVE\r\n");
            let expected = encode("\u{feff}FILE \"1. One.flac\" WAVE\r\n");
            assert_eq!(follow_to(&sheet, "/m/New/a.cue").after.unwrap(), expected);
        }
        // This is Shift JIS, which is not known.
        assert!(follow_to(b"FILE \"\x93\xfa.flac\" WAVE", "/m/New/a.cue").unsure);
        // Japanese is not in Windows-1252, so the sheet keeps the old name.
        let mut moved = Moves::default();
        moved.add(Path::new("/a.flac"), Path::new("/日本.flac"), true);
        let followed = follow(
            b"REM \xe9\nFILE \"a.flac\" WAVE",
            (Path::new("/a.cue"), Path::new("/a.cue")),
            |path, _| Some(path.to_owned()),
            &moved,
        );
        assert_eq!(
            (followed.after, &followed.unwritable[..]),
            (
                None,
                &[(PathBuf::from("/a.flac"), "日本.flac".to_owned())][..]
            )
        );
    }
}
