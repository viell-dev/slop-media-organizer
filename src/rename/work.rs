//! Carrying out renames: all of the files or none, also when something fails or the app crashes
//! halfway.
//!
//! A file stays the same one where its drive can give it a new path. For another drive, all files
//! are written there first and compared, and only once every file has its new name are the old ones
//! deleted. What is going to be done is noted before it happens, so that it can be put back, or
//! finished, at the next start.

use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use self::{
    fill::{Drive, Fill, Source, check_space, fill},
    journal::{Act, Journal, Moved, Record, Stage},
    steps::{Mark, Rename, look, own_name},
};
use super::{existing, key, parent, sheet};
use crate::{
    issues::access_reason,
    library::{Renamed, RenamedFiles},
    mounts::Mounts,
    tags::Kept,
};

mod fill;
mod journal;
mod steps;

/// Files to be renamed, moved or copied.
#[derive(Debug, Default)]
pub struct Work {
    pub(super) copies: bool,
    /// Whether this undoes the last rename.
    pub(super) undoes: bool,
    pub(super) files: Vec<File>,
    /// Copies to be deleted.
    pub(super) unwanted: Vec<PathBuf>,
    /// Folders that are to be there, also with nothing in them.
    pub(super) folders: Vec<PathBuf>,
    /// Folders to be removed if they are empty at the end, each before the one it is in.
    pub(super) emptied: Vec<PathBuf>,
}

/// A file with its old and new paths.
#[derive(Debug)]
pub(super) struct File {
    pub from: PathBuf,
    pub to: PathBuf,
    /// The folder at the top of the new path.
    pub base: PathBuf,
    pub song: bool,
    /// What it is to have, if it is a sheet that gets other names in it.
    pub sheet: Option<Vec<u8>>,
    /// What only the library has for it.
    pub kept: Kept,
}

/// How far the writing of files has got, in bytes.
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    /// What has been written, and read again.
    pub done: u64,
    /// What is to be written and read again.
    pub total: u64,
}

/// How to follow a rename, and how to stop it.
pub struct Control<'a> {
    /// Stops the writing of files, after which everything is put back.
    pub stop: &'a AtomicBool,
    /// Called often while files are written.
    pub progress: &'a dyn Fn(Progress),
}

impl std::fmt::Debug for Control<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("stop", self.stop)
            .finish_non_exhaustive()
    }
}

/// Why nothing was renamed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    /// The user has stopped it.
    Stopped,
    /// A drive does not have enough space.
    Space {
        /// What the files need, in bytes.
        needed: u64,
        /// What the drive has left.
        left: u64,
        /// A folder on that drive.
        place: PathBuf,
    },
    /// Something failed. Everything is as it was before.
    Failed {
        /// The file or folder it is about.
        path: PathBuf,
        /// What happened to it.
        reason: String,
    },
    /// A rename has stopped halfway, and could not be put back or finished yet, for this reason.
    Stuck(String),
}

/// What stops a rename halfway.
#[derive(Debug)]
enum Trouble {
    Stopped,
    Space {
        needed: u64,
        left: u64,
        place: PathBuf,
    },
    /// A file could not get a new path, as if the folders were on different drives.
    Apart(PathBuf),
    File {
        path: PathBuf,
        reason: String,
    },
    /// It could not be put back either.
    Stuck(String),
}

impl Trouble {
    fn at(path: &Path, error: &io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::CrossesDevices => Self::Apart(path.to_owned()),
            io::ErrorKind::StorageFull => Self::file(path, "the drive is full".to_owned()),
            io::ErrorKind::AlreadyExists => {
                Self::file(path, "there is something with this name by now".to_owned())
            }
            _ => Self::file(path, access_reason(error)),
        }
    }

    fn file(path: &Path, reason: String) -> Self {
        Self::File {
            path: path.to_owned(),
            reason,
        }
    }
}

/// A rename that has happened, for the library to follow before it is [closed](Renames::close).
#[derive(Debug)]
pub struct Done {
    journal: Journal,
    /// Why old files are left that should have been deleted.
    pub left: Option<String>,
}

impl Done {
    /// What the library has to know about it.
    #[must_use]
    pub fn renames(&self) -> RenamedFiles {
        let record = &self.journal.record;
        let songs = record.files.iter().filter(|file| file.song);
        let songs = songs.map(|file| Renamed {
            from: file.from.clone(),
            to: file.to.clone(),
            kept: file.kept(),
        });
        // Only to undo copies are files deleted that do not have another place.
        let alone = record.act == Act::Undo && record.files.is_empty();
        let deleted = record.renames.iter().filter(|_| alone);
        RenamedFiles {
            files: songs.collect(),
            copies: record.act == Act::Copy,
            deleted: deleted.map(|rename| rename.from.clone()).collect(),
        }
    }
}

/// What came of a rename that a crash had interrupted.
#[derive(Debug)]
pub enum Recovered {
    /// There was none.
    Nothing,
    /// All files are where they were before it, but for those that someone else has taken away or
    /// changed.
    PutBack(Vec<PathBuf>),
    /// All files are in their new places.
    Finished(Box<Done>),
}

/// The last rename, as far as it can be undone.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Last {
    /// Whether it has made copies.
    pub copies: bool,
    /// How many songs it was about.
    pub songs: usize,
}

/// Carries out renames, one at a time, and keeps notes of the last one.
#[derive(Clone, Debug)]
pub struct Renames {
    /// The notes of the one that is under way.
    pending: PathBuf,
    /// The notes of the one that can be undone.
    last: PathBuf,
}

impl Renames {
    /// Keep the notes in a folder.
    #[must_use]
    pub fn new(folder: &Path) -> Self {
        Self {
            pending: folder.join("rename-pending.txt"),
            last: folder.join("rename-last.txt"),
        }
    }

    /// Rename files. Either all of them have their new names afterwards, or none.
    ///
    /// # Errors
    /// Fails if a file cannot get its new name, or if an earlier rename is still halfway.
    pub fn run(&self, work: &Work, control: &Control<'_>) -> Result<Done, Failure> {
        if self.pending.exists() {
            let reason = "an earlier one has to be finished first".to_owned();
            return Err(Failure::Stuck(reason));
        }
        let mut result = self.attempt(work, false, control);
        if matches!(result, Err(Trouble::Apart(_))) {
            result = self.attempt(work, true, control);
        }
        result.map_err(|trouble| match trouble {
            Trouble::Stopped => Failure::Stopped,
            Trouble::Space {
                needed,
                left,
                place,
            } => Failure::Space {
                needed,
                left,
                place,
            },
            Trouble::File { path, reason } => Failure::Failed { path, reason },
            Trouble::Stuck(reason) => Failure::Stuck(reason),
            Trouble::Apart(path) => Failure::Failed {
                path,
                reason: "its drive does not allow it".to_owned(),
            },
        })
    }

    fn attempt(&self, work: &Work, apart: bool, control: &Control<'_>) -> Result<Done, Trouble> {
        let mut prepared = Prepared::default();
        prepared.add(work, apart)?;
        check_space(&prepared.fills)?;
        let record = std::mem::take(&mut prepared.record);
        let journal = Journal::create(&self.pending, record);
        let mut journal = journal.map_err(|error| Trouble::at(&self.pending, &error))?;
        let Err(trouble) = prepared.carry_out(&mut journal, control) else {
            return Ok(finish(journal));
        };
        let lost = self.put_back(&journal.record).map_err(Trouble::Stuck)?;
        let reason = || "another program has taken it away".to_owned();
        Err(lost
            .first()
            .map_or(trouble, |path| Trouble::file(path, reason())))
    }

    /// Put everything back, and forget about it. Returns the files that are in neither place, as
    /// someone else has taken them away or changed them.
    fn put_back(&self, record: &Record) -> Result<Vec<PathBuf>, String> {
        let mut lost = Vec::new();
        let failed = |path: &Path, error: &io::Error| {
            format!("{}: {}", path.display(), access_reason(error))
        };
        if record.stage >= Stage::Moving {
            for rename in record.renames.iter().rev() {
                let there = rename
                    .put_back()
                    .map_err(|error| failed(&rename.to, &error))?;
                if !there {
                    lost.push(rename.from.clone());
                }
            }
        }
        if record.stage >= Stage::Copying {
            for temp in &record.temps {
                if look(temp).map_err(|error| failed(temp, &error))?.is_some() {
                    fs::remove_file(temp).map_err(|error| failed(temp, &error))?;
                }
            }
            for folder in record.folders.iter().rev() {
                // It stays if someone has put something in it.
                let _ = fs::remove_dir(folder);
            }
        }
        fs::remove_file(&self.pending).map_err(|error| failed(&self.pending, &error))?;
        Ok(lost)
    }

    /// Put back or finish what a crash has interrupted. Call this before files are looked for.
    ///
    /// # Errors
    /// Fails with [`Failure::Stuck`] if that is not possible now, such as without the drive.
    pub fn recover(&self) -> Result<Recovered, Failure> {
        if !self.pending.exists() {
            return Ok(Recovered::Nothing);
        }
        let at_notes = |error: io::Error| Failure::Stuck(access_reason(&error));
        let record = Record::load(&self.pending).map_err(at_notes)?;
        let mounts = Mounts::now();
        if let Some(missing) = record.mounts.iter().find(|folder| !mounts.has(folder)) {
            let missing = missing.display();
            let reason = format!("the drive at {missing} is not connected");
            return Err(Failure::Stuck(reason));
        }
        if record.stage < Stage::Committed {
            let lost = self.put_back(&record).map_err(Failure::Stuck)?;
            return Ok(Recovered::PutBack(lost));
        }
        let journal = Journal::open(&self.pending, record).map_err(at_notes)?;
        Ok(Recovered::Finished(Box::new(finish(journal))))
    }

    /// Leave the files of an interrupted rename as they are.
    ///
    /// # Errors
    /// Fails if its notes cannot be deleted.
    pub fn abandon(&self) -> io::Result<()> {
        fs::remove_file(&self.pending)
    }

    /// Keep a rename as the last one, once the library has followed it.
    ///
    /// # Errors
    /// Fails if its notes cannot be written. The library then follows it again at the next start.
    pub fn close(&self, mut done: Done) -> io::Result<()> {
        if done.left.is_some() {
            // The old files are deleted at the next start.
            return Ok(());
        }
        done.journal.close()?;
        if done.journal.record.act != Act::Undo {
            return fs::rename(&self.pending, &self.last);
        }
        if self.last.exists() {
            fs::remove_file(&self.last)?;
        }
        fs::remove_file(&self.pending)
    }

    /// What there is to undo, if anything.
    #[must_use]
    pub fn last(&self) -> Option<Last> {
        let record = Record::load(&self.last).ok()?;
        (record.stage == Stage::Done).then(|| Last {
            copies: record.act == Act::Copy,
            songs: record.files.iter().filter(|file| file.song).count(),
        })
    }

    /// What there is to do to undo the last rename, with remarks on files that this leaves out.
    ///
    /// # Errors
    /// Fails with the reasons if it cannot be undone.
    pub fn undo(&self) -> Result<(Work, Vec<String>), Vec<String>> {
        let record = Record::load(&self.last).map_err(|error| vec![access_reason(&error)])?;
        let mounts = Mounts::now();
        let missing = record.mounts.iter().filter(|folder| !mounts.has(folder));
        let missing = missing.map(|at| format!("The drive at {} is not connected.", at.display()));
        let missing: Vec<_> = missing.collect();
        if !missing.is_empty() {
            return Err(missing);
        }
        let mut work = Work {
            undoes: true,
            emptied: record.folders.iter().rev().cloned().collect(),
            folders: record.removed.iter().rev().cloned().collect(),
            ..Work::default()
        };
        let mut errors = Vec::new();
        let mut notes = Vec::new();
        let leaving = record.files.iter().filter(|_| record.act != Act::Copy);
        let leaving: HashSet<_> = leaving.map(|file| key(&file.to)).collect();
        for file in &record.files {
            let (from, to) = (file.from.display(), file.to.display());
            let found = match look(&file.to) {
                Ok(Some(found)) => Mark::from(&found),
                Ok(None) => {
                    notes.push(format!("{to} is not there any more."));
                    continue;
                }
                Err(error) => {
                    errors.push(format!(
                        "{to} cannot be reached: {}.",
                        access_reason(&error)
                    ));
                    continue;
                }
            };
            if record.act == Act::Copy {
                if found != file.mark {
                    notes.push(format!(
                        "{to} has changed since it was copied, so it stays."
                    ));
                } else if fs::metadata(&file.from).is_ok_and(|original| original.is_file()) {
                    work.unwanted.push(file.to.clone());
                } else {
                    notes.push(format!("{to} stays, as {from} is not there any more."));
                }
                continue;
            }
            let taken = file.from != file.to && !leaving.contains(&key(&file.from));
            if taken && !matches!(look(&file.from), Ok(None)) {
                errors.push(format!("There is another file at {from} by now."));
            }
            work.files.push(reversed(file, &record, found));
        }
        if errors.is_empty() {
            Ok((work, notes))
        } else {
            Err(errors)
        }
    }
}

/// What brings a file back to where it was.
fn reversed(file: &Moved, record: &Record, found: Mark) -> File {
    let sheet = file.sheet.as_ref().and_then(|before| {
        if found == file.mark {
            return Some(before.clone());
        }
        // Someone has changed the sheet since, so only the names in it are put back.
        let there = |path: &Path, same: bool| {
            let mut files = record.files.iter().map(|file| file.to.as_path());
            let alike = |to: &Path| {
                let (to, path) = (to.with_extension(""), path.with_extension(""));
                key(&to) == key(&path)
            };
            let found = files.find(|to| {
                if same {
                    key(to) == key(path)
                } else {
                    alike(to)
                }
            });
            found.map(Path::to_owned)
        };
        let back = |path: &Path| {
            let file = record.files.iter().find(|file| file.to == path);
            file.map_or_else(|| path.to_owned(), |file| file.from.clone())
        };
        let now = fs::read(&file.to).ok()?;
        sheet::follow(&now, (&file.to, &file.from), there, back).sheet
    });
    let base = if file.from.starts_with(&file.base) {
        file.base.clone()
    } else {
        parent(&file.from).to_owned()
    };
    File {
        from: file.to.clone(),
        to: file.from.clone(),
        base,
        song: file.song,
        sheet,
        kept: file.kept(),
    }
}

/// What a rename does, worked out from the drives of the files.
#[derive(Default)]
struct Prepared {
    record: Record,
    fills: Vec<Fill>,
    /// Originals that are deleted at the end, under the names they have until then.
    deletes: Vec<(PathBuf, Mark)>,
    /// Files that make room for others, or are to be deleted.
    parks: Vec<Rename>,
    /// Written files that get their real names, with those that only get another path.
    places: Vec<Rename>,
    /// Folders that get other capitals.
    recased: Vec<Rename>,
    names: Names,
}

/// Names that nothing else has.
struct Names {
    random: u64,
    count: usize,
}

impl Default for Names {
    fn default() -> Self {
        Self {
            random: fastrand::u64(..),
            count: 0,
        }
    }
}

impl Names {
    /// A new name in a folder. It is hidden, and not that of an audio file.
    fn next(&mut self, folder: &Path) -> PathBuf {
        self.count += 1;
        folder.join(own_name(self.random, self.count))
    }
}

impl Prepared {
    /// Work out what to do. With `apart`, no file is on the drive that it goes to.
    fn add(&mut self, work: &Work, apart: bool) -> Result<(), Trouble> {
        let mounts = Mounts::now();
        let mut around = HashSet::new();
        let mut drives = HashMap::new();
        let mut drive = |folder: &Path| {
            if let Some(drive) = drives.get(folder) {
                return Ok(*drive);
            }
            let found = Drive::of(folder).map_err(|error| Trouble::at(folder, &error))?;
            around.insert(mounts.of(existing(folder)).to_owned());
            drives.insert(folder.to_owned(), found);
            Ok(found)
        };
        let targets: HashSet<_> = work.files.iter().map(|file| key(&file.to)).collect();
        for file in &work.files {
            let mark = Mark::of(&file.from).map_err(|error| Trouble::at(&file.from, &error))?;
            let same = drive(parent(&file.from))? == drive(parent(&file.to))? && !apart;
            if same && !work.copies && file.sheet.is_none() {
                self.add_rename(file, mark, targets.contains(&key(&file.from)));
            } else {
                self.add_fill(file, mark, work.copies);
                if !work.copies {
                    self.add_delete(&file.from, mark);
                }
            }
            let sheet = file.sheet.as_ref().and_then(|_| fs::read(&file.from).ok());
            let kept = file
                .kept
                .iter()
                .map(|(field, kept)| (field.key().into(), kept.clone()));
            self.record.files.push(Moved {
                from: file.from.clone(),
                to: file.to.clone(),
                base: file.base.clone(),
                song: file.song,
                sheet,
                kept: kept.collect(),
                mark: Mark::default(),
            });
        }
        for path in &work.unwanted {
            drive(parent(path))?;
            let mark = Mark::of(path).map_err(|error| Trouble::at(path, &error))?;
            self.add_delete(path, mark);
        }
        self.add_folders(work);
        self.record.act = match work {
            Work { undoes: true, .. } => Act::Undo,
            Work { copies: true, .. } => Act::Copy,
            _ => Act::Move,
        };
        self.record.emptied.clone_from(&work.emptied);
        self.record.temps = self.fills.iter().map(|fill| fill.temp.clone()).collect();
        self.record.mounts = around.into_iter().collect();
        Ok(())
    }

    /// Have a file get another path on its drive.
    fn add_rename(&mut self, file: &File, mark: Mark, in_the_way: bool) {
        let from = if in_the_way {
            self.park(&file.from, mark)
        } else {
            file.from.clone()
        };
        self.places.push(Rename {
            from,
            to: file.to.clone(),
            mark: Some(mark),
        });
    }

    /// Have a new file written.
    fn add_fill(&mut self, file: &File, mark: Mark, copies: bool) {
        let from = file.from.clone();
        let is_link = || fs::symlink_metadata(&from).is_ok_and(|found| found.is_symlink());
        let (source, size, mark) = if let Some(sheet) = &file.sheet {
            (Source::Text(from, sheet.clone()), sheet.len() as u64, mark)
        } else if !is_link() {
            (Source::Contents(from), mark.size, mark)
        } else if let Some(target) = fs::metadata(&from).ok().filter(|_| copies) {
            // A copy is to be a file of its own.
            let mark = Mark::from(&target);
            (Source::Contents(from), mark.size, mark)
        } else {
            (Source::Link(from), 0, mark)
        };
        let temp = self.names.next(parent(&file.to));
        self.places.push(Rename {
            from: temp.clone(),
            to: file.to.clone(),
            // This is known once it is written.
            mark: None,
        });
        self.fills.push(Fill {
            source,
            temp,
            size,
            mark,
        });
    }

    /// Move a file out of the way, under a name in its own folder that nothing else has.
    fn park(&mut self, path: &Path, mark: Mark) -> PathBuf {
        let parked = self.names.next(parent(path));
        self.parks.push(Rename {
            from: path.to_owned(),
            to: parked.clone(),
            mark: Some(mark),
        });
        parked
    }

    /// Have a file deleted at the end. It is out of the way from before then, which also shows
    /// whether it can be deleted.
    fn add_delete(&mut self, path: &Path, mark: Mark) {
        let parked = self.park(path, mark);
        self.deletes.push((parked, mark));
    }

    /// Find the folders to be created, and those that have the same name in other capitals on a
    /// drive that does not tell them apart.
    fn add_folders(&mut self, work: &Work) {
        let mut known = HashSet::new();
        let mut names = HashMap::<PathBuf, HashSet<_>>::new();
        let files = work
            .files
            .iter()
            .map(|file| (parent(&file.to), Some(&file.base)));
        let files = files.filter(|(folder, _)| known.insert(folder.to_path_buf()));
        let folders: Vec<_> = files.collect();
        let wanted = work.folders.iter().map(|folder| (folder.as_path(), None));
        let mut created = HashSet::new();
        let mut recased = HashSet::new();
        for (folder, base) in folders.into_iter().chain(wanted) {
            let missing = folder.ancestors().take_while(|folder| !folder.exists());
            let missing: Vec<_> = missing.map(Path::to_owned).collect();
            for folder in missing.into_iter().rev() {
                if created.insert(folder.clone()) {
                    self.record.folders.push(folder);
                }
            }
            let Some(base) = base else { continue };
            let within = folder.ancestors().take_while(|folder| *folder != base);
            for folder in within.filter(|folder| folder.starts_with(base) && folder.exists()) {
                let around = parent(folder);
                let names = names.entry(around.to_owned()).or_insert_with(|| {
                    let items = fs::read_dir(around).into_iter().flatten().flatten();
                    items.map(|item| item.file_name()).collect()
                });
                let Some(name) = folder.file_name() else {
                    continue;
                };
                if names.contains(name) || !recased.insert(folder.to_owned()) {
                    continue;
                }
                let lower = name.to_string_lossy().to_lowercase();
                let old = names
                    .iter()
                    .find(|name| name.to_string_lossy().to_lowercase() == lower);
                if let Some(old) = old {
                    let between = self.names.next(around);
                    for (from, to) in [
                        (around.join(old), between.clone()),
                        (between, folder.to_owned()),
                    ] {
                        let mark = None;
                        self.recased.push(Rename { from, to, mark });
                    }
                }
            }
        }
    }

    /// Do everything up to the point from which on nothing is put back.
    fn carry_out(self, journal: &mut Journal, control: &Control<'_>) -> Result<(), Trouble> {
        self.write(journal, control)?;
        self.note(journal)?;
        let record = &journal.record;
        for rename in &record.renames {
            rename
                .make()
                .map_err(|error| Trouble::at(&rename.to, &error))?;
        }
        // What is deleted has to be the same as what was copied.
        for (path, mark) in &record.deletes {
            if Mark::of(path).map_err(|error| Trouble::at(path, &error))? != *mark {
                let original = record.renames.iter().find(|rename| rename.to == *path);
                let path = original.map_or(path, |rename| &rename.from);
                let reason = "it has changed in the meantime".to_owned();
                return Err(Trouble::file(path, reason));
            }
        }
        if !record.deletes.is_empty() {
            sync_folders(record)?;
        }
        journal
            .commit()
            .map_err(|error| Trouble::at(&journal.path, &error))
    }

    /// Create the folders and write the files.
    fn write(&self, journal: &Journal, control: &Control<'_>) -> Result<(), Trouble> {
        for folder in &journal.record.folders {
            match fs::create_dir(folder) {
                // A folder before it can be the same one to its drive.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && folder.is_dir() => {}
                result => result.map_err(|error| Trouble::at(folder, &error))?,
            }
        }
        fill(&self.fills, control)
    }

    /// Note which files get other names, now that those that were written are known.
    fn note(mut self, journal: &mut Journal) -> Result<(), Trouble> {
        let written: HashSet<_> = self.fills.iter().map(|fill| &fill.temp).collect();
        for place in &mut self.places {
            if written.contains(&place.from) {
                let mark = Mark::of(&place.from);
                place.mark = Some(mark.map_err(|error| Trouble::at(&place.to, &error))?);
            }
        }
        let renames = self
            .parks
            .into_iter()
            .chain(self.places)
            .chain(self.recased);
        let noted = journal.moving(renames.collect(), self.deletes);
        noted.map_err(|error| Trouble::at(&journal.path, &error))
    }
}

/// Have the new names of files survive a power cut before the old files are deleted.
fn sync_folders(record: &Record) -> Result<(), Trouble> {
    let files = record.files.iter().map(|file| parent(&file.to));
    let folders = record.folders.iter().map(|folder| parent(folder));
    let folders: HashSet<_> = files.chain(folders).collect();
    for folder in folders {
        let synced = fs::File::open(folder).and_then(|folder| folder.sync_all());
        match synced {
            // Not every drive can do this for folders.
            Err(error)
                if error.kind() != io::ErrorKind::InvalidInput
                    && error.kind() != io::ErrorKind::Unsupported =>
            {
                return Err(Trouble::at(folder, &error));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Delete old files and empty folders once all files are in their new places.
fn finish(mut journal: Journal) -> Done {
    let mut left = None;
    for (path, mark) in &journal.record.deletes {
        let deleted = match look(path) {
            Ok(Some(found)) if mark.fits(Mark::from(&found)) => fs::remove_file(path),
            // It has changed since it was copied, so it goes back to where it was.
            Ok(Some(_)) => {
                let mut renames = journal.record.renames.iter();
                let parked = renames.find(|rename| rename.to == *path);
                parked.map_or(Ok(()), |rename| rename.put_back().map(drop))
            }
            Ok(None) => Ok(()),
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            let folder = parent(path).display();
            left = Some(format!("{folder}: {}", access_reason(&error)));
        }
    }
    let record = &mut journal.record;
    let emptied = record.emptied.iter();
    record.removed = emptied
        .filter(|folder| fs::remove_dir(folder).is_ok())
        .cloned()
        .collect();
    Done { journal, left }
}

#[cfg(test)]
mod tests;
