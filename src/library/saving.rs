//! Saving the edits of files, together with what only the library can keep of them.
//!
//! Only owned jobs cross to the threads that write them.

mod new_list;

use std::{
    collections::{BTreeMap, HashMap},
    mem,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
};

use super::{Content, Edited, Entry, FileId, Info, Presence, Stamp, Store, store::SongChanges};
use crate::{
    delete::Away,
    folder::{FileEdits, Opened, Records, SongPlan, Unavailable},
    grid::{Grid, RecordId},
    subtracks::{Beside, KeptSong, KeptSongs, Late, SheetChange},
    tags::{
        self, Custom, Fields, KeptChanges, Metadata,
        save::{Change, Ready},
    },
    tr, tr_mark, translation,
};

pub use new_list::{Left, SavedList, save_new_list};

/// What became of a [`Job`].
#[derive(Debug)]
pub struct Outcome {
    /// The record of the file.
    pub record: RecordId,
    /// The new tags of the file, if it was written, or if another program has changed them since
    /// they were read.
    pub tags: Option<Metadata>,
    /// What the library keeps now, or why the edits were not saved.
    pub result: Result<KeptChanges, String>,
    /// Why the file itself could not be read again, if so.
    pub unavailable: Option<Unavailable>,
    /// What became of the songs in it, if any had edits.
    pub songs: Option<SavedSongs>,
}

/// What became of the edits of the songs in a file. They can be saved without the file, or the file
/// without them, if a sheet beside it lists them.
#[derive(Debug)]
pub struct SavedSongs {
    /// The sheet that is beside the file now.
    pub sheet: Option<Beside>,
    /// What other lists in the tags of the file lack if that was not saved.
    pub late: Late,
    /// What the library keeps for them now, or why the edits were not saved.
    pub result: Result<Vec<KeptSong>, String>,
}

impl Outcome {
    /// Show it in the grid that has the edits, and return whether all of them were saved.
    pub fn settle(self, grid: &mut Grid) -> bool {
        let Self {
            record,
            tags,
            result,
            unavailable,
            songs,
        } = self;
        let saved = result.is_ok();
        // The first record of a file can be a song within it, which has a result of its own.
        let is_file = grid.update_source(|records: &mut Records| {
            records.saved(record, tags, result);
            if let Some(why) = unavailable {
                records.unavailable(record, why);
            }
            !records.is_song(record)
        });
        if saved && is_file.unwrap_or_default() {
            grid.mark_saved(record);
        }
        let Some(songs) = songs else {
            return saved;
        };
        let songs_saved = songs.result.is_ok();
        let songs = grid.update_source(|records: &mut Records| {
            records.saved_songs(record, (songs.sheet, songs.late), songs.result);
            records.songs_beside(record)
        });
        for song in songs.into_iter().flatten().filter(|_| songs_saved) {
            grid.mark_saved(song);
        }
        saved && songs_saved
    }
}

impl Info {
    /// Read a recording again for pending edits, with the same check as during a save.
    ///
    /// # Errors
    ///
    /// Returns why the file is unavailable or appears to be another recording.
    pub fn reread_for_edits(&self, path: &Path, custom: &Custom) -> Result<Metadata, Unavailable> {
        let now = tags::read(path, custom).map_err(|_| Unavailable::at(path))?;
        self.sounds_like(&(&now).into())
            .then_some(now)
            .ok_or(Unavailable::Replaced)
    }
}

/// The edits of one file.
#[derive(Debug)]
pub struct Job {
    record: RecordId,
    path: PathBuf,
    /// The file as it was read.
    read: Info,
    /// Whether the user has edited the file or a song in it. The settings can change others as well.
    edited: bool,
    /// What changes in the file, if anything does, or why the edits cannot be saved.
    change: Result<Option<Change>, String>,
    /// The file in the library, if that has it.
    library: Option<Edited>,
    /// What the library is to keep for the file.
    kept: KeptChanges,
    /// What changes for the songs in it, if any has edits.
    songs: Option<SongJob>,
}

#[derive(Debug)]
struct SongJob {
    /// What is saved, or why nothing can be.
    plan: Result<SongPlan, String>,
    /// The sheet beside the file as it was read.
    sheet: Option<Beside>,
}

impl Job {
    /// What a save of the edits in a grid of [`Records`] does, as of their last review: first to
    /// the files with edits, then to the others that it changes. `files` has what each file is in
    /// the library, if that has it.
    ///
    /// # Panics
    ///
    /// Panics if there is not one of `files` for each file.
    #[must_use]
    pub fn pending(grid: &Grid, files: &[Option<FileId>]) -> Vec<Self> {
        let Some(records) = grid.source::<Records>() else {
            return Vec::new();
        };
        let edits = records.file_edits(grid.changes());
        let mut others = records.others();
        others.retain(|record| !edits.contains_key(record));
        let others = others.into_iter();
        let others = others.map(|record| (record, FileEdits::default()));
        let jobs = edits.into_iter().chain(others);
        let jobs = jobs.map(|(record, edits)| {
            let file = files[records.place(record)];
            Self::of_all(records, record, &edits, file)
        });
        jobs.collect()
    }

    /// Save the edits of a file that was read, which is `file` in the library, if that has it.
    ///
    /// # Panics
    ///
    /// Panics if the record is not loaded.
    #[must_use]
    pub fn new(records: &Records, record: RecordId, edits: &Fields, file: Option<FileId>) -> Self {
        let edits = FileEdits {
            tags: edits.clone(),
            ..FileEdits::default()
        };
        Self::of_all(records, record, &edits, file)
    }

    /// The same with edits of the songs and pictures in the file. `record` is the first of the file.
    ///
    /// # Panics
    ///
    /// Panics if the record is not loaded.
    #[must_use]
    pub fn of_all(
        records: &Records,
        record: RecordId,
        edits: &FileEdits,
        file: Option<FileId>,
    ) -> Self {
        let data = records.metadata(record).expect("editable record");
        let path = records.path(record);
        let mut kept = KeptChanges::new();
        let planned = records.plan_all(record, edits);
        let change = planned.file.transpose().map(|plan| {
            plan.and_then(|mut plan| {
                kept = mem::take(&mut plan.library);
                plan.writes().then(|| Change::new(data, plan))
            })
        });
        Self {
            record,
            read: data.into(),
            edited: !edits.is_empty(),
            change,
            library: file.map(|file| Edited {
                file,
                path: path.clone(),
                versions: records.versions(record).to_vec(),
            }),
            kept,
            songs: planned.songs.map(|plan| SongJob {
                plan,
                sheet: records.sheet(record).cloned(),
            }),
            path,
        }
    }

    /// What it writes into the file, if it does.
    fn writes(&self) -> Option<&Change> {
        self.change.as_ref().ok()?.as_ref()
    }

    /// The songs that are listed in the tags of the file, and so saved together with it.
    fn songs_in_tags(&self) -> Option<&SongPlan> {
        let plan = self.songs.as_ref()?.plan.as_ref().ok()?;
        plan.in_tags.then_some(plan)
    }

    /// Whether a sheet beside the file lists its songs, and a list in its tags changes with that.
    fn has_both(&self) -> bool {
        let plan = self
            .songs
            .as_ref()
            .and_then(|songs| songs.plan.as_ref().ok());
        plan.is_some_and(|plan| !plan.in_tags && plan.changes_others())
    }

    /// Whether the sheet beside the file changes, or what the library has for the songs in it.
    fn changes_songs(&self) -> bool {
        let songs = self.songs.as_ref();
        let plan = songs.and_then(|songs| songs.plan.as_ref().ok());
        plan.is_some_and(|plan| plan.sheet.is_some() || plan.kept.changes())
    }

    /// Refuse to save edits of songs if what lists them, or the whole file, is not what it was when
    /// it was read. Writing the sheet beside the file, or only what the library has, would not
    /// notice that about the file, nor writing the file that about the sheet.
    fn outdated(&self, custom: &Custom) -> Option<Outcome> {
        let songs = self.songs.as_ref()?;
        let plan = songs.plan.as_ref().ok()?;
        let now = match tags::read(&self.path, custom) {
            Ok(now) => now,
            Err(error) => {
                let mut outcome = self.refused(&error.describe(custom));
                outcome.unavailable = Some(Unavailable::at(&self.path));
                return Some(outcome);
            }
        };
        if !self.read.sounds_like(&(&now).into()) {
            let mut outcome = self.refused(&tags::Error::Replaced.describe(custom));
            outcome.unavailable = Some(Unavailable::Replaced);
            return Some(outcome);
        }
        if !plan.needs_tags() {
            return None;
        }
        let sheet = match Beside::read(&self.path) {
            Ok(sheet) => sheet,
            Err(error) => return Some(self.refused(&error.reason())),
        };
        if text_of(sheet.as_ref()) != text_of(songs.sheet.as_ref()) {
            let mut outcome = self.refused(translation::find(SHEET_CHANGED));
            // The songs are the ones in there now.
            if let Some(songs) = &mut outcome.songs {
                songs.sheet = sheet;
            }
            return Some(outcome);
        }
        // The sheet is not to change without the other list.
        let is_late = self.writes().is_none() || self.has_both();
        if is_late && !now.tags.same(&self.read.tags) {
            let mut outcome = self.refused(translation::find(CHANGED));
            outcome.tags = Some(now);
            return Some(outcome);
        }
        None
    }

    /// Say why the file was not saved, with its tags if another program has changed them, and with what
    /// is wrong if it cannot be read as the same recording any more.
    fn explain(
        &self,
        failure: Failure,
        custom: &Custom,
    ) -> (String, Option<Metadata>, Option<Unavailable>) {
        let error = match failure {
            Failure::Tags(error) => error,
            Failure::Other(reason) => return (reason, None, None),
        };
        let again = || self.read.reread_for_edits(&self.path, custom);
        if error.is_outdated() {
            return match again() {
                Ok(now) if matches!(error, tags::Error::PicturesChanged) => {
                    (error.describe(custom), Some(now), None)
                }
                Ok(now) => (translation::find(CHANGED).to_owned(), Some(now), None),
                Err(why @ Unavailable::Replaced) => {
                    (tags::Error::Replaced.describe(custom), None, Some(why))
                }
                Err(why) => (error.describe(custom), None, Some(why)),
            };
        }
        // Refusing a write to a file that can still be read is a different problem.
        let is_access = matches!(
            error,
            tags::Error::Io(_)
                | tags::Error::Unsettled(_)
                | tags::Error::NotWritable
                | tags::Error::Unreadable(_)
        );
        let why = is_access.then(again).and_then(Result::err);
        (error.describe(custom), None, why)
    }

    /// Say that nothing of it was saved, and why.
    fn refused(&self, reason: &str) -> Outcome {
        Outcome {
            record: self.record,
            tags: None,
            result: Err(reason.to_owned()),
            unavailable: None,
            songs: self.songs.as_ref().map(|songs| SavedSongs {
                sheet: songs.sheet.clone(),
                late: Late::default(),
                result: Err(reason.to_owned()),
            }),
        }
    }
}

/// How many files are written at once. On a network share, most of a save is waiting for the server,
/// and more files than this hardly make it faster.
const AT_ONCE: usize = 4;

/// From how many bytes on a file is written alone. There is a copy of it until then, and several of
/// large videos could fill the drive.
const LARGE: u64 = 256 << 20;

/// The rows that point to each file, in the order of the first ones.
fn by_file(jobs: &[Job]) -> Vec<Vec<&Job>> {
    let mut files = Vec::<Vec<&Job>>::new();
    let mut known = HashMap::new();
    for job in jobs {
        let place = job.writes().map(|change| {
            let place = known.entry(change.file_id());
            *place.or_insert(files.len())
        });
        match place.and_then(|place| files.get_mut(place)) {
            Some(rows) => rows.push(job),
            None => files.push(vec![job]),
        }
    }
    files
}

/// Pass each file to `work`, up to [`AT_ONCE`] at the same time and a large one alone, until it
/// returns false. What it sends goes to `deliver` in this thread, until that returns false.
fn at_once<File: Sync, Done: Send>(
    files: &[File],
    is_large: impl Fn(&File) -> bool + Sync,
    work: impl Fn(&File, &SyncSender<Done>) -> bool + Sync,
    mut deliver: impl FnMut(Done) -> bool,
) {
    let next = AtomicUsize::new(0);
    let turns = RwLock::new(());
    // The limit keeps the work from getting far ahead of what the user sees of it.
    let (sender, receiver) = mpsc::sync_channel(AT_ONCE);
    let run = |sender: &SyncSender<Done>| {
        while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
            let (_shared, _alone);
            if is_large(file) {
                _alone = turns.write().unwrap_or_else(PoisonError::into_inner);
            } else {
                _shared = turns.read().unwrap_or_else(PoisonError::into_inner);
            }
            if !work(file, sender) {
                break;
            }
        }
    };
    thread::scope(|scope| {
        for _ in 0..files.len().min(AT_ONCE) {
            let sender = sender.clone();
            scope.spawn(move || run(&sender));
        }
        drop(sender);
        for done in receiver {
            if !deliver(done) {
                break;
            }
        }
    });
}

/// Why the edits of a file were not saved.
enum Failure {
    Tags(tags::Error),
    Other(String),
}

impl From<tags::Error> for Failure {
    fn from(error: tags::Error) -> Self {
        Self::Tags(error)
    }
}

fn sheet_error(error: &tags::Error, custom: &Custom) -> String {
    tr!("CUE sheet: {error}", error = error.describe(custom))
}

/// Why a file was not saved whose new tags can be seen now.
const CHANGED: &str = tr_mark!(
    "Another program has changed this file. Try again to save your changes on \
     top of that"
);

/// The same for the CUE sheet beside a file.
const SHEET_CHANGED: &str = tr_mark!(
    "Another program has changed the CUE sheet beside this file. Try again \
     to save your changes on top of that"
);

/// How much of a file has been copied, in percent. A small one takes no time that is worth telling.
const fn percent(copied: u64, size: u64) -> u64 {
    if size < LARGE {
        return 0;
    }
    // The other streams that a file can have on Windows are not part of its size.
    if copied >= size {
        100
    } else {
        copied * 100 / size
    }
}

/// Writes files, and opens the library database once the first file needs it.
pub struct Saver {
    database: PathBuf,
    store: Mutex<Option<Store>>,
    copied: Arc<AtomicU64>,
    /// What a test does to a file of which the copy is ready, before it takes the place of the file.
    #[cfg(test)]
    pub(super) once_ready: Option<fn(&Path)>,
}

impl Saver {
    /// Keep what does not fit into the files in the library `database`.
    #[must_use]
    pub fn new(database: PathBuf) -> Self {
        Self {
            database,
            store: Mutex::new(None),
            copied: Arc::default(),
            #[cfg(test)]
            once_ready: None,
        }
    }

    /// Where it says how much of a large file has been copied, in percent. It is 0 while there is
    /// no such file.
    #[must_use]
    pub fn copied(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.copied)
    }

    /// Write the files until `stop` is set or `deliver` returns false, several at once. Those with
    /// edits come first. Every file that is written until then is delivered, if `deliver` takes it.
    /// One that is not done when `stop` is set stays as it was.
    ///
    /// # Panics
    ///
    /// Panics if a thread that writes files does, once the others have ended.
    pub fn write(
        &self,
        jobs: &[Job],
        custom: &Custom,
        stop: &AtomicBool,
        deliver: impl FnMut(Outcome) -> bool,
    ) {
        let files = by_file(jobs);
        let is_large = |rows: &Vec<&Job>| {
            let size = rows.iter().filter_map(|job| job.writes()).map(Change::size);
            size.max() >= Some(LARGE)
        };
        let write = |rows: &Vec<&Job>, outcomes: &SyncSender<Outcome>| {
            self.write_file(rows, custom, stop, |outcome| outcomes.send(outcome).is_ok())
        };
        at_once(&files, is_large, write, deliver);
    }

    /// Write the file of these rows. Returns false once no more files are to be written.
    fn write_file(
        &self,
        rows: &[&Job],
        custom: &Custom,
        stop: &AtomicBool,
        deliver: impl Fn(Outcome) -> bool,
    ) -> bool {
        let edited = rows.iter().filter(|job| job.edited).count();
        let mut written = None;
        for job in rows {
            // The other rows of a file that is written still have to get its new tags.
            if written.is_none() && stop.load(Ordering::Relaxed) {
                return false;
            }
            let outcome = if job.edited && edited > 1 {
                job.refused(tr!(
                    "Multiple edited rows point to this file. Edit only one"
                ))
            } else if !job.edited && (edited > 0 || written.is_some()) {
                // The file is up to the row with the edit, or another one has written it.
                Outcome {
                    record: job.record,
                    tags: written.clone(),
                    result: Ok(KeptChanges::new()),
                    unavailable: None,
                    songs: None,
                }
            } else {
                let outcome = self.write_job(job, custom, stop);
                self.copied.store(0, Ordering::Relaxed);
                let Some(outcome) = outcome else {
                    return false;
                };
                outcome
            };
            if rows.len() > 1 && written.is_none() {
                written.clone_from(&outcome.tags);
            }
            if !deliver(outcome) {
                return false;
            }
        }
        true
    }

    /// Write the file together with what only the library can keep. Neither changes unless both can, so
    /// that the edits can be tried again as they were.
    ///
    /// What is in a sheet beside the file goes first, as the file is still the one that the library
    /// knows by then. If that changes a list in the tags as well, the copy of the file is ready before, as
    /// making it is what can go wrong. Returns nothing if `stop` was set before the copy was done, unless
    /// the sheet has its edits by then.
    pub(super) fn write_job(
        &self,
        job: &Job,
        custom: &Custom,
        stop: &AtomicBool,
    ) -> Option<Outcome> {
        if let Some(refused) = job.outdated(custom) {
            return Some(refused);
        }
        let ready = match job.has_both().then(|| self.prepare(job, stop)) {
            Some(Err(Failure::Tags(tags::Error::Stopped))) => return None,
            Some(Err(failure)) => {
                let (reason, tags, unavailable) = job.explain(failure, custom);
                return Some(Outcome {
                    tags,
                    unavailable,
                    ..job.refused(&reason)
                });
            }
            ready => ready.and_then(Result::ok),
        };
        let beside = job.songs.as_ref().filter(|_| job.songs_in_tags().is_none());
        let songs = beside.map(|songs| self.write_sheet(job, songs, custom));
        if job.has_both()
            && let Some(Err(reason)) = songs.as_ref().map(|songs| &songs.result)
        {
            // The list in the tags stays as it is with the one that counts.
            return Some(Outcome {
                record: job.record,
                tags: None,
                result: Err(reason.clone()),
                unavailable: None,
                songs,
            });
        }
        let mut tags = None;
        let ready = ready.map_or_else(|| self.prepare(job, stop), Ok);
        let result = ready.and_then(|ready| self.save(job, ready, &mut tags));
        let is_kept = |songs: &SavedSongs| songs.result.is_err() || job.changes_songs();
        if let Err(Failure::Tags(tags::Error::Stopped)) = result
            && !songs.as_ref().is_some_and(is_kept)
        {
            return None;
        }
        let mut unavailable = None;
        let result = result.map_err(|failure| {
            // Then the tags can have changed, or change later.
            let unsettled = matches!(failure, Failure::Tags(tags::Error::Unsettled(_)));
            let (reason, now, why) = job.explain(failure, custom);
            tags = now.or_else(|| tags.take());
            unavailable = why;
            if !job.has_both() || unsettled {
                return reason;
            }
            tr!(
                "The subtracks are saved, but the tags of the file could not be changed: {reason}",
                reason
            )
        });
        let songs = songs.or_else(|| {
            let kept = &job.songs_in_tags()?.kept;
            Some(SavedSongs {
                sheet: job.songs.as_ref()?.sheet.clone(),
                late: Late::default(),
                result: result.clone().map(|_| kept.after.clone()),
            })
        });
        Some(Outcome {
            record: job.record,
            tags,
            unavailable,
            result,
            songs,
        })
    }

    /// Save the edits of songs that a sheet beside their file lists, or say why they cannot be.
    fn write_sheet(&self, job: &Job, songs: &SongJob, custom: &Custom) -> SavedSongs {
        let mut sheet = songs.sheet.clone();
        let result = songs.plan.as_ref().map_err(String::clone).and_then(|plan| {
            let result = self.save_sheet(job, plan, sheet.as_ref());
            // It has another stamp now, or another program has changed it.
            if let Ok(now) = Beside::read(&job.path) {
                sheet = now;
            } else if let (Ok(()), Some(new)) = (&result, &plan.sheet) {
                sheet = new.text().map(Beside::planned);
            }
            match result {
                Ok(()) => Ok(plan.kept.after.clone()),
                Err(Failure::Tags(error)) if error.is_outdated() => {
                    Err(translation::find(SHEET_CHANGED).to_owned())
                }
                Err(Failure::Tags(error)) => Err(sheet_error(&error, custom)),
                Err(Failure::Other(error)) => Err(error),
            }
        });
        let late = songs.plan.as_ref().map(|plan| plan.late.clone());
        SavedSongs {
            sheet,
            late: late.unwrap_or_default(),
            result,
        }
    }

    fn save_sheet(
        &self,
        job: &Job,
        plan: &SongPlan,
        known: Option<&Beside>,
    ) -> Result<(), Failure> {
        if let Some(new) = &plan.sheet {
            let songs = (new, text_of(known).unwrap_or_default());
            return self.change_sheet(&job.path, songs, Away::Trash, (&job.library, &plan.kept));
        }
        // What only the library has is for the songs that are in the sheet now.
        let now = Beside::read(&job.path).map_err(|error| Failure::Other(error.reason()))?;
        if text_of(known) != text_of(now.as_ref()) {
            return Err(tags::Error::TagsChanged.into());
        }
        let nothing = KeptChanges::new();
        let replace = None::<fn() -> Result<(), tags::Error>>;
        let library = job.library.as_ref();
        self.keep_and(library, (&nothing, Some(&plan.kept)), replace)
    }

    /// Change the sheet beside a recording, if it still has the text that is `known`, together with
    /// what the library has for the songs in it. One that is not to be there any more is put `away`.
    fn change_sheet(
        &self,
        path: &Path,
        (change, known): (&SheetChange, &str),
        away: Away,
        (library, songs): (&Option<Edited>, &KeptSongs),
    ) -> Result<(), Failure> {
        let nothing = KeptChanges::new();
        let (library, kept) = (library.as_ref(), (&nothing, Some(songs)));
        match change {
            SheetChange::Rewrite(text) => {
                let ready = Beside::rewrite(path, known, text)?;
                self.keep_and(library, kept, Some(|| ready.replace().map(drop)))
            }
            SheetChange::Create(text) => {
                let ready = Beside::create(path, text).map_err(tags::Error::from)?;
                self.keep_and(library, kept, Some(|| Ok(ready.place()?)))
            }
            SheetChange::PutAway => {
                let put = || Beside::put_away(path, known, away);
                self.keep_and(library, kept, Some(put))
            }
        }
    }

    /// Make the copy of the file that has its new tags, if they change.
    fn prepare(&self, job: &Job, stop: &AtomicBool) -> Result<Option<Ready>, Failure> {
        let prepare = |change: &Change| {
            let copying = |copied| {
                let percent = percent(copied, change.size());
                self.copied.store(percent, Ordering::Relaxed);
                !stop.load(Ordering::Relaxed)
            };
            std::panic::catch_unwind(|| change.prepare(&job.path, &copying))
                .map_err(|_| Failure::Other(tr!("Metadata writer panicked").to_owned()))
                .and_then(|ready| ready.map_err(Failure::Tags))
        };
        let change = job.change.as_ref();
        let change = change
            .map_err(|error| Failure::Other(error.clone()))?
            .as_ref();
        change.map(prepare).transpose()
    }

    /// Put the copy in the place of the file. `tags` gets the new ones once it is there.
    fn save(
        &self,
        job: &Job,
        ready: Option<Ready>,
        tags: &mut Option<Metadata>,
    ) -> Result<KeptChanges, Failure> {
        #[cfg(test)]
        if let Some(once_ready) = self.once_ready {
            once_ready(&job.path);
        }
        let replace = ready.map(|ready: Ready| {
            || {
                *tags = Some(ready.save()?);
                Ok(())
            }
        });
        let songs = job.songs_in_tags().map(|plan| &plan.kept);
        self.keep_and(job.library.as_ref(), (&job.kept, songs), replace)?;
        Ok(job.kept.clone())
    }

    /// Keep values in the library for a file and for the songs in it, if any has edits, together
    /// with what replaces the file or the sheet that has the others.
    fn keep_and(
        &self,
        file: Option<&Edited>,
        (kept, songs): (&KeptChanges, Option<&KeptSongs>),
        replace: Option<impl FnOnce() -> Result<(), tags::Error>>,
    ) -> Result<(), Failure> {
        let changes = !kept.is_empty() || songs.is_some_and(KeptSongs::changes);
        let Some(file) = file.filter(|_| changes) else {
            return Ok(replace.map_or(Ok(()), |replace| replace())?);
        };
        // Preparing the copies can run in parallel. Keep the lock across both transactions
        // and replacement so the workers take turns with the library as before.
        let mut store = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let store = match &mut *store {
            Some(store) if !store.is_read_only() => store,
            slot => slot.insert(Store::open(&self.database).map_err(|error| not_kept(&error))?),
        };
        if let Some(replace) = replace {
            return save_together(store, file, (kept, songs), replace);
        }
        let songs = songs.map(|songs| from_to(&songs.before, &songs.after));
        store
            .stage_after(file, kept, &KeptChanges::new(), songs)
            .and_then(super::Staged::commit)
            .map_err(|error| not_kept(&error))
    }
}

const fn from_to<'a>(before: &'a [KeptSong], after: &'a [KeptSong]) -> SongChanges<'a> {
    SongChanges { before, after }
}

fn text_of(sheet: Option<&Beside>) -> Option<&str> {
    sheet?.text.as_deref()
}

/// Save the values that the file cannot hold and replace the file.
fn save_together(
    store: &mut Store,
    file: &Edited,
    (kept, songs): (&KeptChanges, Option<&KeptSongs>),
    replace: impl FnOnce() -> Result<(), tags::Error>,
) -> Result<(), Failure> {
    // A value must reach its destination before it leaves its source, in either direction.
    // The file can have its old tags until replacement. A refresh reads those or the new
    // ones and does not change the separate values of the library.
    let (incoming, outgoing): (KeptChanges, _) = kept
        .clone()
        .into_iter()
        .partition(|(_, value)| value.is_some());
    let added = songs.map(|songs| from_to(&songs.before, &songs.during));
    let done = songs.map(|songs| from_to(&songs.during, &songs.after));
    let back = songs.map(|songs| from_to(&songs.during, &songs.before));
    let takes = !incoming.is_empty() || songs.is_some_and(|songs| songs.before != songs.during);
    let undo = if takes {
        store
            .take_values(file, &incoming, added)
            .map_err(|error| not_kept(&error))?
    } else {
        KeptChanges::new()
    };
    let failure = match store.stage_after(file, &outgoing, &incoming, done) {
        Ok(staged) => match replace() {
            Ok(()) => return staged.commit().map_err(|error| not_kept(&error)),
            // The file can have its new tags by now, or get them later. So the library is left as
            // it would be after a crash, with the values for both.
            Err(error @ tags::Error::Unsettled(_)) => return Err(Failure::Tags(error)),
            Err(error) => Failure::Tags(error),
        },
        Err(error) => not_kept(&error),
    };
    // Dropping the transaction canceled the removals. Undo just the incoming values.
    if takes {
        store
            .stage_after(file, &undo, &incoming, back)
            .and_then(super::Staged::commit)
            .map_err(|error| {
                Failure::Other(tr!(
                    "The file was not saved and the library could not restore its previous \
                     values: {error}",
                    error
                ))
            })?;
    }
    Err(failure)
}

/// Save values in a file without an editor, by the same rules, or in the list of songs if `entry` is
/// one within a file. `edited` says where the file is and which versions it has had so far. Returns
/// both as they are afterwards, with the entry of the whole file. No list of its songs moves or goes,
/// as nothing says so before.
///
/// # Errors
///
/// Returns a sentence that says why nothing was saved.
///
/// # Panics
///
/// Panics if the file is read and there is no record of it, which cannot be.
pub fn save_in_file(
    database: PathBuf,
    entry: &Entry,
    edited: Edited,
    edits: &Fields,
    custom: &Custom,
) -> Result<(Entry, Edited), String> {
    let custom = &custom.leaving_lists();
    let record = RecordId(0);
    let song = entry.within.as_ref().map(|within| within.song.clone());
    let (mut entry, read) = current(&database, entry, &edited, custom)?;
    let Edited {
        file,
        path,
        versions,
    } = edited;
    let indexed = entry.is_indexed();
    let sheet = match Beside::read(&path) {
        // A song needs it, and the rest of the file can do with what is known.
        Err(_) if song.is_none() => entry.content.info().and_then(|info| info.sheet.clone()),
        sheet => sheet.map_err(|error| error.reason())?.map(Box::new),
    };
    let opened = Opened {
        file: song.is_none(),
        songs: song.into_iter().collect(),
        expanded: false,
    };
    let mut records = Records::new(PathBuf::new(), vec![path.clone()], custom.clone())
        .with_library(vec![indexed.then(|| entry.kept.clone())])
        .with_versions(vec![versions])
        .with_songs(vec![opened]);
    records.set_sheet(record, sheet.map(|sheet| *sheet));
    records.set(record, Ok(read));
    let edits = BTreeMap::from([(record, edits.clone())]);
    let edits = records.by_file(edits).remove(&record).unwrap_or_default();
    let job = Job::of_all(&records, record, &edits, indexed.then_some(file));
    let mut outcome = None;
    Saver::new(database).write(&[job], custom, &AtomicBool::new(false), |saved| {
        outcome = Some(saved);
        true
    });
    let Outcome {
        tags,
        result,
        songs,
        ..
    } = outcome.expect("nothing stops the only job");
    let changes = result.clone()?;
    records.saved(record, tags, result);
    entry.kept.apply(changes);
    if let Some(songs) = songs {
        entry.kept.set_songs(songs.result.clone()?);
        records.saved_songs(record, (songs.sheet, songs.late), songs.result);
    }
    let data = records.metadata(record).expect("the file was read");
    let entry = as_saved(entry, data, records.sheet(record).cloned(), &path);
    let versions = records.versions(record).to_vec();
    let edited = Edited {
        file,
        path,
        versions,
    };
    Ok((entry, edited))
}

/// Read a file again, and what the library has for it by now. `entry` can be a song within it.
fn current(
    database: &Path,
    entry: &Entry,
    edited: &Edited,
    custom: &Custom,
) -> Result<(Entry, Metadata), String> {
    let read = tags::read(&edited.path, custom).map_err(|error| error.describe(custom))?;
    let mut entry = Entry::clone(&Rc::new(entry.clone()).file());
    if !is_still(&entry, &read) {
        return Err(tr!("Another file is in its place now. Refresh, and try again").into());
    }
    if entry.is_indexed() {
        // A song in the file can have got a value since.
        let known = Store::open(database).and_then(|store| store.kept(&[edited.file]));
        let known = known.map_err(|error| error.to_string())?.pop();
        entry.kept = known.map_or(entry.kept, |(_, kept)| kept);
    }
    Ok((entry, read))
}

/// The entry of a file with what a save has made of it.
fn as_saved(entry: Entry, data: &Metadata, sheet: Option<Beside>, path: &Path) -> Entry {
    let mut info = Info::from(data);
    info.sheet = sheet.map(Box::new);
    Entry {
        content: Content::Readable(Arc::new(info)),
        stamp: entry.stamp.and_then(|_| Stamp::of(path).ok()),
        presence: Presence::Found,
        ..entry
    }
}

/// Whether the file that was read is the known one, rather than another one in its place. Many
/// programs replace a file to change its tags, and others write to it, so one with the same sound is.
fn is_still(entry: &Entry, read: &Metadata) -> bool {
    let now = Stamp::of_version(&read.version);
    match (&entry.content, entry.stamp) {
        (_, Some(known)) if now.as_ref().is_ok_and(|now| now.continues(&known)) => true,
        (Content::Readable(info), _) => info.sounds_like(&read.into()),
        // There is no sound to compare.
        (_, Some(known)) => now.is_ok_and(|now| now.is_same_file(&known)),
        (content, None) => *content == Content::Unread,
    }
}

fn not_kept(error: &super::Error) -> Failure {
    let error = tr!(
        "The library cannot keep what does not fit into the file: {error}",
        error
    );
    Failure::Other(error)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        num::NonZeroUsize,
        path::Path,
        sync::Condvar,
        time::{Duration, SystemTime},
    };

    use crate::{
        library::{Refresh, RootId, refresh},
        tags::{
            Field::{Artist, Favorite, Rating, Title, TrackNumber, TrackTotal},
            Kept, Use,
        },
    };

    use super::*;

    /// The song at a path, as a list of files outside the library has it, and its file.
    fn listed(path: &Path, custom: &Custom) -> (Entry, Edited) {
        let entry = Entry {
            id: FileId(0),
            root: RootId(-1),
            path: path.into(),
            stamp: None,
            content: Content::Readable(Arc::new((&tags::read(path, custom).unwrap()).into())),
            kept: Kept::default(),
            presence: Presence::Found,
            within: None,
        };
        let file = Edited {
            file: entry.id,
            path: path.into(),
            versions: Vec::new(),
        };
        (entry, file)
    }

    fn in_file(entry: &Entry, field: tags::Field, custom: &Custom) -> String {
        let info = entry.content.info().unwrap();
        info.in_file(custom).values(field).concat()
    }

    /// Without an editor, a file gets its edits in the same way.
    #[test]
    fn a_file_is_saved_without_an_editor() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let path = dir.path().join("a.flac");
        fs::copy(fixtures.join("tone.flac"), &path).unwrap();
        let custom = Custom::default();
        let save = |(entry, file): &(Entry, Edited), edits: &[(tags::Field, &str)]| {
            let edits = edits.iter().map(|(field, value)| {
                let values = Some(*value).filter(|value| !value.is_empty());
                (*field, values.map(str::to_owned).into_iter().collect())
            });
            save_in_file(
                PathBuf::new(),
                entry,
                file.clone(),
                &edits.collect(),
                &custom,
            )
        };
        let song = listed(&path, &custom);
        let song = save(&song, &[(Rating, "3.5"), (Favorite, "1")]).unwrap();
        assert_eq!(in_file(&song.0, Rating, &custom), "3.5");
        assert_eq!(in_file(&song.0, Favorite, &custom), "1");
        let song = save(&song, &[(Favorite, "")]).unwrap();
        assert_eq!(in_file(&song.0, Rating, &custom), "3.5");
        assert_eq!(in_file(&song.0, Favorite, &custom), "");
        assert!(save(&song, &[(Rating, "6")]).is_err());
        fs::write(&path, b"not audio").unwrap();
        assert!(save(&song, &[(Rating, "2")]).is_err());
    }

    /// A song that is still played can have left its place to another one, which is not to get its
    /// rating. The same song from another program is no other one.
    #[test]
    fn another_song_in_the_place_of_a_file_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let [path, other] = ["a.wav", "b.wav"].map(|name| dir.path().join(name));
        fs::copy(fixtures.join("tone.wav"), &path).unwrap();
        let custom = Custom::default();
        let edits = Fields::from([(Rating, vec!["4".to_owned()])]);
        let save = |(entry, file): &(Entry, Edited)| {
            save_in_file(PathBuf::new(), entry, file.clone(), &edits, &custom)
        };
        let unlisted = listed(&path, &custom);
        let mut indexed = unlisted.clone();
        indexed.0.stamp = Stamp::of(&path).ok();

        // Another program writes a new file with other tags in place of this one.
        fs::copy(&path, &other).unwrap();
        let title = Fields::from([(Title, vec!["New".to_owned()])]);
        tags::write(&other, &title, &custom).unwrap();
        fs::rename(&other, &path).unwrap();
        for song in [&unlisted, &indexed] {
            let (saved, _) = save(song).unwrap();
            assert_eq!(in_file(&saved, Title, &custom), "New");
            assert_eq!(in_file(&saved, Rating, &custom), "4");
        }

        let bytes = another_song();
        // It can take the place of the file, or be written into it as `cp` does.
        let before = fs::read(&path).unwrap();
        for replace in [
            |from, to| fs::rename(from, to),
            |from, to| fs::write(to, fs::read(from)?),
        ] as [fn(&Path, &Path) -> std::io::Result<()>; 2]
        {
            fs::write(&path, &before).unwrap();
            fs::write(&other, &bytes).unwrap();
            indexed.0.stamp = Stamp::of(&path).ok();
            replace(&other, &path).unwrap();
            for song in [&unlisted, &indexed] {
                assert!(save(song).unwrap_err().contains("Another file"));
            }
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    /// The library keeps what no field takes, also in several saves before it has read the file
    /// again.
    #[test]
    fn the_library_keeps_a_value_after_another_save() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let music = dir.path().join("Music");
        fs::create_dir(&music).unwrap();
        let path = music.join("a.flac");
        fs::copy(fixtures.join("tone.flac"), &path).unwrap();
        let database = dir.path().join("library.db");
        let mut store = Store::open(&database).unwrap();
        store
            .add_root(crate::library::LibraryId(1), &music)
            .unwrap();
        let (threads, stop) = (NonZeroUsize::MIN, AtomicBool::new(false));
        refresh(&mut store, &Refresh::default(), threads, &stop, |_| true).unwrap();
        let entry = store.entries().unwrap().remove(0);
        // Without this, the number of a file that was replaced could go to a later one.
        let _first = fs::File::open(&path).unwrap();
        let file = Edited {
            file: entry.id,
            path,
            versions: vec![entry.stamp.unwrap().into()],
        };
        let mut custom = Custom::default();
        let keys = custom.keys(Rating).cloned();
        let keys = keys.map(|key| key.with(Use::Read)).collect();
        custom.choose(Rating, Some(keys));

        let mut song = (entry, file);
        let mut save = |field, value: &[&str]| {
            let values = value.iter().map(|&value| value.to_owned()).collect();
            let edits = Fields::from([(field, values)]);
            let saved = save_in_file(database.clone(), &song.0, song.1.clone(), &edits, &custom);
            song = saved.unwrap();
            assert_eq!(
                store.kept(&[song.0.id]).unwrap(),
                [(song.0.id, song.0.kept.clone())]
            );
            song.0.values(field, &custom).concat()
        };
        assert_eq!(save(Favorite, &["1"]), "1");
        assert_eq!(save(Rating, &["4"]), "4");
        assert_eq!(save(Favorite, &[]), "");
        assert_eq!(save(Rating, &["2.5"]), "2.5");
        assert_eq!(save(Rating, &[]), "");
        assert_ne!(song.0.stamp.unwrap().inode, song.1.versions[0].file_id.1);
    }

    /// The sound of `tone.wav` twice, without its tags.
    fn another_song() -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.wav");
        let mut bytes = fs::read(path).unwrap();
        let data = bytes.windows(4).position(|part| part == b"data").unwrap();
        let size = u32::from_le_bytes(bytes[data + 4..data + 8].try_into().unwrap());
        let sound = bytes[data + 8..][..size as usize].to_vec();
        bytes.truncate(data + 8);
        bytes.extend(sound.repeat(2));
        bytes[data + 4..data + 8].copy_from_slice(&(size * 2).to_le_bytes());
        let riff = u32::try_from(bytes.len() - 8).unwrap();
        bytes[4..8].copy_from_slice(&riff.to_le_bytes());
        bytes
    }

    /// Another program saves a file while it is open in the tag editor. Its changes show, and the
    /// edits go on top of them with the next save. They do not go into another song.
    #[test]
    fn edits_survive_the_save_of_another_program() {
        let dir = tempfile::tempdir().unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let path = dir.path().join("a.wav");
        fs::copy(fixtures.join("tone.wav"), &path).unwrap();
        let custom = Custom::default();
        let text = |text: &str| vec![text.to_owned()];
        let mut records = Records::new(PathBuf::new(), vec![path.clone()], custom.clone());
        let record = RecordId(0);
        records.set(record, tags::read(&path, &custom));
        let mut save = |title: &str| {
            let edits = Fields::from([(Title, text(title))]);
            let job = Job::new(&records, record, &edits, None);
            let saver = Saver::new(PathBuf::new());
            let outcome = saver.write_job(&job, &custom, &AtomicBool::new(false));
            let outcome = outcome.unwrap();
            let result = outcome.result.clone().map(|_| ());
            records.saved(record, outcome.tags, outcome.result);
            let shown = records.metadata(record).unwrap().fields.clone();
            (result, shown)
        };
        let in_file = || tags::read(&path, &custom).unwrap().fields;

        let others = Fields::from([(Artist, text("Other")), (Title, text("Other title"))]);
        tags::write(&path, &others, &custom).unwrap();
        let (result, shown) = save("Edited");
        assert_eq!(result, Err(CHANGED.to_owned()));
        assert_eq!(shown[&Artist], ["Other"]);
        assert_eq!(in_file(), shown);
        let (result, shown) = save("Edited");
        assert_eq!(result, Ok(()));
        assert_eq!(
            (&shown[&Artist], &shown[&Title]),
            (&text("Other"), &text("Edited"))
        );
        assert_eq!(in_file(), shown);

        let another = another_song();
        fs::write(&path, &another).unwrap();
        for _ in 0..2 {
            let (result, still) = save("Too late");
            assert_eq!(result.unwrap_err(), tags::Error::Replaced.to_string());
            assert_eq!(still, shown);
        }
        assert_eq!(fs::read(&path).unwrap(), another);
    }

    /// The other row of a file that is written has its new tags. Nothing is written once the user
    /// has stopped the save.
    #[test]
    fn the_rows_of_one_file_are_written_once() {
        let dir = tempfile::tempdir().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
        let [path, alias] = ["a.mp3", "alias.mp3"].map(|name| dir.path().join(name));
        let mut bytes = fs::read(fixture).unwrap();
        bytes[3] = 3;
        let restore = || fs::write(&path, &bytes).unwrap();
        restore();
        crate::testing::symlink(&path, &alias).unwrap();
        let custom = Custom::default();
        let jobs = |titles: [Option<&str>; 2]| {
            let rows = [&path, &alias].into_iter().zip(titles).zip(0..);
            let jobs = rows.map(|((path, title), record)| {
                let data = tags::read(path, &custom).unwrap();
                let edits = title.map(|title| (Title, vec![title.to_owned()]));
                let edits = edits.into_iter().collect();
                let plan = tags::plan(&data, &edits, None).unwrap();
                Job {
                    record: RecordId(record),
                    path: path.clone(),
                    read: (&data).into(),
                    edited: !edits.is_empty(),
                    change: Ok(Some(Change::new(&data, plan))),
                    library: None,
                    kept: KeptChanges::new(),
                    songs: None,
                }
            });
            jobs.collect::<Vec<_>>()
        };
        let run = |jobs: &[Job], stop: bool| {
            let mut outcomes = Vec::new();
            Saver::new(PathBuf::new()).write(jobs, &custom, &AtomicBool::new(stop), |outcome| {
                outcomes.push(outcome);
                true
            });
            outcomes
        };
        let title = |outcome: &Outcome| {
            assert!(outcome.result.is_ok());
            let fields = &outcome.tags.as_ref().unwrap().fields;
            fields.get(&Title).map(|title| title.join("; "))
        };

        let both = jobs([None; 2]);
        assert!(run(&both, true).is_empty());
        // The user can also stop the save during the copy.
        let saver = Saver::new(PathBuf::new());
        let stopped = saver.write_job(&both[0], &custom, &AtomicBool::new(true));
        assert!(stopped.is_none());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let outcomes = run(&both, false);
        assert_eq!(outcomes.iter().map(title).collect::<Vec<_>>(), [None, None]);
        let written = tags::read(&path, &custom).unwrap();
        assert!(outcomes.iter().all(|outcome| {
            let tags = outcome.tags.as_ref().unwrap();
            tags.version.file_id == written.version.file_id
        }));
        restore();
        let outcomes = run(&jobs([Some("New"), None]), false);
        let new = || Some("New".to_owned());
        assert_eq!(
            outcomes.iter().map(title).collect::<Vec<_>>(),
            [new(), new()]
        );
        restore();
        let outcomes = run(&jobs([Some("New"), Some("Other")]), false);
        assert!(outcomes.iter().all(|outcome| outcome.result.is_err()));

        // If the user stops the save during the file, both rows still get its new tags.
        restore();
        let stop = AtomicBool::new(false);
        let mut titles = Vec::new();
        let both = jobs([Some("New"), None]);
        Saver::new(PathBuf::new()).write(&both, &custom, &stop, |outcome| {
            stop.store(true, Ordering::Relaxed);
            titles.push(title(&outcome));
            true
        });
        assert_eq!(titles, [new(), new()]);
    }

    #[test]
    fn only_the_copy_of_a_large_file_says_how_far_it_is() {
        for (copied, size, shown) in [
            (LARGE / 2, LARGE - 1, 0),
            (0, LARGE, 0),
            (LARGE / 2, LARGE, 50),
            (LARGE - 1, LARGE, 99),
            (LARGE + 5, LARGE, 100),
        ] {
            assert_eq!(percent(copied, size), shown);
        }
    }

    #[test]
    fn four_files_are_written_at_once_and_a_large_one_alone() {
        let mut files = [false; 20];
        files[7] = true;
        files[8] = true;
        let running = Mutex::new(Vec::new());
        let work = |&large: &bool, done: &SyncSender<bool>| {
            let mut now = running.lock().unwrap();
            now.push(large);
            assert!(now.len() <= AT_ONCE);
            assert!(now.len() == 1 || !now.contains(&true), "{now:?}");
            drop(now);
            // Others get the time to start if they can.
            thread::sleep(Duration::from_millis(5));
            let mut now = running.lock().unwrap();
            let place = now.iter().position(|other| *other == large).unwrap();
            now.remove(place);
            done.send(large).is_ok()
        };
        let mut delivered = 0;
        at_once(
            &files,
            |large| *large,
            work,
            |_| {
                delivered += 1;
                true
            },
        );
        assert_eq!(delivered, files.len());

        // All four have to be there before the first one ends.
        let (started, changed) = (Mutex::new(0), Condvar::new());
        let work = |_: &bool, done: &SyncSender<bool>| {
            let mut count = started.lock().unwrap();
            *count += 1;
            changed.notify_all();
            let missing = |count: &mut usize| *count < AT_ONCE;
            let limit = Duration::from_secs(20);
            let (count, _) = changed.wait_timeout_while(count, limit, missing).unwrap();
            done.send(*count == AT_ONCE).is_ok()
        };
        at_once(
            &files[..AT_ONCE],
            |_| false,
            work,
            |together| {
                assert!(together);
                true
            },
        );
    }

    /// All of them get their own values, in the file and in the library, and each is delivered once.
    /// One that fails does not keep the others from it.
    #[test]
    fn several_files_are_saved_at_once() {
        const FILES: u32 = 24;
        const GONE: u32 = 5;
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        fs::create_dir(&music).unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let custom = Custom::default();
        let text = |text: String| vec![text];
        for file in 0..FILES {
            let path = music.join(format!("{file:02}.mp3"));
            fs::copy(fixtures.join("tone.mp3"), &path).unwrap();
            let total = text((file + 30).to_string());
            let numbers = Fields::from([(TrackNumber, text("1".into())), (TrackTotal, total)]);
            tags::write(&path, &numbers, &custom).unwrap();
        }
        let database = dir.path().join("library.sqlite3");
        let mut store = Store::open(&database).unwrap();
        let library = store.libraries().unwrap()[0].id;
        store.add_root(library, &music).unwrap();
        let (threads, stop) = (NonZeroUsize::MIN, AtomicBool::new(false));
        refresh(&mut store, &Refresh::default(), threads, &stop, |_| true).unwrap();
        let mut entries = store.entries().unwrap();
        entries.sort_by(|a, b| a.path.cmp(&b.path));

        // A total without its number is one for the library.
        let jobs = |title: &str| {
            let jobs = entries.iter().zip(0..).map(|(entry, record)| {
                let path = music.join(&entry.path);
                let data = tags::read(&path, &custom).unwrap();
                let title = text(format!("{title} {record}"));
                let edits = Fields::from([(TrackNumber, Vec::new()), (Title, title)]);
                let kept = store.kept(&[entry.id]).unwrap().remove(0).1;
                let mut plan = tags::plan(&data, &edits, Some(&kept)).unwrap();
                let file = Edited {
                    file: entry.id,
                    path: path.clone(),
                    versions: vec![data.version],
                };
                Job {
                    record: RecordId(record),
                    path,
                    read: (&data).into(),
                    edited: true,
                    library: Some(file),
                    kept: mem::take(&mut plan.library),
                    songs: None,
                    change: Ok(Some(Change::new(&data, plan))),
                }
            });
            jobs.collect::<Vec<_>>()
        };
        let title = |file: u32| {
            let path = music.join(format!("{file:02}.mp3"));
            let fields = tags::read(&path, &custom).unwrap().fields;
            fields.get(&Title).map(|title| title.concat())
        };
        let saver = Saver::new(database.clone());

        let first = jobs("First");
        let gone = music.join(format!("{GONE:02}.mp3"));
        let held = dir.path().join("held.mp3");
        fs::rename(&gone, &held).unwrap();
        let mut outcomes = Vec::new();
        saver.write(&first, &custom, &stop, |outcome| {
            outcomes.push(outcome);
            true
        });
        fs::rename(&held, &gone).unwrap();
        outcomes.sort_by_key(|outcome| outcome.record);
        assert_eq!(outcomes.len(), first.len());
        for (outcome, file) in outcomes.iter().zip(0..) {
            assert_eq!(outcome.record, RecordId(file));
            assert_eq!(outcome.result.is_err(), file == GONE, "{outcome:?}");
            assert_eq!(outcome.tags.is_none(), file == GONE);
            let (_, kept) = &store.kept(&[entries[file as usize].id]).unwrap()[0];
            let total = kept.values(TrackTotal, &[""; 0]).map(<[_]>::concat);
            if file == GONE {
                assert_eq!(total, None);
            } else {
                assert_eq!(total, Some((file + 30).to_string()));
                assert_eq!(title(file), Some(format!("First {file}")));
            }
        }

        // The user can stop the save. No file is written then without being delivered.
        let mut delivered = Vec::new();
        saver.write(&jobs("Second"), &custom, &stop, |outcome| {
            stop.store(true, Ordering::Relaxed);
            assert!(outcome.result.is_ok(), "{outcome:?}");
            delivered.push(outcome.record.0);
            true
        });
        assert!(delivered.len() < FILES as usize, "{delivered:?}");
        for file in 0..FILES {
            let new = title(file) == Some(format!("Second {file}"));
            assert_eq!(new, delivered.contains(&file), "{file}");
        }
    }

    /// Stop the writer without running destructors or closing the database. A refresh on the
    /// next start must find a title that was moved out of the only tag that had it.
    #[test]
    fn a_title_survives_an_interrupted_save() {
        use crate::tags::{Format, Location, Rules};
        use std::{env, process};
        const CHILD: &str = "MEDIA_ORGANIZER_TEST_INTERRUPTED_SAVE";
        let custom = Custom::default();
        let scan = |store: &mut Store| {
            let stop = AtomicBool::new(false);
            refresh(store, &Refresh::default(), NonZeroUsize::MIN, &stop, |_| {
                true
            })
            .unwrap();
            store.entries().unwrap().remove(0)
        };
        if let Some(dir) = env::var_os(CHILD) {
            let dir = Path::new(&dir);
            let mut store = Store::open(&dir.join("library.db")).unwrap();
            let music = dir.join("Music");
            store
                .add_root(crate::library::LibraryId(1), &music)
                .unwrap();
            let entry = scan(&mut store);
            let path = music.join(&entry.path);
            let mut rules = Rules::default();
            rules.choose(Format::Mp3, Location::Id3, Use::Take);
            let mut take = custom;
            take.set_rules(rules);
            let data = tags::read(&path, &take).unwrap();
            let file = Edited {
                file: entry.id,
                path: path.clone(),
                versions: vec![data.version],
            };
            let mut plan = tags::plan(&data, &Fields::new(), Some(&entry.kept)).unwrap();
            let kept = mem::take(&mut plan.library);
            assert_eq!(kept[&Title].as_ref().unwrap().values, ["Here"]);
            let ready = Change::new(&data, plan).prepare(&path, &|_| true).unwrap();
            let _ = save_together(&mut store, &file, (&kept, None), || {
                if !dir.join("before").exists() {
                    ready.save().unwrap();
                }
                process::exit(42);
            });
            panic!("did not reach replacement");
        }
        for before in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let music = dir.path().join("Music");
            fs::create_dir(&music).unwrap();
            let path = music.join("a.mp3");
            let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
            fs::copy(fixtures.join("tone.mp3"), &path).unwrap();
            let fields = Fields::from([(Title, vec!["Here".to_owned()])]);
            tags::write(&path, &fields, &custom).unwrap();
            let mut child = process::Command::new(env::current_exe().unwrap());
            child
                .arg("a_title_survives_an_interrupted_save")
                .arg("--nocapture")
                .env(CHILD, dir.path());
            if before {
                fs::write(dir.path().join("before"), []).unwrap();
            }
            assert_eq!(child.status().unwrap().code(), Some(42));
            let read = tags::read(&path, &custom).unwrap();
            assert_eq!(read.fields.contains_key(&Title), before);
            let mut store = Store::open(&dir.path().join("library.db")).unwrap();
            assert_eq!(scan(&mut store).values(Title, &custom), ["Here"]);
        }
    }

    #[test]
    fn refusing_a_replacement_restores_just_what_the_library_had() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        fs::create_dir(&music).unwrap();
        let path = music.join("a.mp3");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        fs::copy(fixtures.join("tone.mp3"), &path).unwrap();
        let database = dir.path().join("library.db");
        let mut store = Store::open(&database).unwrap();
        store
            .add_root(crate::library::LibraryId(1), &music)
            .unwrap();
        let mut other = Store::open(&database).unwrap();
        let stop = AtomicBool::new(false);
        let scan = |store: &mut Store| {
            let what = Refresh {
                reread: true,
                ..Refresh::default()
            };
            refresh(store, &what, NonZeroUsize::MIN, &stop, |_| true).unwrap();
            store.entries().unwrap().remove(0)
        };
        let entry = scan(&mut store);
        let file = Edited {
            file: entry.id,
            path,
            versions: vec![entry.stamp.unwrap().into()],
        };
        let value = |text: &str| {
            Some(tags::KeptValue {
                values: vec![text.to_owned()],
                in_file: Vec::new(),
            })
        };
        let old = KeptChanges::from([(Artist, value("Previous")), (Title, value("Going out"))]);
        store.stage_kept(&file, &old).unwrap().commit().unwrap();
        let before = scan(&mut other).kept;
        let changes = KeptChanges::from([
            (Artist, value("New")),
            (TrackTotal, value("12")),
            (Title, None),
        ]);
        let result = save_together(&mut store, &file, (&changes, None), || {
            // Another connection sees the incoming values and still has the outgoing title.
            let during = other.kept(&[file.file]).unwrap().remove(0).1;
            assert_eq!(during.get(Artist), value("New").as_ref());
            assert_eq!(during.get(TrackTotal), value("12").as_ref());
            assert_eq!(during.get(Title), value("Going out").as_ref());
            Err(tags::Error::NotWritable)
        });
        assert!(matches!(
            result,
            Err(Failure::Tags(tags::Error::NotWritable))
        ));
        assert_eq!(scan(&mut other).kept, before);

        // A refresh in the gap between commits keeps both copies. A later change must
        // neither be overwritten by a rollback nor let the file lose a value.
        let incoming = KeptChanges::from([(TrackTotal, value("12"))]);
        let undo = store.take_values(&file, &incoming, None);
        let undo = undo.unwrap();
        assert_eq!(scan(&mut other).kept.get(TrackTotal), value("12").as_ref());
        let next = KeptChanges::from([(TrackTotal, value("14"))]);
        other.stage_kept(&file, &next).unwrap().commit().unwrap();
        let restored = store.stage_after(&file, &undo, &incoming, None);
        assert!(restored.is_err());
        assert_eq!(scan(&mut other).kept.get(TrackTotal), value("14").as_ref());
    }

    /// An MP3 file cannot hold a total without its number, so the library takes it when the number
    /// is cleared. Should the save fail, the total has to be where it was, as a second try would
    /// not find it anywhere else.
    #[test]
    fn a_save_changes_the_file_and_the_library_or_neither() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        fs::create_dir(&music).unwrap();
        let path = music.join("a.mp3");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        fs::copy(fixtures.join("tone.mp3"), &path).unwrap();
        let custom = Custom::default();
        let text = |text: &str| vec![text.to_owned()];
        let numbers = Fields::from([(TrackNumber, text("3")), (TrackTotal, text("12"))]);
        tags::write(&path, &numbers, &custom).unwrap();

        let database = dir.path().join("library.sqlite3");
        let mut store = Store::open(&database).unwrap();
        let library = store.libraries().unwrap()[0].id;
        let index = |store: &mut Store| {
            let root = store.add_root(library, &music).unwrap().id;
            let stop = AtomicBool::new(false);
            let threads = NonZeroUsize::MIN;
            refresh(store, &Refresh::default(), threads, &stop, |_| true).unwrap();
            (root, store.entries().unwrap()[0].id)
        };
        let (root, file) = index(&mut store);
        let job = |file| {
            let data = tags::read(&path, &custom).unwrap();
            let file = Edited {
                file,
                path: path.clone(),
                versions: vec![data.version],
            };
            let edits = Fields::from([(TrackNumber, Vec::new()), (Title, text("New"))]);
            let plan = tags::plan(&data, &edits, Some(&Kept::default())).unwrap();
            Job {
                record: RecordId(0),
                path: path.clone(),
                read: (&data).into(),
                edited: true,
                library: Some(file),
                kept: plan.library.clone(),
                songs: None,
                change: Ok(Some(Change::new(&data, plan))),
            }
        };
        let save = |job: &Job| {
            let saver = Saver::new(database.clone());
            let outcome = saver.write_job(job, &custom, &AtomicBool::new(false));
            outcome.unwrap()
        };
        let original = fs::read(&path).unwrap();
        let refused = |job: &Job, reason: &str| {
            let outcome = save(job);
            // The new tags come along if they could be others than those that were read.
            assert_eq!(outcome.tags.is_some(), reason == CHANGED);
            let error = outcome.result.unwrap_err();
            assert!(error.contains(reason), "{error}");
            assert_eq!(fs::read(&path).unwrap(), original);
        };

        // The library cannot write.
        let database = rusqlite::Connection::open(&database).unwrap();
        let full = "CREATE TRIGGER full BEFORE INSERT ON kept
                    BEGIN SELECT RAISE(ABORT, 'disk full'); END";
        database.execute_batch(full).unwrap();
        refused(&job(file), "disk full");
        database.execute_batch("DROP TRIGGER full").unwrap();
        // Something else writes the file, before the editor reads it or after that.
        let late = job(file);
        let held = music.join("held");
        fs::rename(&path, &held).unwrap();
        fs::copy(&held, &path).unwrap();
        // A copy has the time of the file on Windows.
        let copy = fs::File::options().write(true).open(&path).unwrap();
        copy.set_modified(SystemTime::UNIX_EPOCH).unwrap();
        // Windows does not replace a file that is open.
        drop(copy);
        refused(&late, CHANGED);
        refused(&job(file), "does not know the file");
        assert_eq!(store.kept(&[file]).unwrap(), [(file, Kept::default())]);
        // The file has been removed from the library.
        store.remove_root(root, &[]).unwrap();
        refused(&job(file), "does not know the file");

        let (_, file) = index(&mut store);
        let outcome = save(&job(file));
        assert_eq!(outcome.result.unwrap().len(), 1);
        let written = tags::read(&path, &custom).unwrap().fields;
        assert_eq!(outcome.tags.unwrap().fields, written);
        assert_eq!(written[&Title], ["New"]);
        assert!(!written.contains_key(&TrackNumber) && !written.contains_key(&TrackTotal));
        let (_, kept) = &store.kept(&[file]).unwrap()[0];
        assert_eq!(kept.values(TrackTotal, &[""; 0]), Some(&text("12")[..]));
    }
}
