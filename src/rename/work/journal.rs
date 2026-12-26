//! The notes of a rename, written before anything happens, so that it can be put back or finished
//! after a crash, and undone later.
//!
//! Each line has a word and its values with tabs between them. The lines up to `ready` say what is
//! going to be created, those up to `moving` which files get other names, and those up to
//! `committed` what the files are like then. What comes after the last of these three words did not
//! happen.

use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

use super::steps::{Mark, Rename};
use crate::tags::{Field, Kept, KeptValue};

const VERSION: &str = "1";

/// How far a rename has got.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Stage {
    /// Nothing has happened yet.
    #[default]
    Noted,
    /// Folders are created and copies are written, under names that nothing else has.
    Copying,
    /// The files get their new names.
    Moving,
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

/// A file with its old and new paths.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Moved {
    pub from: PathBuf,
    pub to: PathBuf,
    /// The folder at the top of the new path, which stays as it is.
    pub base: PathBuf,
    pub song: bool,
    /// What the file had before, if it is a sheet that got other names in it.
    pub sheet: Option<Vec<u8>>,
    /// What only the library has for it, by the names under which fields are stored.
    pub kept: Vec<(String, KeptValue)>,
    /// What it is like in its new place, once it is there.
    pub mark: Mark,
}

/// What a rename does.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Record {
    pub stage: Stage,
    pub act: Act,
    /// Where the drives of the files are mounted.
    pub mounts: Vec<PathBuf>,
    pub files: Vec<Moved>,
    /// Folders to be created, each after the one it is in.
    pub folders: Vec<PathBuf>,
    /// New files under names that nothing else has.
    pub temps: Vec<PathBuf>,
    /// Folders to be removed if they are empty at the end, each before the one it is in.
    pub emptied: Vec<PathBuf>,
    pub renames: Vec<Rename>,
    /// Files to be deleted at the end.
    pub deletes: Vec<(PathBuf, Mark)>,
    /// Folders that were removed.
    pub removed: Vec<PathBuf>,
}

fn add(text: &mut Vec<u8>, word: &str, values: &[&OsStr]) {
    text.extend(word.as_bytes());
    for value in values {
        text.push(b'\t');
        for &byte in value.as_bytes() {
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

fn flag(set: bool) -> &'static OsStr {
    OsStr::new(if set { "1" } else { "0" })
}

/// The values of a line in their order.
struct Values(std::vec::IntoIter<Vec<u8>>);

impl Values {
    fn path(&mut self) -> Option<PathBuf> {
        Some(std::ffi::OsString::from_vec(self.0.next()?).into())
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
    let mut values: Vec<&OsStr> = paths.iter().map(|path| path.as_os_str()).collect();
    values.extend(mark.iter().flatten().map(OsStr::new));
    add(text, word, &values);
}

impl Record {
    /// The first lines, up to `ready`.
    fn start(&self) -> Vec<u8> {
        let mut text = Vec::new();
        add(&mut text, "renames", &[VERSION.as_ref()]);
        let act = match self.act {
            Act::Move => "move",
            Act::Copy => "copy",
            Act::Undo => "undo",
        };
        add(&mut text, "act", &[act.as_ref()]);
        let mut paths = |word, paths: &[PathBuf]| {
            for path in paths {
                add(&mut text, word, &[path.as_os_str()]);
            }
        };
        paths("mount", &self.mounts);
        paths("folder", &self.folders);
        paths("temp", &self.temps);
        paths("empty", &self.emptied);
        for file in &self.files {
            let song = flag(file.song);
            let paths = [&file.from, &file.to, &file.base].map(|path| path.as_os_str());
            add(&mut text, "file", &[song, paths[0], paths[1], paths[2]]);
            if let Some(sheet) = &file.sheet {
                add(&mut text, "sheet", &[OsStr::from_bytes(sheet)]);
            }
            for (field, kept) in &file.kept {
                add(&mut text, "kept", &[field.as_ref()]);
                for (in_file, values) in [(false, &kept.values), (true, &kept.in_file)] {
                    for value in values {
                        add(&mut text, "value", &[flag(in_file), value.as_ref()]);
                    }
                }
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
            b"mount" => self.mounts.push(values.path()?),
            b"folder" => self.folders.push(values.path()?),
            b"temp" => self.temps.push(values.path()?),
            b"empty" => self.emptied.push(values.path()?),
            b"file" => self.files.push(Moved {
                song: values.flag()?,
                from: values.path()?,
                to: values.path()?,
                base: values.path()?,
                ..Moved::default()
            }),
            b"sheet" => self.files.last_mut()?.sheet = Some(values.0.next()?),
            b"kept" => {
                let kept = &mut self.files.last_mut()?.kept;
                kept.push((values.text()?, KeptValue::default()));
            }
            b"value" => {
                let (_, kept) = self.files.last_mut()?.kept.last_mut()?;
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
            b"delete" => self.deletes.push((values.path()?, values.mark()?)),
            b"result" => {
                let index: usize = values.text()?.parse().ok()?;
                self.files.get_mut(index)?.mark = values.mark()?;
            }
            b"removed" => self.removed.push(values.path()?),
            b"ready" => self.stage = Stage::Copying,
            b"moving" => self.stage = Stage::Moving,
            b"committed" => self.stage = Stage::Committed,
            b"done" => self.stage = Stage::Done,
            _ => return None,
        }
        Some(())
    }

    /// Read the notes of a rename.
    pub(super) fn load(path: &Path) -> io::Result<Self> {
        let text = fs::read(path)?;
        let mut record = Self::default();
        let mut lines = text.split_inclusive(|&byte| byte == b'\n');
        let mut first = Vec::new();
        add(&mut first, "renames", &[VERSION.as_ref()]);
        match lines.next() {
            Some(line) if line == first => {}
            // A crash has kept the first line from being written, so nothing has happened either.
            Some(line) if !line.ends_with(b"\n") || line.contains(&0) => return Ok(record),
            None => return Ok(record),
            Some(_) => {
                let reason = "its notes are by another version of the app";
                return Err(io::Error::new(io::ErrorKind::InvalidData, reason));
            }
        }
        for line in lines {
            // The last line can have been cut off by a crash.
            let line = line.strip_suffix(b"\n");
            if line.and_then(|line| record.read(line)).is_none() {
                break;
            }
        }
        Ok(record)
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
        let mut file = OpenOptions::new()
            .append(true)
            .create_new(true)
            .open(path)?;
        file.write_all(&record.start())?;
        file.sync_all()?;
        if let Some(folder) = path.parent() {
            File::open(folder)?.sync_all()?;
        }
        record.stage = Stage::Copying;
        let path = path.to_owned();
        Ok(Self { record, path, file })
    }

    /// Go on with notes of an earlier start.
    pub(super) fn open(path: &Path, record: Record) -> io::Result<Self> {
        let file = OpenOptions::new().append(true).open(path)?;
        let path = path.to_owned();
        Ok(Self { record, path, file })
    }

    fn write(&mut self, mut text: Vec<u8>, word: &str, stage: Stage) -> io::Result<()> {
        add(&mut text, word, &[]);
        self.file.write_all(&text)?;
        self.file.sync_all()?;
        self.record.stage = stage;
        Ok(())
    }

    /// Write down which files get other names, and which of them are deleted at the end.
    pub(super) fn moving(
        &mut self,
        renames: Vec<Rename>,
        deletes: Vec<(PathBuf, Mark)>,
    ) -> io::Result<()> {
        let mut text = Vec::new();
        for rename in &renames {
            add_marked(
                &mut text,
                "rename",
                &[&rename.from, &rename.to],
                rename.mark,
            );
        }
        for (path, mark) in &deletes {
            add_marked(&mut text, "delete", &[path], Some(*mark));
        }
        self.record.renames = renames;
        self.record.deletes = deletes;
        self.write(text, "moving", Stage::Moving)
    }

    /// Write down that all files are in their new places. From here on, nothing is put back.
    pub(super) fn commit(&mut self) -> io::Result<()> {
        let mut text = Vec::new();
        for (index, file) in self.record.files.iter_mut().enumerate() {
            file.mark = Mark::of(&file.to)?;
            let Mark { size, time } = file.mark;
            let values = [index.to_string(), size.to_string(), time.to_string()];
            let values = values.each_ref().map(OsStr::new);
            add(&mut text, "result", &values);
        }
        self.write(text, "committed", Stage::Committed)
    }

    /// Write down that nothing is left to do.
    pub(super) fn close(&mut self) -> io::Result<()> {
        let mut text = Vec::new();
        for path in &self.record.removed {
            add(&mut text, "removed", &[path.as_os_str()]);
        }
        self.write(text, "done", Stage::Done)
    }
}

impl Moved {
    pub(super) fn kept(&self) -> Kept {
        // A later build can have fields that this one does not know.
        let known = |(key, kept): &(String, KeptValue)| Some((Field::from_key(key)?, kept.clone()));
        self.kept.iter().filter_map(known).collect()
    }
}
