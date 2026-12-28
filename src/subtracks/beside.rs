//! The CUE sheet beside a recording, which has the same name.

use std::{
    fs::{self, File},
    io::{self, Read as _},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use super::{LARGEST, Sheet};
use crate::encoding::decode;

/// How the extension of a sheet is written.
const EXTENSIONS: [&str; 3] = ["cue", "CUE", "Cue"];

/// What tells whether a sheet is still the one that was read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stamp {
    /// Its size in bytes.
    pub size: u64,
    /// When it was last written, in nanoseconds since the Unix epoch.
    pub modified_ns: i64,
}

impl Stamp {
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
    pub stamp: Stamp,
    /// Its text, unless it does not divide a recording into songs.
    pub text: Option<Box<str>>,
}

impl Beside {
    /// Read the sheet beside a recording, if it has one. One that cannot be read counts as none.
    #[must_use]
    pub fn read(recording: &Path) -> Option<Self> {
        let (path, _) = find(recording)?;
        let mut file = File::open(path).ok()?;
        let stamp = Stamp::of(&file.metadata().ok()?).ok()?;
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

    /// The stamp of the sheet that [`read`](Self::read) would read now.
    pub(crate) fn stamp(recording: &Path) -> Option<Stamp> {
        find(recording).map(|(_, stamp)| stamp)
    }
}

/// Where the sheet beside a recording is.
pub(crate) fn path(recording: &Path) -> Option<PathBuf> {
    find(recording).map(|(path, _)| path)
}

fn find(recording: &Path) -> Option<(PathBuf, Stamp)> {
    EXTENSIONS.iter().find_map(|extension| {
        let path = recording.with_extension(extension);
        let file = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
        Some((path, Stamp::of(&file).ok()?))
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
        assert_eq!(path(&recording), None);

        let sheet = dir.path().join("1.5 Live at Home.CUE");
        fs::write(&sheet, SHEET).unwrap();
        let beside = read().unwrap();
        assert_eq!(beside.text.as_deref(), Some(SHEET));
        assert_eq!(beside.stamp.size, SHEET.len() as u64);
        assert_eq!(Beside::stamp(&recording), Some(beside.stamp));
        assert!(path(&recording).is_some_and(|path| path.exists()));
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
