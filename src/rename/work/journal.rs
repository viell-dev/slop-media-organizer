//! The notes of a rename, written before anything happens, so that it can be put back or finished
//! after a crash, and undone later.
//!
//! Each line has a word and its values with tabs between them. The lines up to `ready` say what is
//! going to be created, those up to `parking` which files get other names, and those up to
//! `committed` what the files are like then. Between the last two, `placing` says that all files are
//! out of the way of others. It is taken away again before they go back. Such a word is only written
//! once everything before it is sure to survive a power cut.

use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{
    super::system,
    point,
    steps::{Mark, Rename, is_own_name, touched},
};
use crate::{
    mounts::{self, Mounts},
    paths,
    player::Part,
    stat::Stat,
    subtracks::KeptSong,
    tags::{Field, Kept, KeptValue},
    tr,
};

const ORIGINAL: &[u8] = b"renames\t1\n";
const WITH_SONGS: &[u8] = b"renames\t2\n";
const WITH_DISCS: &[u8] = b"renames\t3\n";

/// The line that says that all files are out of the way.
const PLACING: &[u8] = b"placing\n";

/// How far a rename has got.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Stage {
    /// Nothing has happened yet.
    #[default]
    Noted,
    /// Folders are created and copies are written, under names that nothing else has.
    Copying,
    /// Files that are in the way of others, or are going to be deleted, get names that nothing else
    /// has.
    Parking,
    /// The files get their new names.
    Placing,
    /// All files are in their new places. What is left is to remove the old ones.
    Committed,
    /// Nothing is left to do.
    Done,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Act {
    #[default]
    Move,
    Copy,
    /// Undoes one of the others.
    Undo,
}

type Fields = Vec<(String, KeptValue)>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Song {
    part: Part,
    title: String,
    kept: Fields,
}

/// A file with its old and new paths.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Moved {
    pub from: PathBuf,
    pub to: PathBuf,
    /// The folder at the top of the new path, which stays as it is.
    pub base: PathBuf,
    pub song: bool,
    /// What it was like in its old place.
    pub was: Mark,
    /// The original bytes of a CUE sheet or playlist. The journal keeps the old key "sheet".
    pub sheet: Option<Vec<u8>>,
    /// What only the library has for it, by the names under which fields are stored.
    pub kept: Fields,
    pub songs: Vec<Song>,
    /// What it is like in its new place, once it is there.
    pub mark: Mark,
    /// When it was [touched] last by then.
    pub touched: i64,
}

/// A disc that is a folder. Its files are among those of the rename, each by itself, and nothing
/// else of the rename is in its folders.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Disc {
    /// Its folder before the rename.
    pub from: PathBuf,
    /// Its folder since. To undo a copy, that is the folder of the original.
    pub to: PathBuf,
}

/// A file to be deleted at the end.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Delete {
    /// Where it is then, out of the way.
    pub path: PathBuf,
    pub mark: Mark,
    /// The other file with its contents. Without that, it is not deleted.
    pub other: PathBuf,
    pub other_mark: Mark,
}

/// Where a drive is mounted.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq)]
pub(super) struct Mount {
    pub folder: PathBuf,
    /// The [number](mounts::number) of the drive, if it always has the same one.
    pub number: Option<u64>,
}

impl Mount {
    /// Where the drive of a folder is mounted.
    pub(super) fn of(mounts: &Mounts, folder: &Path) -> Self {
        let folder = mounts.of(folder);
        let number = mounts::number(&folder);
        Self { folder, number }
    }

    /// Whether the drive is there, and not another one in its place.
    pub(super) fn is_there(&self, mounts: &Mounts) -> bool {
        mounts.has(&self.folder) && mounts::number(&self.folder) == self.number
    }
}

/// What a rename does.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Record {
    pub stage: Stage,
    pub act: Act,
    /// The drives of the files.
    pub mounts: Vec<Mount>,
    /// Those of them on which nothing changes, as they only have originals of copies. The notes do
    /// not say which these are.
    pub unchanged: HashSet<Mount>,
    pub files: Vec<Moved>,
    /// The discs that are folders, which stay whole.
    pub discs: Vec<Disc>,
    /// Folders to be created, each after the one it is in.
    pub folders: Vec<PathBuf>,
    /// New files under names that nothing else has.
    pub temps: Vec<PathBuf>,
    /// Folders to be removed if they are empty at the end, each before the one it is in.
    pub emptied: Vec<PathBuf>,
    /// The files that get out of the way first, and then all others.
    pub renames: Vec<Rename>,
    /// Files to be deleted at the end.
    pub deletes: Vec<Delete>,
    /// When all files had their new names, once they do.
    pub committed: Option<SystemTime>,
    /// Folders that were removed.
    pub removed: Vec<PathBuf>,
}

fn add(text: &mut Vec<u8>, word: &str, values: &[&[u8]]) {
    text.extend(word.as_bytes());
    for value in values {
        text.push(b'\t');
        for &byte in *value {
            if byte < b' ' || byte == b'%' {
                text.extend(format!("%{byte:02x}").as_bytes());
            } else {
                text.push(byte);
            }
        }
    }
    text.push(b'\n');
}

fn value(text: &[u8]) -> Option<Vec<u8>> {
    let mut value = Vec::with_capacity(text.len());
    let mut bytes = text.iter();
    while let Some(&byte) = bytes.next() {
        if byte == b'%' {
            let digits = [*bytes.next()?, *bytes.next()?];
            value.push(u8::from_str_radix(str::from_utf8(&digits).ok()?, 16).ok()?);
        } else {
            value.push(byte);
        }
    }
    Some(value)
}

fn flag(set: bool) -> &'static [u8] {
    if set { b"1" } else { b"0" }
}

/// The values of a line in their order.
struct Values(std::vec::IntoIter<Vec<u8>>);

impl Values {
    fn path(&mut self) -> Option<PathBuf> {
        paths::from_bytes(self.0.next()?)
    }

    fn text(&mut self) -> Option<String> {
        String::from_utf8(self.0.next()?).ok()
    }

    fn flag(&mut self) -> Option<bool> {
        Some(self.text()? == "1")
    }

    fn mark(&mut self) -> Option<Mark> {
        Some(Mark {
            size: self.text()?.parse().ok()?,
            time: self.text()?.parse().ok()?,
        })
    }
}

/// Add a line with paths, and with a mark if it has one.
fn add_marked(text: &mut Vec<u8>, word: &str, paths: &[&Path], mark: Option<Mark>) {
    let mark = mark.map(|mark| [mark.size.to_string(), mark.time.to_string()]);
    let mut values: Vec<_> = paths.iter().map(|path| paths::to_bytes(path)).collect();
    values.extend(mark.iter().flatten().map(String::as_bytes));
    add(text, word, &values);
}

fn add_fields(text: &mut Vec<u8>, fields: &Fields) {
    for (field, kept) in fields {
        add(text, "kept", &[field.as_bytes()]);
        for (in_file, values) in [(false, &kept.values), (true, &kept.in_file)] {
            for value in values {
                add(text, "value", &[flag(in_file), value.as_bytes()]);
            }
        }
    }
}

impl Record {
    /// The files that get out of the way, and the other renames, which come after those.
    pub(super) fn steps(&self) -> (&[Rename], &[Rename]) {
        let is_place = |rename: &Rename| !is_own_name(&rename.to);
        let places = self.renames.iter().position(is_place);
        self.renames.split_at(places.unwrap_or(self.renames.len()))
    }

    /// The first lines, up to `ready`.
    fn start(&self) -> Vec<u8> {
        // An older build must refuse notes with songs before starting recovery. It would
        // take an unknown line before "ready" for an interrupted first write.
        let songs = self.files.iter().any(|file| !file.songs.is_empty());
        let mut text = match () {
            // The same goes for discs, which an older build would not keep whole.
            () if !self.discs.is_empty() => WITH_DISCS,
            () if songs => WITH_SONGS,
            () => ORIGINAL,
        }
        .to_vec();
        let act = match self.act {
            Act::Move => "move",
            Act::Copy => "copy",
            Act::Undo => "undo",
        };
        add(&mut text, "act", &[act.as_bytes()]);
        for Mount { folder, number } in &self.mounts {
            let number = number.map(|number| number.to_string());
            let mut values = vec![paths::to_bytes(folder)];
            values.extend(number.as_ref().map(String::as_bytes));
            add(&mut text, "mount", &values);
        }
        for Disc { from, to } in &self.discs {
            add_marked(&mut text, "disc", &[from, to], None);
        }
        for (word, paths) in [
            ("folder", &self.folders),
            ("temp", &self.temps),
            ("empty", &self.emptied),
        ] {
            for path in paths {
                add(&mut text, word, &[paths::to_bytes(path)]);
            }
        }
        for file in &self.files {
            let song = flag(file.song);
            let paths = [&file.from, &file.to, &file.base].map(|path| paths::to_bytes(path));
            let mark = [file.was.size.to_string(), file.was.time.to_string()];
            let mark = mark.each_ref().map(String::as_bytes);
            let [from, to, base] = paths;
            add(&mut text, "file", &[song, from, to, base, mark[0], mark[1]]);
            if let Some(rewrite) = &file.sheet {
                add(&mut text, "sheet", &[rewrite]);
            }
            add_fields(&mut text, &file.kept);
            for song in &file.songs {
                let start = song.part.start.as_nanos().to_string();
                let end = song
                    .part
                    .end
                    .map_or_else(String::new, |time| time.as_nanos().to_string());
                add(
                    &mut text,
                    "song",
                    &[start.as_bytes(), end.as_bytes(), song.title.as_bytes()],
                );
                add_fields(&mut text, &song.kept);
            }
        }
        add(&mut text, "ready", &[]);
        text
    }

    /// Take a line, or return `None` if it is not one.
    fn read(&mut self, line: &[u8]) -> Option<()> {
        let mut parts = line.split(|&byte| byte == b'\t');
        let word = parts.next()?;
        let values: Option<Vec<_>> = parts.map(value).collect();
        let mut values = Values(values?.into_iter());
        match word {
            b"act" => {
                self.act = match values.text()?.as_str() {
                    "move" => Act::Move,
                    "copy" => Act::Copy,
                    "undo" => Act::Undo,
                    _ => return None,
                }
            }
            b"mount" => self.mounts.push(Mount {
                folder: values.path()?,
                number: values.text().and_then(|number| number.parse().ok()),
            }),
            b"disc" => self.discs.push(Disc {
                from: values.path()?,
                to: values.path()?,
            }),
            b"folder" => self.folders.push(values.path()?),
            b"temp" => self.temps.push(values.path()?),
            b"empty" => self.emptied.push(values.path()?),
            b"file" => self.files.push(Moved {
                song: values.flag()?,
                from: values.path()?,
                to: values.path()?,
                base: values.path()?,
                was: values.mark()?,
                ..Moved::default()
            }),
            b"sheet" => self.files.last_mut()?.sheet = Some(values.0.next()?),
            b"song" => {
                let start = Duration::from_nanos(values.text()?.parse().ok()?);
                let end = values.text()?;
                let end = if end.is_empty() {
                    None
                } else {
                    Some(Duration::from_nanos(end.parse().ok()?))
                };
                self.files.last_mut()?.songs.push(Song {
                    part: Part { start, end },
                    title: values.text()?,
                    kept: Vec::new(),
                });
            }
            b"kept" => {
                let kept = self.files.last_mut()?.fields();
                kept.push((values.text()?, KeptValue::default()));
            }
            b"value" => {
                let (_, kept) = self.files.last_mut()?.fields().last_mut()?;
                let in_file = values.flag()?;
                let list = if in_file {
                    &mut kept.in_file
                } else {
                    &mut kept.values
                };
                list.push(values.text()?);
            }
            b"rename" => self.renames.push(Rename {
                from: values.path()?,
                to: values.path()?,
                mark: values.mark(),
            }),
            b"delete" => self.deletes.push(Delete {
                path: values.path()?,
                mark: values.mark()?,
                other: values.path()?,
                other_mark: values.mark()?,
            }),
            b"result" => {
                let index: usize = values.text()?.parse().ok()?;
                let file = self.files.get_mut(index)?;
                file.mark = values.mark()?;
                file.touched = values.text()?.parse().ok()?;
            }
            b"removed" => self.removed.push(values.path()?),
            b"ready" => self.stage = Stage::Copying,
            b"parking" => self.stage = Stage::Parking,
            b"placing" => self.stage = Stage::Placing,
            b"committed" => {
                let time = Duration::from_nanos(values.text()?.parse().ok()?);
                self.committed = Some(UNIX_EPOCH + time);
                self.stage = Stage::Committed;
            }
            b"done" => self.stage = Stage::Done,
            _ => return None,
        }
        Some(())
    }

    /// Read the notes of a rename.
    pub(super) fn load(path: &Path) -> io::Result<Self> {
        Ok(Self::parse(&fs::read(path)?)?.0)
    }

    /// Read notes up to the first line that is none. Also returns the length up to the last word
    /// that says how far it got, as what was written after that is not complete.
    fn parse(text: &[u8]) -> io::Result<(Self, usize)> {
        let mut record = Self::default();
        let mut length = 0;
        let mut lines = text.split_inclusive(|&byte| byte == b'\n');
        match lines.next() {
            Some(line @ (ORIGINAL | WITH_SONGS | WITH_DISCS)) => length += line.len(),
            // A crash has kept the first line from being written, so nothing has happened either.
            Some(line) if !line.ends_with(b"\n") || line.contains(&0) => return Ok((record, 0)),
            None => return Ok((record, 0)),
            Some(_) => {
                let reason = tr!(
                    // Translators: In “The app was interrupted, and cannot finish it or put its files back now: …”.
                    // “its notes” are the record of an earlier rename.
                    "its notes are by another version of the app"
                );
                return Err(io::Error::new(io::ErrorKind::InvalidData, reason));
            }
        }
        let mut position = length;
        for line in lines {
            // The last line can have been cut off by a crash.
            let text = line.strip_suffix(b"\n");
            let before = record.stage;
            if text.and_then(|text| record.read(text)).is_none() {
                break;
            }
            position += line.len();
            if record.stage != before {
                length = position;
            }
        }
        Ok((record, length))
    }
}

/// The notes of a rename that is under way.
#[derive(Debug)]
pub(super) struct Journal {
    pub record: Record,
    pub path: PathBuf,
    file: File,
}

impl Journal {
    /// Write down what is going to happen.
    pub(super) fn create(path: &Path, mut record: Record) -> io::Result<Self> {
        point("note");
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(&record.start())?;
        file.sync_all()?;
        if let Some(folder) = path.parent() {
            system::sync_folder(folder)?;
        }
        record.stage = Stage::Copying;
        let path = path.to_owned();
        Ok(Self { record, path, file })
    }

    /// Go on with notes of an earlier start.
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let (record, length) = Record::parse(&fs::read(path)?)?;
        let file = OpenOptions::new().write(true).open(path)?;
        let path = path.to_owned();
        let mut journal = Self { record, path, file };
        // What comes next follows the last word that says how far it got.
        journal.cut_off(length as u64)?;
        Ok(journal)
    }

    fn write(&mut self, text: &[u8]) -> io::Result<()> {
        point("note");
        let length = self.file.metadata()?.len();
        let written = self.file.write_all(text);
        let written = written.and_then(|()| self.file.sync_all());
        if written.is_err() {
            // What comes next goes by the lines before.
            let _ = self.cut_off(length);
        }
        written
    }

    fn cut_off(&mut self, length: u64) -> io::Result<()> {
        self.file.set_len(length)?;
        // Windows does not shorten a file that only takes more at its end.
        self.file.seek(SeekFrom::End(0))?;
        self.file.sync_all()
    }

    /// Write down which files get other names, and which of them are deleted at the end.
    pub(super) fn parking(&mut self, renames: Vec<Rename>, deletes: Vec<Delete>) -> io::Result<()> {
        let mut text = Vec::new();
        for rename in &renames {
            add_marked(
                &mut text,
                "rename",
                &[&rename.from, &rename.to],
                rename.mark,
            );
        }
        for delete in &deletes {
            let [mark, other] = [delete.mark, delete.other_mark]
                .map(|mark| [mark.size.to_string(), mark.time.to_string()]);
            let values = [
                paths::to_bytes(&delete.path),
                mark[0].as_bytes(),
                mark[1].as_bytes(),
                paths::to_bytes(&delete.other),
                other[0].as_bytes(),
                other[1].as_bytes(),
            ];
            add(&mut text, "delete", &values);
        }
        self.record.renames = renames;
        self.record.deletes = deletes;
        add(&mut text, "parking", &[]);
        self.write(&text)?;
        self.record.stage = Stage::Parking;
        Ok(())
    }

    /// Write down that every file is out of the way that was in one.
    pub(super) fn placing(&mut self) -> io::Result<()> {
        self.write(PLACING)?;
        self.record.stage = Stage::Placing;
        Ok(())
    }

    /// Take the last note away, as no file has its new name any more. Those that were in the way can
    /// go back then. This also works on a drive that is full.
    pub(super) fn park_again(&mut self) -> io::Result<()> {
        point("note");
        let length = self.file.metadata()?.len();
        self.cut_off(length.saturating_sub(PLACING.len() as u64))?;
        self.record.stage = Stage::Parking;
        Ok(())
    }

    /// Write down that all files are in their new places. From here on, nothing is put back.
    pub(super) fn commit(&mut self) -> io::Result<()> {
        let mut text = Vec::new();
        for (index, file) in self.record.files.iter_mut().enumerate() {
            let found = match self.record.act {
                // A Linux share can show its own times only once the file is open.
                Act::Copy => File::open(&file.to).and_then(|copy| Stat::of(&copy)),
                _ => Stat::itself(&file.to),
            };
            let found = found.or_else(|_| Stat::itself(&file.to))?;
            file.mark = Mark::from(&found);
            file.touched = touched(&found);
            let Mark { size, time } = file.mark;
            let values = [index as u64, size].map(|value| value.to_string());
            let [index, size] = values;
            let values = [index, size, time.to_string(), file.touched.to_string()];
            let values = values.each_ref().map(String::as_bytes);
            add(&mut text, "result", &values);
        }
        let now = SystemTime::now();
        let time = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let time = time.as_nanos().to_string();
        add(&mut text, "committed", &[time.as_bytes()]);
        self.write(&text)?;
        self.record.committed = Some(now);
        self.record.stage = Stage::Committed;
        Ok(())
    }

    /// Write down that nothing is left to do.
    pub(super) fn close(&mut self) -> io::Result<()> {
        let mut text = Vec::new();
        for path in &self.record.removed {
            add(&mut text, "removed", &[paths::to_bytes(path)]);
        }
        add(&mut text, "done", &[]);
        self.write(&text)?;
        self.record.stage = Stage::Done;
        Ok(())
    }
}

impl Moved {
    pub(super) fn with_kept(kept: &Kept) -> Self {
        let fields = |kept: &Kept| {
            kept.iter()
                .map(|(field, value)| (field.key().into(), value.clone()))
                .collect()
        };
        let songs = kept.songs().iter().map(|song| Song {
            part: song.part,
            title: song.title.clone(),
            kept: fields(&song.kept),
        });
        Self {
            kept: fields(kept),
            songs: songs.collect(),
            ..Self::default()
        }
    }

    /// File fields come before the first song. Each song starts a new group of fields.
    fn fields(&mut self) -> &mut Fields {
        self.songs
            .last_mut()
            .map_or(&mut self.kept, |song| &mut song.kept)
    }

    pub(super) fn kept(&self) -> Kept {
        // A later build can have fields that this one does not know.
        let known = |(key, kept): &(String, KeptValue)| Some((Field::from_key(key)?, kept.clone()));
        let mut kept: Kept = self.kept.iter().filter_map(known).collect();
        let songs = self.songs.iter().map(|song| KeptSong {
            part: song.part,
            title: song.title.clone(),
            kept: song.kept.iter().filter_map(known).collect(),
        });
        kept.set_songs(songs.collect());
        kept
    }
}
