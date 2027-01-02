//! The CUE sheet beside a recording, which has the same name.

use std::{
    fs::{self, File},
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use super::{LARGEST, Sheet};
use crate::{
    delete::Away,
    encoding::{Encoding, decode},
    paths,
    pending::{self, Pending},
    tags::{
        self,
        save::{Drive, Substitute, place},
    },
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
    /// That of no sheet on a disk.
    const NONE: Self = Self {
        size: 0,
        modified_ns: 0,
    };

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
    /// The English reason it could not be read last time. The text is what the library knew before.
    pub problem: Option<Box<str>>,
}

impl Beside {
    /// Where the sheet beside a recording is, or where it would be.
    #[must_use]
    pub fn place(recording: &Path) -> PathBuf {
        find(recording).map_or_else(
            || recording.with_extension(EXTENSIONS[0]),
            |(path, _)| paths::spelled(&path),
        )
    }

    /// Read the sheet beside a recording, if it has one.
    ///
    /// # Errors
    ///
    /// Fails if there is one that cannot be read, such as while another program has it open.
    pub fn read(recording: &Path) -> Result<Option<Self>, tags::Error> {
        let read = |path| -> io::Result<Self> {
            let file = File::open(path)?;
            let stamp = SheetStamp::of(&file.metadata()?)?;
            let mut bytes = Vec::new();
            if stamp.size <= LARGEST {
                (&file).take(LARGEST).read_to_end(&mut bytes)?;
            }
            let (_, text) = decode(&bytes);
            Ok(Self {
                stamp,
                text: Sheet::new(&text).is_ok().then(|| text.into()),
                problem: None,
            })
        };
        match find(recording).map(|(path, _)| read(path)).transpose() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            read => read.map_err(tags::Error::Sheet),
        }
    }

    /// A sheet with this text that is not written yet.
    pub(crate) fn planned(text: &str) -> Self {
        Self {
            stamp: SheetStamp::NONE,
            text: Some(text.into()),
            problem: None,
        }
    }

    /// The sheet beside a recording, also if it could not be read.
    #[must_use]
    pub fn known(recording: &Path) -> Option<Self> {
        Self::read(recording).unwrap_or_else(|error| Some(Self::unread(&error)))
    }

    /// One that could not be read, which the next refresh tries again.
    pub(crate) fn unread(error: &tags::Error) -> Self {
        Self {
            stamp: SheetStamp::NONE,
            text: None,
            problem: Some(error.english_reason().into()),
        }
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

    /// Prepare a sheet with this text for a recording that has none.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written.
    pub(crate) fn create(recording: &Path, text: &str) -> io::Result<NewSheet> {
        let path = recording.with_extension(EXTENSIONS[0]);
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        // Unlike the copies of files, this gets the access rights of any new file.
        let (mut file, copy) = pending::create(folder, |path| File::create_new(path))?;
        let encoding = Encoding::Utf8;
        let marked = !text.is_ascii() && !text.starts_with('\u{feff}');
        let mark = if marked { "\u{feff}" } else { "" };
        file.write_all(&encoding.encode(&format!("{mark}{text}")))?;
        file.sync_all()?;
        let drive = Drive::of(&file);
        Ok(NewSheet { copy, path, drive })
    }

    /// Take the sheet beside a recording away, if it still has the text that is known.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be moved, or if another program has changed it since it was read.
    pub(crate) fn put_away(recording: &Path, known: &str, away: Away) -> Result<(), tags::Error> {
        let (path, _) = find(recording).ok_or(tags::Error::Replaced)?;
        if decode(&fs::read(&path)?).1 != known {
            return Err(tags::Error::TagsChanged);
        }
        Ok(away.put(&paths::spelled(&path))?)
    }

    /// The stamp of the sheet that [`read`](Self::read) would read now.
    pub(crate) fn stamp(recording: &Path) -> Option<SheetStamp> {
        find(recording).map(|(_, stamp)| stamp)
    }
}

/// A sheet that is written, but has another name so far.
#[derive(Debug)]
pub(crate) struct NewSheet {
    copy: Pending,
    path: PathBuf,
    drive: Drive,
}

impl NewSheet {
    /// Give it its name, unless something else has got that.
    ///
    /// # Errors
    ///
    /// Fails if there is something else now, and on I/O errors.
    pub(crate) fn place(self) -> io::Result<()> {
        place(&self.copy.path, &self.path)?;
        self.copy.placed();
        Ok(())
    }

    /// The same for a list that nothing else has yet. The drive has written it then, as with a file
    /// that [`Substitute`] replaces.
    ///
    /// # Errors
    ///
    /// As with [`place`](Self::place). Only after [`Unsettled`](tags::Error::Unsettled), the sheet
    /// can be there.
    pub(crate) fn save(self) -> Result<(), tags::Error> {
        let (drive, path) = (self.drive, self.path.clone());
        self.place()?;
        drive.sync(&path).map_err(tags::Error::Unsettled)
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
        let read = || Beside::read(&recording).unwrap();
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
            let beside = Beside::read(&recording).unwrap().unwrap();
            assert_eq!(beside.text, None, "{text}");
            assert_eq!(Beside::stamp(&recording), Some(beside.stamp));
        }
        let large = SHEET.to_owned() + &" ".repeat(usize::try_from(LARGEST).unwrap());
        fs::write(dir.path().join("a.cue"), large).unwrap();
        assert_eq!(Beside::read(&recording).unwrap().unwrap().text, None);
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
            let known = Beside::read(&recording).unwrap().unwrap().text.unwrap();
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

    #[cfg(windows)]
    #[test]
    fn a_sheet_keeps_its_capitals_when_it_goes_out_of_the_way() {
        let dir = tempfile::tempdir().unwrap();
        let recording = dir.path().join("Live at Home.flac");
        let sheet = dir.path().join("LIVE at home.cUE");
        fs::write(&sheet, SHEET).unwrap();
        let place = Beside::place(&recording);
        assert_eq!(place.file_name(), sheet.file_name());
        Beside::put_away(&recording, SHEET, Away::Rename).unwrap();
        let left = fs::read_dir(dir.path()).unwrap().next().unwrap().unwrap();
        assert_eq!(left.file_name(), "LIVE at home.cUE.bak");
    }

    #[test]
    fn a_new_sheet_gets_its_name_at_last_and_only_if_nothing_has_it() {
        let dir = tempfile::tempdir().unwrap();
        // Windows takes such a long path only in its longest form.
        let folder = dir.path().join("a".repeat(150)).join("b".repeat(150));
        fs::create_dir_all(&folder).unwrap();
        let recording = folder.join("a.flac");
        let names = || -> Vec<_> {
            let files = fs::read_dir(&folder).unwrap();
            files.map(|file| file.unwrap().file_name()).collect()
        };

        // A refresh knows such a copy if the app ends before it has its name.
        let ready = Beside::create(&recording, SHEET).unwrap();
        assert_eq!(names().len(), 2);
        assert!(names().iter().all(|name| pending::is_ours(name)));
        ready.save().unwrap();
        assert_eq!(names(), ["a.cue"]);
        let marked = format!("\u{feff}{SHEET}");
        assert_eq!(fs::read(folder.join("a.cue")).unwrap(), marked.as_bytes());

        let new = || Beside::create(&recording, "").unwrap();
        let error = new().place().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(matches!(new().save(), Err(tags::Error::Io(_))));
        assert_eq!(names(), ["a.cue"]);
        assert_eq!(fs::read(folder.join("a.cue")).unwrap(), marked.as_bytes());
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
            let text = Beside::read(&recording).unwrap().unwrap().text.unwrap();
            assert_eq!(text.trim_start_matches('\u{feff}'), SHEET);
        }
    }
}
