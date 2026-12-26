//! The names of audio files inside CUE sheets, which have to follow the files.

use std::{
    borrow::Cow,
    ffi::OsStr,
    path::{Component, Path, PathBuf},
};

use crate::paths;

/// How the text of a sheet is stored.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Encoding {
    Utf8,
    /// Two bytes for each character, with a mark at the start that says which comes first.
    Utf16 {
        big: bool,
    },
    /// What Windows programs write in Western Europe, for text that is not UTF-8.
    Windows,
}

/// The characters of Windows-1252 from 0x80 to 0x9F. Those it leaves open are as in Latin-1.
const WINDOWS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// The largest sheet that is read. Real ones have a few kilobytes.
pub(super) const LARGEST: u64 = 1 << 20;

/// Whether a file is a sheet, by its name.
pub(super) fn is_sheet(name: &OsStr) -> bool {
    let extension = Path::new(name).extension();
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("cue"))
}

/// A sheet that gets other names in it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Rewrite {
    /// What it has now.
    pub before: Vec<u8>,
    /// What it is to have.
    pub after: Vec<u8>,
}

/// What became of the names in a sheet.
#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Followed {
    /// The new sheet, or `None` if it stays as it is.
    pub sheet: Option<Vec<u8>>,
    /// Whether it has names of no file that may be read wrongly, as its encoding is a guess.
    pub unsure: bool,
    /// New names that the sheet cannot have, as its encoding does not have all their characters,
    /// each with the file as it is now.
    pub unwritable: Vec<(PathBuf, String)>,
}

/// Have the names in a sheet follow the files. The sheet was at `old` and will be at `new`. `find`
/// returns where a file is now, given its path without regard to capitals or, with `false`, that of
/// a file with another extension, and `moved` where it will be.
///
/// Everything else in the sheet stays as it is, byte for byte.
pub(super) fn follow(
    sheet: &[u8],
    (old, new): (&Path, &Path),
    mut find: impl FnMut(&Path, bool) -> Option<PathBuf>,
    moved: impl Fn(&Path) -> PathBuf,
) -> Followed {
    let mut followed = Followed::default();
    let (encoding, text) = decode(sheet);
    let (from, to) = (folder(old), folder(new));
    let mut written = String::with_capacity(text.len());
    let mut changed = false;
    for line in text.split_inclusive('\n') {
        let Some((start, end)) = file_name(line) else {
            written.push_str(line);
            continue;
        };
        let name = &line[start..end];
        // Some programs write a backslash between folders.
        let path = lexical(&from.join(name.replace('\\', "/")));
        if paths::leads_away(&path, from) {
            written.push_str(line);
            continue;
        }
        let exact = find(&path, true);
        let same = exact.is_some();
        let Some(file) = exact.or_else(|| find(&path, false)) else {
            followed.unsure |= encoding == Encoding::Windows && !name.is_ascii();
            written.push_str(line);
            continue;
        };
        let mut target = moved(&file);
        if !same && let Some(extension) = path.extension() {
            // The sheet names the file that this one was made from. Players look for others with
            // the same name.
            target.set_extension(extension);
        }
        if target == path && (from == to || Path::new(name).is_absolute()) {
            written.push_str(line);
            continue;
        }
        let relative = relative(to, &target);
        let relative = relative.to_string_lossy();
        // Windows programs know a slash between folders as well.
        let relative = if cfg!(windows) {
            relative.replace('\\', "/")
        } else {
            relative.into_owned()
        };
        if !encoding.has(&relative) || relative.contains(['"', '\n', '\r']) {
            followed.unwritable.push((file, relative));
            written.push_str(line);
            continue;
        }
        changed |= relative != name;
        written.push_str(&line[..start]);
        // A name without quotation marks ends with the first space.
        let bare = !line[..start].ends_with('"') && relative.contains([' ', '\t']);
        let mark = if bare { "\"" } else { "" };
        written.extend([mark, &relative, mark]);
        written.push_str(&line[end..]);
    }
    followed.sheet = changed.then(|| encoding.encode(&written));
    followed
}

fn folder(path: &Path) -> &Path {
    path.parent().unwrap_or(path)
}

/// Where the name of the file is in a line such as `FILE "Some name.flac" WAVE`, if it has one.
fn file_name(line: &str) -> Option<(usize, usize)> {
    let text = line.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let (command, rest) = text.split_at_checked(4)?;
    if !command.eq_ignore_ascii_case("FILE") || !rest.starts_with([' ', '\t']) {
        return None;
    }
    let rest = rest.trim_start();
    let start = line.len() - rest.len();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        return (end > 0).then_some((start + 1, start + 1 + end));
    }
    // The kind of the file is the last word.
    let end = rest.trim_end().rfind([' ', '\t'])?;
    Some((start, start + rest[..end].trim_end().len()))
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

fn decode(sheet: &[u8]) -> (Encoding, String) {
    let wide = |big: bool| {
        let (units, _) = sheet.as_chunks::<2>();
        let units = units.iter().map(|&unit| {
            if big {
                u16::from_be_bytes(unit)
            } else {
                u16::from_le_bytes(unit)
            }
        });
        String::from_utf16(&units.collect::<Vec<_>>()).ok()
    };
    let big = match sheet {
        [0xfe, 0xff, ..] => Some(true),
        [0xff, 0xfe, ..] => Some(false),
        _ => None,
    };
    if let Some(big) = big
        && sheet.len().is_multiple_of(2)
        && let Some(text) = wide(big)
    {
        return (Encoding::Utf16 { big }, text);
    }
    match str::from_utf8(sheet) {
        Ok(text) => (Encoding::Utf8, text.to_owned()),
        Err(_) => (
            Encoding::Windows,
            sheet.iter().copied().map(from_windows).collect(),
        ),
    }
}

fn from_windows(byte: u8) -> char {
    match byte {
        0x80..=0x9f => WINDOWS[usize::from(byte - 0x80)],
        _ => byte.into(),
    }
}

fn to_windows(character: char) -> Option<u8> {
    if let Some(index) = WINDOWS.iter().position(|known| *known == character) {
        return u8::try_from(index + 0x80).ok();
    }
    let byte = u8::try_from(character).ok()?;
    (!(0x80..=0x9f).contains(&byte)).then_some(byte)
}

impl Encoding {
    /// Whether it has every character of a text.
    fn has(self, text: &str) -> bool {
        self != Self::Windows
            || text
                .chars()
                .all(|character| to_windows(character).is_some())
    }

    fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Windows => text.chars().filter_map(to_windows).collect(),
            Self::Utf16 { big } => {
                let bytes = text.encode_utf16().flat_map(|unit| {
                    if big {
                        unit.to_be_bytes()
                    } else {
                        unit.to_le_bytes()
                    }
                });
                bytes.collect()
            }
        }
    }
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
        let moved = |path: &Path| {
            let (_, to) = FILES
                .iter()
                .find(|(from, _)| Path::new(from) == path)
                .unwrap();
            PathBuf::from(to)
        };
        follow(
            sheet,
            (Path::new("/m/Old/a.cue"), Path::new(new)),
            find,
            moved,
        )
    }

    fn followed(sheet: &str, new: &str) -> Option<String> {
        let followed = follow_to(sheet.as_bytes(), new);
        assert_eq!(followed.unwritable, []);
        followed
            .sheet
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
            let followed = follow(sheet.as_bytes(), paths, find, Path::to_owned);
            assert!(followed.sheet.is_none() && followed.unwritable.is_empty());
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
    fn a_sheet_keeps_its_encoding() {
        let windows = b"FILE \"Bj\xf6rk.flac\" WAVE\r\nPERFORMER \"\x80\x81\xe9\"";
        let expected =
            b"FILE \"Bj\xf6rk \x96 \x93J\xf3ga\x94.flac\" WAVE\r\nPERFORMER \"\x80\x81\xe9\"";
        assert_eq!(follow_to(windows, "/m/New/a.cue").sheet.unwrap(), expected);
        for big in [false, true] {
            let encode = |text: &str| Encoding::Utf16 { big }.encode(text);
            let sheet = encode("\u{feff}FILE \"01.flac\" WAVE\r\n");
            let expected = encode("\u{feff}FILE \"1. One.flac\" WAVE\r\n");
            assert_eq!(follow_to(&sheet, "/m/New/a.cue").sheet.unwrap(), expected);
        }
        // This is Shift JIS, which is not known.
        assert!(follow_to(b"FILE \"\x93\xfa.flac\" WAVE", "/m/New/a.cue").unsure);
        // Japanese is not in Windows-1252, so the sheet keeps the old name.
        let followed = follow(
            b"REM \xe9\nFILE \"a.flac\" WAVE",
            (Path::new("/a.cue"), Path::new("/a.cue")),
            |path, _| Some(path.to_owned()),
            |_| PathBuf::from("/日本.flac"),
        );
        assert_eq!(
            (followed.sheet, &followed.unwritable[..]),
            (
                None,
                &[(PathBuf::from("/a.flac"), "日本.flac".to_owned())][..]
            )
        );
    }
}
