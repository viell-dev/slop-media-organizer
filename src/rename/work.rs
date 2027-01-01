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
    sync::atomic::{AtomicBool, Ordering},
};

use self::{
    fill::{Drive, Fill, Source, Written, check_space, fill},
    journal::{Act, Delete, Journal, Mount, Moved, Record, Stage},
    steps::{Mark, Rename, is_own_name, is_same, is_spelled, look, own_name},
    sync::sync,
};
use super::{
    existing, key,
    lists::{self, Rewrite},
    parent,
};
use crate::{
    delete::remove_folder,
    issues::access_reason,
    library::{Renamed, RenamedFiles},
    mounts::Mounts,
    paths,
    stat::Stat,
    subtracks::is_sheet,
    tags::Kept,
    tr,
};

mod fill;
mod journal;
mod steps;
mod sync;

pub use self::steps::HALFWAY;

/// Something is about to happen, after which a crash finds other files or notes than before. Tests
/// crash here.
fn point(what: &'static str) {
    #[cfg(test)]
    tests::point(what);
    let _ = what;
}

/// Files to be renamed, moved or copied.
#[derive(Debug, Default)]
pub struct Work {
    pub(super) copies: bool,
    /// Whether this undoes the last rename.
    pub(super) undoes: bool,
    pub(super) files: Vec<File>,
    /// The discs that are folders, each with its old and its new folder. Their files are among the
    /// others, and the notes keep which folders these are, so that a disc stays whole later too.
    pub(super) discs: Vec<(PathBuf, PathBuf)>,
    /// Copies to be deleted.
    pub(super) unwanted: Vec<Unwanted>,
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
    /// What changes in the text of a CUE sheet or playlist.
    pub sheet: Option<Rewrite>,
    /// What only the library has for it.
    pub kept: Kept,
}

/// A copy to be deleted.
#[derive(Debug)]
pub(super) struct Unwanted {
    copy: PathBuf,
    original: PathBuf,
    /// What the original was like when it was copied.
    mark: Mark,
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
    /// Stops it, after which everything is put back. Once all files have their new names, it is
    /// too late.
    pub stop: &'a AtomicBool,
    /// Called often while files are written.
    pub progress: &'a dyn Fn(Progress),
}

impl Control<'_> {
    fn check(&self) -> Result<(), Trouble> {
        if self.stop.load(Ordering::Relaxed) {
            Err(Trouble::Stopped)
        } else {
            Ok(())
        }
    }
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
            io::ErrorKind::StorageFull => Self::file(
                path,
                tr!(
                    // Translators: In “{path}: {reason}. Nothing was changed.”
                    "the drive is full"
                )
                .to_owned(),
            ),
            io::ErrorKind::AlreadyExists => {
                Self::file(
                    path,
                    tr!(
                        // Translators: In “{path}: {reason}. Nothing was changed.”
                        "there is something with this name by now"
                    )
                    .to_owned(),
                )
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

    /// Another program has changed a file since it was looked at.
    fn changed(path: &Path) -> Self {
        Self::file(
            path,
            tr!(
                // Translators: In “{path}: {reason}. Nothing was changed.” “it” means the file being renamed.
                "it has changed in the meantime"
            )
            .to_owned(),
        )
    }
}

impl From<(PathBuf, io::Error)> for Trouble {
    fn from((path, error): (PathBuf, io::Error)) -> Self {
        Self::at(&path, &error)
    }
}

/// A rename that has happened, for the library to follow before it is [closed](Renames::close).
#[derive(Debug)]
pub struct Done {
    journal: Journal,
    /// Why old files are left that should have been deleted.
    pub left: Option<String>,
    /// Folders that were to get other capitals and did not, as a program uses something in them.
    pub recased: Vec<PathBuf>,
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
        // Only to undo copies are files deleted that do not have another place. Some of them can
        // have come back.
        let alone = record.act == Act::Undo && record.files.is_empty();
        let deleted = record.renames.iter().filter(|_| alone);
        let deleted = deleted.filter(|rename| matches!(look(&rename.from), Ok(None)));
        RenamedFiles {
            files: songs.collect(),
            copies: record.act == Act::Copy,
            deleted: deleted.map(|rename| rename.from.clone()).collect(),
            when: record.committed,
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
            let reason = tr!(
                // Translators: In “The app was interrupted, and cannot finish it or put its files back now: …”.
                // “one” refers to a rename.
                "an earlier one has to be finished first"
            )
            .to_owned();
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
                reason: tr!(
                    // Translators: In “{path}: {reason}. Nothing was changed.” “its” refers to the file, “it” to the rename.
                    "its drive does not allow it"
                )
                .to_owned(),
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
        let lost = self.put_back(&mut journal).map_err(Trouble::Stuck)?;
        let reason = || {
            tr!(
                // Translators: In “{path}: {reason}. Nothing was changed.” “it” means the file being renamed.
                "another program has taken it away"
            )
            .to_owned()
        };
        Err(lost
            .first()
            .map_or(trouble, |path| Trouble::file(path, reason())))
    }

    /// Put everything back, and forget about it. Returns the files that are in neither place, as
    /// someone else has taken them away or changed them. New files are not among those.
    fn put_back(&self, journal: &mut Journal) -> Result<Vec<PathBuf>, String> {
        let mut lost = Vec::new();
        let failed = |path: &Path, error: &io::Error| {
            tr!(
                "{path}: {reason}",
                path = path.display(),
                reason = access_reason(error)
            )
        };
        let mut undo = |renames: &[Rename]| {
            for rename in renames.iter().rev() {
                let there = rename.put_back();
                let there = there.map_err(|error| failed(rename.known(), &error))?;
                if !there && !is_own_name(&rename.from) {
                    lost.push(rename.from.clone());
                }
            }
            Ok::<_, String>(())
        };
        let stage = journal.record.stage;
        if stage >= Stage::Placing {
            undo(journal.record.steps().1)?;
            sync(&journal.record).map_err(|(path, error)| failed(&path, &error))?;
            // Otherwise, another crash before the end could mix up files that were to take each
            // other's names.
            let parking = journal.park_again();
            parking.map_err(|error| failed(&self.pending, &error))?;
        }
        let record = &journal.record;
        if stage >= Stage::Parking {
            undo(record.steps().0)?;
        }
        if stage >= Stage::Copying {
            for temp in &record.temps {
                if look(temp).map_err(|error| failed(temp, &error))?.is_some() {
                    point("delete");
                    fs::remove_file(temp).map_err(|error| failed(temp, &error))?;
                }
            }
            for folder in record.folders.iter().rev() {
                point("delete");
                // It stays if someone has put something in it.
                let _ = fs::remove_dir(folder);
            }
            sync(record).map_err(|(path, error)| failed(&path, &error))?;
        }
        point("note");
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
        if let Some(missing) = record.missing(false).next() {
            let missing = missing.display();
            let reason = tr!(
                // Translators: In “The app was interrupted, and cannot finish it or put its files back now: …”.
                "the drive at {missing} is not connected",
                missing
            );
            return Err(Failure::Stuck(reason));
        }
        let mut journal = Journal::open(&self.pending).map_err(at_notes)?;
        if journal.record.stage < Stage::Committed {
            let lost = self.put_back(&mut journal).map_err(Failure::Stuck)?;
            return Ok(Recovered::PutBack(lost));
        }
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
        sync(&done.journal.record).map_err(|(_, error)| error)?;
        done.journal.close()?;
        point("note");
        if done.journal.record.act != Act::Undo {
            return fs::rename(&self.pending, &self.last);
        }
        if self.last.exists() {
            fs::remove_file(&self.last)?;
        }
        point("note");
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
    /// `kept` is to tell what only the library has for a file by now, or nothing if the file is not
    /// in the library.
    ///
    /// # Errors
    /// Fails with the reasons if it cannot be undone, or if `kept` fails.
    pub fn undo(
        &self,
        kept: impl Fn(&Path) -> Result<Option<Kept>, String>,
    ) -> Result<(Work, Vec<String>), Vec<String>> {
        let record = Record::load(&self.last).map_err(|error| vec![access_reason(&error)])?;
        let record = in_real_folders(record);
        let missing = record.missing(false);
        let missing =
            missing.map(|at| tr!("The drive at {path} is not connected.", path = at.display()));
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
        let mut copies = Vec::new();
        let mut stays = HashMap::new();
        let leaving = record.files.iter().filter(|_| record.act != Act::Copy);
        let leaving: HashSet<_> = leaving.map(|file| key(&file.to)).collect();
        let mut discs = Disc::all(&record);
        if record.act != Act::Copy {
            errors.extend(Disc::in_the_way(&discs, &record));
        }
        for file in &record.files {
            let (from, to) = (file.from.display(), file.to.display());
            // A copy of a disc is deleted as a whole or not at all.
            let disc = discs.iter_mut().find(|disc| file.to.starts_with(&disc.to));
            let mut disc = disc.filter(|_| record.act == Act::Copy);
            let found = match look(&file.to) {
                Ok(Some(found)) => found,
                Ok(None) => {
                    match &mut disc {
                        Some(disc) => disc.keep(Stays::Changed),
                        None => notes.push(tr!("{to} is not there any more.", to)),
                    }
                    continue;
                }
                Err(error) => {
                    errors.push(tr!(
                        "{to} cannot be reached: {reason}.",
                        to,
                        reason = access_reason(&error)
                    ));
                    continue;
                }
            };
            if record.act == Act::Copy {
                let kept = kept(&file.to).map_err(|error| vec![error])?;
                let same = is_same(&found, file.mark, file.touched)
                    && kept.is_none_or(|kept| kept == file.kept());
                let Some((why, note)) = why_copy_stays(file, same) else {
                    copies.push(file);
                    continue;
                };
                match &mut disc {
                    Some(disc) => disc.keep(why),
                    None => notes.push(note),
                }
                if let Some(stem) = paired_name(file) {
                    stays.insert((stem, file.song), &file.to);
                }
                continue;
            }
            let taken = file.from != file.to && !leaving.contains(&key(&file.from));
            if taken && !matches!(look(&file.from), Ok(None)) {
                errors.push(tr!("There is another file at {from} by now.", from));
            }
            // A file that another program has put in the place of this one goes back like it. Most
            // programs that change tags do that.
            match reversed(file, &record, Mark::from(&found)) {
                Ok(file) => work.files.push(file),
                Err(error) => {
                    errors.push(tr!(
                        "{to} cannot be read: {reason}.",
                        to,
                        reason = access_reason(&error)
                    ));
                }
            }
        }
        notes.extend(discs.iter().filter_map(Disc::note));
        let of_kept_disc = |path: &Path| {
            let mut kept = discs.iter().filter(|disc| disc.kept.is_some());
            kept.any(|disc| path.starts_with(&disc.to))
        };
        // Its folders without files stay as well.
        work.emptied.retain(|folder| !of_kept_disc(folder));
        // The others go back, or are deleted, as a whole again.
        let undone = discs.iter().filter(|disc| disc.kept.is_none());
        work.discs = undone
            .map(|disc| (disc.to.clone(), disc.from.clone()))
            .collect();
        let copies = copies.into_iter().filter(|file| !of_kept_disc(&file.to));
        work.unwanted = unwanted(copies, &stays, &mut notes);
        if errors.is_empty() {
            Ok((work, notes))
        } else {
            Err(errors)
        }
    }
}

/// The copies to delete, of those that are as they were made. The sheet can come before the
/// recording or after it, and one of them stays if the other does.
fn unwanted<'a>(
    copies: impl Iterator<Item = &'a Moved>,
    stays: &HashMap<(String, bool), &PathBuf>,
    notes: &mut Vec<String>,
) -> Vec<Unwanted> {
    let mut unwanted = Vec::new();
    for file in copies {
        if !stays.is_empty()
            && let Some(stem) = paired_name(file)
            && let Some(other) = stays.get(&(stem, !file.song))
        {
            let (to, other) = (file.to.display(), other.display());
            notes.push(tr!(
                // Translators: {to} and {other} are the paths of the recording and its CUE sheet, in either order.
                "{to} stays with {other} to keep the recording and its CUE sheet together.",
                to,
                other
            ));
            continue;
        }
        unwanted.push(Unwanted {
            copy: file.to.clone(),
            original: file.from.clone(),
            mark: file.was,
        });
    }
    unwanted
}

/// Why the copy of a file stays when its copying is undone, if it does, with what to tell of a file
/// by itself. It is the `same` if neither the copy nor what the library has for it has changed.
fn why_copy_stays(file: &Moved, same: bool) -> Option<(Stays, String)> {
    let (from, to) = (file.from.display(), file.to.display());
    if !same {
        let note = tr!("{to} has changed since it was copied, so it stays.", to);
        return Some((Stays::Changed, note));
    }
    let note = match Stat::at(&file.from) {
        Ok(original) if file.was.fits(Mark::from(&original)) => return None,
        Ok(_) => tr!(
            // Translators: {to} is the copy and {from} is the original.
            "{to} stays, as {from} is not the same as it was when it was copied.",
            to,
            from
        ),
        Err(_) => tr!(
            // Translators: {to} is the copy and {from} is the original.
            "{to} stays, as {from} is not there any more.",
            to,
            from
        ),
    };
    Some((Stays::Original, note))
}

/// Why the copy of a disc stays when its copying is undone.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stays {
    /// The copy is not as it was made, or what the library has for it is not.
    Changed,
    /// The disc that it was made of is not as it was.
    Original,
}

/// A disc that is a folder, among the files of a rename that is undone.
#[derive(Debug)]
struct Disc {
    /// Its folder before the rename.
    from: PathBuf,
    /// Its folder since.
    to: PathBuf,
    /// Why its copy stays, if it does.
    kept: Option<Stays>,
}

impl Disc {
    /// The discs of a rename, as its notes have them.
    fn all(record: &Record) -> Vec<Self> {
        let discs = record.discs.iter().map(|disc| Self {
            from: disc.from.clone(),
            to: disc.to.clone(),
            kept: None,
        });
        discs.collect()
    }

    /// The first reason counts: the copy says more than the original.
    fn keep(&mut self, why: Stays) {
        self.kept.get_or_insert(why);
    }

    /// What to tell about a copy that stays.
    fn note(&self) -> Option<String> {
        let (from, to) = (self.from.display(), self.to.display());
        Some(match self.kept? {
            Stays::Changed => tr!(
                "The copy of the disc at {to} has changed since it was made, so all of it stays.",
                to
            ),
            Stays::Original => tr!(
                // Translators: {to} is the copy and {from} is the original.
                "The copy of the disc at {to} stays, as the disc at {from} is not the same as it \
                 was when it was copied.",
                to,
                from
            ),
        })
    }

    /// Why discs cannot go back: something else is where the folder of one was. A disc never goes
    /// into a folder with other things, or it would be one with them. What counts is what the
    /// folder has once the files of this rename have left it, as a song or another disc of the
    /// rename can be there now, or the disc itself, a folder deeper. Folders without files are not
    /// in the way.
    fn in_the_way(discs: &[Self], record: &Record) -> Vec<String> {
        let leaving = record.files.iter();
        let leaving = leaving.filter_map(|file| Stat::itself(&file.to).ok());
        let leaving: HashSet<_> = leaving.map(|found| found.id).collect();
        let taken = discs.iter().filter(|disc| has_more(&disc.from, &leaving));
        let taken = taken.map(|disc| {
            let from = disc.from.display();
            tr!("There is something else at {from} by now.", from)
        });
        taken.collect()
    }
}

/// Whether a folder has anything but folders and the files with these numbers on their drive. One
/// that is not there has nothing, and a file or a link in its place is more.
fn has_more(folder: &Path, leaving: &HashSet<(u64, u64)>) -> bool {
    match fs::symlink_metadata(folder) {
        Err(_) => return false,
        Ok(found) if !found.is_dir() => return true,
        Ok(_) => {}
    }
    let Ok(mut entries) = fs::read_dir(folder) else {
        return true;
    };
    entries.any(|entry| {
        let Ok(entry) = entry else { return true };
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            return has_more(&path, leaving);
        }
        !Stat::itself(&path).is_ok_and(|found| leaving.contains(&found.id))
    })
}

/// A recording and the sheet beside it have the same path up to the extension.
fn paired_name(file: &Moved) -> Option<String> {
    (file.song || is_sheet(file.to.as_os_str())).then(|| key(&file.to.with_extension("")))
}

/// What brings a file back to where it was.
fn reversed(file: &Moved, record: &Record, found: Mark) -> io::Result<File> {
    let rewrite = |before: &Vec<u8>| {
        let now = fs::read(&file.to)?;
        let changed = |after| Rewrite {
            before: now.clone(),
            after,
        };
        if file.mark.fits(found) {
            return Ok(Some(changed(before.clone())));
        }
        // Someone changed the text since. Put back only the names in the current text.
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
        let mut back = lists::Moves::default();
        for moved in &record.files {
            back.add(&moved.to, &moved.from, moved.song);
        }
        let followed = lists::follow(&now, (&file.to, &file.from), there, &back);
        Ok(followed.after.map(changed))
    };
    let rewrite = file
        .sheet
        .as_ref()
        .map_or(Ok(None), rewrite)
        .map_err(|error: io::Error| error)?;
    let base = if file.from.starts_with(&file.base) {
        file.base.clone()
    } else {
        parent(&file.from).to_owned()
    };
    Ok(File {
        from: file.to.clone(),
        to: file.from.clone(),
        base,
        song: file.song,
        sheet: rewrite,
        kept: file.kept(),
    })
}

/// What a rename does, worked out from the drives of the files.
#[derive(Default)]
struct Prepared {
    record: Record,
    fills: Vec<Fill>,
    /// Originals that are deleted at the end, under the names they have until then.
    deletes: Vec<Delete>,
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
    /// A new name in a folder, which is not that of an audio file.
    fn next(&mut self, folder: &Path) -> PathBuf {
        self.count += 1;
        folder.join(own_name(self.random, self.count))
    }
}

impl Prepared {
    /// Work out what to do. With `apart`, no file is on the drive that it goes to.
    fn add(&mut self, work: &Work, apart: bool) -> Result<(), Trouble> {
        let mounts = Mounts::now();
        let mut drives = HashMap::new();
        let mut drive = |folder: &Path| {
            if let Some((drive, _)) = drives.get(folder) {
                return Ok::<_, Trouble>(*drive);
            }
            let found = Drive::of(folder).map_err(|error| Trouble::at(folder, &error))?;
            let mount = Mount::of(&mounts, existing(folder));
            drives.insert(folder.to_owned(), (found, mount));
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
                    // What the new one is like is known once it is written.
                    self.add_delete(&file.from, mark, &file.to, Mark::default());
                }
            }
            if let Some(rewrite) = &file.sheet {
                let now = fs::read(&file.from).map_err(|error| Trouble::at(&file.from, &error))?;
                if now != rewrite.before {
                    return Err(Trouble::changed(&file.from));
                }
            }
            let was = if work.copies {
                // A copy of a link is one of the file that it leads to.
                Stat::at(&file.from).map_or(mark, |found| Mark::from(&found))
            } else {
                mark
            };
            self.record.files.push(Moved {
                from: file.from.clone(),
                to: file.to.clone(),
                base: file.base.clone(),
                song: file.song,
                was,
                sheet: file.sheet.as_ref().map(|rewrite| rewrite.before.clone()),
                ..Moved::with_kept(&file.kept)
            });
        }
        for unwanted in &work.unwanted {
            let copy = &unwanted.copy;
            drive(parent(copy))?;
            let mark = Mark::of(copy).map_err(|error| Trouble::at(copy, &error))?;
            self.add_delete(copy, mark, &unwanted.original, unwanted.mark);
        }
        self.add_folders(work);
        let discs = work.discs.iter().cloned();
        self.record.discs = discs.map(|(from, to)| journal::Disc { from, to }).collect();
        self.record.act = match work {
            Work { undoes: true, .. } => Act::Undo,
            Work { copies: true, .. } => Act::Copy,
            _ => Act::Move,
        };
        self.record.emptied.clone_from(&work.emptied);
        self.record.temps = self.fills.iter().map(|fill| fill.temp.clone()).collect();
        let mounts: HashSet<_> = drives.values().map(|(_, mount)| mount).collect();
        if work.copies {
            let changed = work.files.iter().map(|file| &drives[parent(&file.to)].1);
            let changed = changed.collect();
            self.record.unchanged = mounts.difference(&changed).copied().cloned().collect();
        }
        self.record.mounts = mounts.into_iter().cloned().collect();
        self.check_names()
    }

    /// Check that the notes can have all paths.
    fn check_names(&self) -> Result<(), Trouble> {
        let record = &self.record;
        let files = record.files.iter().flat_map(|file| [&file.from, &file.to]);
        let discs = record.discs.iter().flat_map(|disc| [&disc.from, &disc.to]);
        let mut all = files
            .chain(discs)
            .chain(&record.folders)
            .chain(&record.emptied);
        all.try_for_each(|path| paths::check(path).map_err(|error| Trouble::at(path, &error)))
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
        let (source, size, mark) = if let Some(rewrite) = &file.sheet {
            let text = rewrite.after.clone();
            let mark = Stat::at(&from).map_or(mark, |found| Mark::from(&found));
            let size = text.len() as u64;
            (Source::Text(from, text), size, mark)
        } else if !is_link() {
            (Source::Contents(from), mark.size, mark)
        } else if let Some(target) = Stat::at(&from).ok().filter(|_| copies) {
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
    /// whether it can be deleted. The other file is the one that has its contents.
    fn add_delete(&mut self, path: &Path, mark: Mark, other: &Path, other_mark: Mark) {
        let path = self.park(path, mark);
        self.deletes.push(Delete {
            path,
            mark,
            other: other.to_owned(),
            other_mark,
        });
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
        let written = self.write(journal, control)?;
        self.note(journal, &written)?;
        let make = |renames: &[Rename]| {
            let mut stays = None;
            for rename in renames {
                control.check()?;
                if stays.take() == Some(&rename.from) {
                    continue;
                }
                match rename.make() {
                    Err(error) if rename.can_stay(&error) => stays = Some(&rename.to),
                    made => made.map_err(|error| Trouble::at(rename.blamed(&error), &error))?,
                }
            }
            Ok::<_, Trouble>(())
        };
        if journal.record.stage == Stage::Parking {
            make(journal.record.steps().0)?;
            sync(&journal.record)?;
            let noted = journal.placing();
            noted.map_err(|error| Trouble::at(&journal.path, &error))?;
        }
        make(journal.record.steps().1)?;
        control.check()?;
        check_copies(&journal.record)?;
        sync(&journal.record)?;
        journal
            .commit()
            .map_err(|error| Trouble::at(&journal.path, &error))
    }

    /// Create the folders and write the files.
    fn write(&self, journal: &Journal, control: &Control<'_>) -> Result<Vec<Written>, Trouble> {
        for folder in &journal.record.folders {
            point("write");
            match fs::create_dir(folder) {
                // A folder before it can be the same one to its drive.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && folder.is_dir() => {}
                result => result.map_err(|error| Trouble::at(folder, &error))?,
            }
        }
        fill(&self.fills, control)
    }

    /// Note which files get other names, now that those that were written are known.
    fn note(mut self, journal: &mut Journal, written: &[Written]) -> Result<(), Trouble> {
        let mut marks = HashMap::new();
        for (fill, written) in self.fills.iter().zip(written) {
            if !self.deletes.is_empty() {
                fill.check_original(written)?;
            }
            marks.insert(&fill.temp, written.mark);
        }
        let mut new = HashMap::new();
        for place in &mut self.places {
            if let Some(mark) = marks.get(&place.from) {
                place.mark = Some(*mark);
                new.insert(&place.to, *mark);
            }
        }
        for delete in &mut self.deletes {
            if let Some(mark) = new.get(&delete.other) {
                delete.other_mark = *mark;
            }
        }
        let renames = self
            .parks
            .into_iter()
            .chain(self.places)
            .chain(self.recased);
        let noted = journal.parking(renames.collect(), self.deletes);
        noted.map_err(|error| Trouble::at(&journal.path, &error))
    }
}

/// Before old files are deleted, check that nobody has changed them since they were copied, nor the
/// copies.
fn check_copies(record: &Record) -> Result<(), Trouble> {
    if record.deletes.is_empty() {
        return Ok(());
    }
    let check = |path: &Path, mark: Mark, known: &Path| {
        if has_mark(path, mark).map_err(|error| Trouble::at(known, &error))? {
            Ok(())
        } else {
            Err(Trouble::changed(known))
        }
    };
    let parks = record.steps().0.iter();
    let parks: HashMap<_, _> = parks.map(|park| (&park.to, &park.from)).collect();
    for Delete { path, mark, .. } in &record.deletes {
        check(path, *mark, parks.get(path).copied().unwrap_or(path))?;
    }
    for Delete {
        other, other_mark, ..
    } in &record.deletes
    {
        check(other, *other_mark, other)?;
    }
    Ok(())
}

/// Whether a file has a mark, or the one that it leads to if it is a link.
fn has_mark(path: &Path, mark: Mark) -> io::Result<bool> {
    let target = || Stat::at(path).is_ok_and(|found| mark.fits(Mark::from(&found)));
    Ok(mark.fits(Mark::of(path)?) || target())
}

/// Delete an old file, or put it back if that would lose something: it has changed since it was
/// copied, or the other file with its contents has, or that is not there.
fn delete(old: &Rename, delete: &Delete) -> io::Result<()> {
    let Some(found) = look(&old.to)? else {
        return Ok(());
    };
    let is_kept = has_mark(&delete.other, delete.other_mark).unwrap_or_default();
    if is_kept && delete.mark.fits(Mark::from(&found)) {
        point("delete");
        fs::remove_file(&old.to)
    } else {
        old.put_back().map(drop)
    }
}

/// The old folders of discs whose files stay although they were to be deleted: the other file with
/// the contents of one of them is not there any more, or has changed. That can be so when this goes
/// on after a crash. A disc of which a file is deleted already goes on file by file.
fn kept_whole<'a>(record: &'a Record, parked: &HashMap<&PathBuf, &Rename>) -> Vec<&'a Path> {
    let is_there = |path: &PathBuf| matches!(look(path), Ok(Some(_)));
    let has_other = |delete: &Delete| has_mark(&delete.other, delete.other_mark).unwrap_or(false);
    let kept = record.discs.iter().filter(|disc| {
        let files = record.deletes.iter().filter_map(|delete| {
            let old = parked.get(&delete.path)?;
            old.from.starts_with(&disc.from).then_some((delete, *old))
        });
        let files: Vec<_> = files.collect();
        // One that is put back already is not out of the way any more.
        let mut olds = files.iter().map(|(_, old)| old);
        let whole = olds.all(|old| is_there(&old.to) || is_there(&old.from));
        whole && !files.iter().all(|(delete, _)| has_other(delete))
    });
    kept.map(|disc| disc.from.as_path()).collect()
}

/// Delete old files and empty folders once all files are in their new places.
fn finish(mut journal: Journal) -> Done {
    let mut left = None;
    let record = &journal.record;
    let parked = record.renames.iter().map(|rename| (&rename.to, rename));
    let parked: HashMap<_, _> = parked.collect();
    let kept = kept_whole(record, &parked);
    let is_kept = |path: &Path| kept.iter().any(|disc| path.starts_with(disc));
    for unwanted in &record.deletes {
        let Some(old) = parked.get(&unwanted.path) else {
            continue;
        };
        let deleted = if is_kept(&old.from) {
            old.put_back().map(drop)
        } else {
            delete(old, unwanted)
        };
        if let Err(error) = deleted {
            let folder = parent(&unwanted.path).display();
            left = Some(tr!(
                "{path}: {reason}",
                path = folder,
                reason = access_reason(&error)
            ));
        }
    }
    let removed = |folder: &&PathBuf| {
        point("delete");
        // It can be gone already if this goes on after a crash.
        remove_folder(folder).is_ok() || matches!(look(folder), Ok(None))
    };
    // A disc that stays keeps its folders without files.
    let emptied = record.emptied.iter().filter(|folder| !is_kept(folder));
    let removed = emptied.filter(removed).cloned().collect();
    let record = &mut journal.record;
    record.removed = removed;
    let recased = record.renames.iter().filter(|rename| rename.recases());
    let recased = recased.filter(|rename| !is_spelled(&rename.to).unwrap_or(true));
    let recased: Vec<_> = recased.map(|rename| rename.to.clone()).collect();
    if !recased.is_empty() {
        journal.record = in_real_folders(journal.record);
    }
    Done {
        journal,
        left,
        recased,
    }
}

/// Give the new files the paths that they really have, where a folder did not get other capitals.
fn in_real_folders(mut record: Record) -> Record {
    for file in &mut record.files {
        file.to = paths::spelled(&file.to);
    }
    for disc in &mut record.discs {
        disc.to = paths::spelled(&disc.to);
    }
    record
}

#[cfg(test)]
pub(super) mod tests;
