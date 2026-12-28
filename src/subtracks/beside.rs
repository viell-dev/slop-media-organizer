//! The CUE sheet beside a recording, which has the same name.

use std::{
    fs::{self, File},
    io::{self, Read as _},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use super::{LARGEST, Sheet};
use crate::{
    encoding::{Encoding, decode},
    tags::{self, save::Substitute},
};

/// How the extension of a sheet is written.
const EXTENSIONS: [&str; 3] = ["cue", "CUE", "Cue"];

/// What tells whether a sheet is still the one that was read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SheetStamp {
    /// Its size in bytes.
    pub size: u64,
    /// When it was last written, in nanoseconds since the Unix epoch.
    pub modified_ns: i64,
}

impl SheetStamp {
    fn of(file: &fs::Metadata) -> io::Result<Self> {
        let modified = file.modified()?;
        let modified_ns = match modified.duration_since(UNIX_EPOCH) {
            Ok(since) => i64::try_from(since.as_nanos()),
            Err(before) => i64::try_from(before.duration().as_nanos()).map(|before| -before),
        };
        Ok(Self {
            size: file.len(),
            modified_ns: modified_ns.map_err(io::Error::other)?,
        })
    }
}

/// The sheet beside a recording.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Beside {
    /// The sheet as it was then.
    pub stamp: SheetStamp,
    /// Its text, unless it does not divide a recording into songs.
    pub text: Option<Box<str>>,
}

impl Beside {
    /// Read the sheet beside a recording, if it has one. One that cannot be read counts as none.
    #[must_use]
    pub fn read(recording: &Path) -> Option<Self> {
        let (path, _) = find(recording)?;
        let mut file = File::open(path).ok()?;
        let stamp = SheetStamp::of(&file.metadata().ok()?).ok()?;
        let mut bytes = Vec::new();
        if stamp.size <= LARGEST {
            file.by_ref().take(LARGEST).read_to_end(&mut bytes).ok()?;
        }
        let (_, text) = decode(&bytes);
        Some(Self {
            stamp,
            text: Sheet::new(&text).is_ok().then(|| text.into()),
        })
    }

    /// Prepare the sheet beside a recording to have another text, if it still has the one that is
    /// known.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be replaced, or if another program has changed it since it was read.
    pub(crate) fn rewrite(
        recording: &Path,
        known: &str,
        text: &str,
    ) -> Result<Substitute, tags::Error> {
        let (path, _) = find(recording).ok_or(tags::Error::Replaced)?;
        Substitute::with(&path, |bytes| {
            let (encoding, now) = decode(bytes);
            if now != known {
                return Err(tags::Error::TagsChanged);
            }
            Ok(encode(encoding, text))
        })
    }

    /// The stamp of the sheet that [`read`](Self::read) would read now.
    pub(crate) fn stamp(recording: &Path) -> Option<SheetStamp> {
        find(recording).map(|(_, stamp)| stamp)
    }
}

/// Store a text as its file did so far, if that is possible.
fn encode(encoding: Encoding, text: &str) -> Vec<u8> {
    let bytes = encoding.encode(text);
    if encoding.has(text) && decode(&bytes).1 == text {
        return bytes;
    }
    // Without the mark, programs can take it for the encoding that they expect of a sheet.
    format!("\u{feff}{text}").into()
}

fn find(recording: &Path) -> Option<(PathBuf, SheetStamp)> {
    EXTENSIONS.iter().find_map(|extension| {
        let path = recording.with_extension(extension);
        let file = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
        Some((path, SheetStamp::of(&file).ok()?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &str = "FILE \"Other name.wav\" WAVE\n  TRACK 01 AUDIO\n    TITLE \"Björk\"\n    \
        INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    INDEX 01 03:00:00\n";

    #[test]
    fn a_sheet_has_the_name_of_its_recording() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("1.5 Live at Home.flac");
        let read = || Beside::read(&recording);
        assert_eq!(read(), None);
        fs::write(dir.path().join("1.cue"), SHEET).unwrap();
        fs::write(dir.path().join("1.5 Live at Home.flac.cue"), SHEET).unwrap();
        assert_eq!(read(), None);

        let sheet = dir.path().join("1.5 Live at Home.CUE");
        fs::write(&sheet, SHEET).unwrap();
        let beside = read().unwrap();
        assert_eq!(beside.text.as_deref(), Some(SHEET));
        assert_eq!(beside.stamp.size, SHEET.len() as u64);
        assert_eq!(Beside::stamp(&recording), Some(beside.stamp));
        fs::remove_file(sheet).unwrap();
        fs::create_dir(dir.path().join("1.5 Live at Home.cue")).unwrap();
        assert_eq!(read(), None);
    }

    #[test]
    fn a_sheet_without_songs_is_known_but_has_no_text() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("a.flac");
        for text in [
            "",
            "FILE \"a.flac\" WAVE\n",
            "FILE a.flac WAVE\nFILE b.flac WAVE\n",
        ] {
            fs::write(dir.path().join("a.cue"), text).unwrap();
            let beside = Beside::read(&recording).unwrap();
            assert_eq!(beside.text, None, "{text}");
            assert_eq!(Beside::stamp(&recording), Some(beside.stamp));
        }
        let large = SHEET.to_owned() + &" ".repeat(usize::try_from(LARGEST).unwrap());
        fs::write(dir.path().join("a.cue"), large).unwrap();
        assert_eq!(Beside::read(&recording).unwrap().text, None);
    }

    #[test]
    fn a_sheet_keeps_its_encoding_unless_it_lacks_a_character() {
        type Stored = fn(&str) -> Vec<u8>;
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("a.flac");
        let sheet = dir.path().join("a.cue");
        let windows = |text: &str| Encoding::Windows.encode(text);
        let wide = |text: &str| Encoding::Utf16 { big: true }.encode(&format!("\u{feff}{text}"));
        let utf8 = |text: &str| text.as_bytes().to_vec();
        let marked = |text: &str| format!("\u{feff}{text}").into_bytes();
        for (before, title, after) in [
            (windows as Stored, "Smørrebrød", windows as Stored),
            (windows, "Światło", marked),
            // These two bytes would be another character in UTF-8.
            (windows, "Ã©", marked),
            (utf8, "Światło", utf8),
            (marked, "Światło", marked),
            (wide, "Światło", wide),
        ] {
            fs::write(&sheet, before(SHEET)).unwrap();
            let known = Beside::read(&recording).unwrap().text.unwrap();
            let text = known.replace("Björk", title);
            let ready = Beside::rewrite(&recording, &known, &text).unwrap();
            assert_eq!(fs::read(&sheet).unwrap(), before(SHEET));
            ready.replace().unwrap();
            assert_eq!(
                fs::read(&sheet).unwrap(),
                after(&SHEET.replace("Björk", title)),
                "{title}"
            );
            let again = Beside::rewrite(&recording, &known, &text).unwrap_err();
            assert!(again.is_outdated());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn older_programs_write_other_encodings() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("a.flac");
        let windows: Vec<u8> = SHEET.chars().map(|c| u8::try_from(c).unwrap()).collect();
        let mut wide = vec![0xff, 0xfe];
        wide.extend(SHEET.encode_utf16().flat_map(u16::to_le_bytes));
        for bytes in [windows, wide] {
            fs::write(dir.path().join("a.cue"), bytes).unwrap();
            let text = Beside::read(&recording).unwrap().text.unwrap();
            assert_eq!(text.trim_start_matches('\u{feff}'), SHEET);
        }
    }
}
