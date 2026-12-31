//! The library index on a background thread. Jobs run one at a time in the order they were sent,
//! so the window never waits for SQLite or the file system.

use std::{
    cell::Cell,
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use media_organizer::{
    delete::{Deleted, Deletion, Way},
    library::{
        self, Edited, Entry, Event, FileId, Library, LibraryId, Refresh, RenamedFiles, Root,
        RootId, Store,
    },
    player::Closed,
    rename::{Control, Done, Failure, Last, Progress, Recovered, Renames},
    tags::{Custom, Field},
    tr,
};

use crate::ui::{
    editor::LOADER_THREADS,
    rename::{Renamed, Renaming},
};

/// How long no job has come before the index is compacted.
const QUIET: Duration = Duration::from_secs(1);

/// How often news about the writing of files are sent.
const PACE: Duration = Duration::from_millis(50);

type Jobs = Receiver<(Job, Arc<AtomicBool>)>;

/// Work for the index thread.
pub(super) enum Job {
    /// Scan folders of the libraries and read new and changed files.
    Refresh(Refresh),
    /// Forget a library folder and its files. The library has values that are nowhere else for
    /// these of them, as the user knows.
    Remove(RootId, Vec<FileId>),
    /// Forget a library with precisely these folders and their confirmed losses.
    RemoveLibrary(LibraryId, HashSet<RootId>, Vec<FileId>),
    /// Forget those of these files that are unavailable.
    Forget(Vec<FileId>),
    /// Read files again after the editor may have saved them.
    Reread(Vec<Edited>),
    /// Rename files, or undo the last time that this was done.
    Rename(Renaming),
    /// Find these new files, and keep what only the library can have for them.
    Add(RenamedFiles),
    /// Delete files or folders that the user was asked about, once the player has closed those that it
    /// had open.
    Delete(Deletion, Way, Option<Closed>),
}

/// The stored index.
pub(super) struct Index {
    pub(super) libraries: Vec<Library>,
    pub(super) roots: Vec<Root>,
    pub(super) entries: Vec<Entry>,
    /// The custom tags, which decide the columns the entries are shown in.
    pub(super) custom: Custom,
    /// The last rename, if it can be undone, and why an interrupted one is still halfway.
    pub(super) last: Option<Last>,
    pub(super) halfway: Option<String>,
    /// The files of one that was interrupted and is finished now.
    pub(super) renamed: Option<RenamedFiles>,
}

/// News from the index thread.
pub(super) enum Message {
    /// The stored index, sent once at the start.
    Opened(Index),
    /// The index could not be opened. No jobs will run.
    Unavailable(String),
    /// Progress of a refresh or reread.
    Event(Event),
    /// A library folder and its files were forgotten.
    Removed(RootId),
    /// A library folder is still there, as more would be lost with it than the user knows.
    NotRemoved(RootId),
    /// All of these folders were removed together with their library.
    RemovedLibrary(LibraryId, HashSet<RootId>),
    /// New values would be lost. Ask again.
    NotRemovedLibrary(LibraryId),
    /// How far the writing of files has got.
    Writing(Progress),
    /// Files have other names now, which the index is about to follow.
    Following(RenamedFiles),
    /// A rename has ended. The last one that can be undone comes with it.
    Renamed(Renamed, Option<Last>),
    /// A refresh has tried again to put back or finish a rename that was interrupted. This is why it
    /// is still halfway, if it is, and the last one that can be undone.
    Retried(Option<String>, Option<Last>),
    /// How many steps a deletion has done.
    Deleting(usize),
    /// A deletion has ended, and the index has forgotten the files.
    Deleted(Deleted),
    /// A job could not be completed.
    Failed(String),
    /// The current job, or opening the index, has ended.
    Done,
}

/// Start the index thread on the database at `path`, or with the reason why it is not to be used.
///
/// Each job comes with a flag that cancels it. The thread ends when the job sender is dropped.
pub(super) fn spawn(
    path: Result<PathBuf, String>,
    in_use: impl FnOnce() -> Vec<Field> + Send + 'static,
) -> (Sender<(Job, Arc<AtomicBool>)>, Receiver<Message>) {
    let (jobs, inbox) = mpsc::channel();
    let (outbox, messages) = mpsc::channel();
    thread::Builder::new()
        .name("library index".into())
        .spawn(move || run(path, in_use, &inbox, &outbox))
        .expect("index thread starts");
    (jobs, messages)
}

/// Wait for the next job. Compact the index meanwhile if there is time for it.
fn next(jobs: &Jobs, store: &Store) -> Option<(Job, Arc<AtomicBool>)> {
    match jobs.recv_timeout(QUIET) {
        Err(RecvTimeoutError::Timeout) => {
            // Nobody has asked for it, and the index works without. It is tried again after the
            // next job and the next start.
            let _ = store.compact();
            jobs.recv().ok()
        }
        job => job.ok(),
    }
}

fn run(
    path: Result<PathBuf, String>,
    in_use: impl FnOnce() -> Vec<Field>,
    jobs: &Jobs,
    out: &Sender<Message>,
) {
    let opened = path.and_then(|path| {
        let renames = Renames::new(path.parent().unwrap_or(&path));
        let (store, index) = open(&path, in_use, &renames)?;
        Ok((path, store, index, renames))
    });
    let (path, mut store, renames, mut halfway) = match opened {
        Ok((path, store, index, renames)) => {
            let halfway = index.halfway.is_some();
            if out.send(Message::Opened(index)).is_err() {
                return;
            }
            (path, store, renames, halfway)
        }
        Err(error) => {
            let _ = out.send(Message::Unavailable(error));
            let _ = out.send(Message::Done);
            return;
        }
    };
    if out.send(Message::Done).is_err() {
        return;
    }
    let send = |event| out.send(Message::Event(event)).is_ok();
    while let Some((job, stop)) = next(jobs, &store) {
        // The program that had the index open at the start may have let go of it.
        if store.is_read_only()
            && let Ok(again) = Store::open(&path)
        {
            store = again;
        }
        let result = match job {
            Job::Refresh(what) => {
                // The drive that it needs may be back. The files are to be where the index looks for
                // them.
                if halfway {
                    let recovered = Follower::new(&mut store, &renames, out).recover();
                    let still = recovered.err().map(reason);
                    halfway = still.is_some();
                    let _ = out.send(Message::Retried(still, renames.last()));
                }
                library::refresh(&mut store, &what, LOADER_THREADS, &stop, send)
            }
            Job::Remove(root, lost) => store.remove_root(root, &lost).map(|removed| {
                let message = if removed {
                    Message::Removed
                } else {
                    Message::NotRemoved
                };
                let _ = out.send(message(root));
            }),
            Job::RemoveLibrary(id, roots, lost) => {
                store.remove_library(id, &roots, &lost).map(|removed| {
                    let _ = out.send(if removed {
                        Message::RemovedLibrary(id, roots)
                    } else {
                        Message::NotRemovedLibrary(id)
                    });
                })
            }
            Job::Forget(files) => store.forget(&files).map(|files| {
                send(Event::Forgotten(files));
            }),
            Job::Reread(files) => library::reread(&mut store, &files, LOADER_THREADS, &stop, send),
            Job::Rename(what) => {
                let result = Follower::new(&mut store, &renames, out).rename(what, &stop);
                halfway = matches!(result, Renamed::Failed(Failure::Stuck(_)));
                let _ = out.send(Message::Renamed(result, renames.last()));
                Ok(())
            }
            Job::Add(files) => {
                // They are there already, so nothing stops this.
                let stop = AtomicBool::new(false);
                library::follow(&mut store, &files, LOADER_THREADS, &stop, send)
            }
            Job::Delete(what, way, closed) => {
                if let Some(closed) = closed {
                    closed.wait();
                }
                delete(&mut store, what, way, &stop, out)
            }
        };
        if let Err(error) = result
            && out.send(Message::Failed(error.to_string())).is_err()
        {
            return;
        }
        if out.send(Message::Done).is_err() {
            return;
        }
    }
}

/// Delete files and have the index forget them.
fn delete(
    store: &mut Store,
    what: Deletion,
    way: Way,
    stop: &AtomicBool,
    out: &Sender<Message>,
) -> library::Result<()> {
    let mut sent = None::<Instant>;
    let deleted = what.run(way, stop, |done| {
        if sent.is_none_or(|sent| sent.elapsed() >= PACE) {
            sent = Some(Instant::now());
            let _ = out.send(Message::Deleting(done));
        }
    });
    let result = library::forget_deleted(store, &deleted.gone).map(|forgotten| {
        for root in forgotten.roots {
            let _ = out.send(Message::Removed(root));
        }
        if !forgotten.files.is_empty() {
            let _ = out.send(Message::Event(Event::Forgotten(forgotten.files)));
        }
    });
    let _ = out.send(Message::Deleted(deleted));
    result
}

/// Renames files and has the index follow.
struct Follower<'a> {
    store: &'a mut Store,
    renames: &'a Renames,
    out: &'a Sender<Message>,
}

impl<'a> Follower<'a> {
    fn new(store: &'a mut Store, renames: &'a Renames, out: &'a Sender<Message>) -> Self {
        Self {
            store,
            renames,
            out,
        }
    }

    /// Put back or finish a rename that was interrupted, if there is one.
    fn recover(&mut self) -> Result<(), Failure> {
        match self.renames.recover()? {
            Recovered::Nothing | Recovered::PutBack(_) => Ok(()),
            Recovered::Finished(done) => {
                let followed = self.follow(*done);
                followed.map_err(|error| Failure::Stuck(error.to_string()))
            }
        }
    }

    fn rename(&mut self, what: Renaming, stop: &AtomicBool) -> Renamed {
        if matches!(what, Renaming::Abandon) {
            let failed = |error: std::io::Error| Renamed::Failed(Failure::Stuck(error.to_string()));
            let abandoned = self.renames.abandon();
            return abandoned.map_or_else(failed, |()| Renamed::Abandoned);
        }
        // One that was interrupted comes first.
        if let Err(failure) = self.recover() {
            return Renamed::Failed(failure);
        }
        if matches!(what, Renaming::Recover) {
            return Renamed::Recovered;
        }
        let kept = |file: &Path| self.store.kept_at(file).map_err(|error| error.to_string());
        let undone = !matches!(what, Renaming::Do(_));
        let (work, mut notes) = match what {
            // This reads the folders of discs, which can take long on a slow drive.
            Renaming::Do(plan) => match plan.work() {
                Ok(work) => (work, Vec::new()),
                Err(refused) => return Renamed::Refused(refused),
            },
            _ => match self.renames.undo(kept) {
                Ok(undo) => undo,
                Err(reasons) => return Renamed::NotUndone(reasons),
            },
        };
        let sent = Cell::new(None::<Instant>);
        let progress = |progress| {
            if sent.get().is_none_or(|sent| sent.elapsed() >= PACE) {
                sent.set(Some(Instant::now()));
                let _ = self.out.send(Message::Writing(progress));
            }
        };
        let progress = &progress;
        let done = match self.renames.run(&work, &Control { stop, progress }) {
            Ok(done) => done,
            Err(failure) => return Renamed::Failed(failure),
        };
        if let Some(reason) = &done.left {
            notes.push(tr!(
                "Some of the old files could not be deleted: {reason}. The app tries again when it \
                 starts.",
                reason
            ));
        }
        notes.extend(done.recased.iter().map(|folder| {
            let folder = folder.display();
            tr!(
                "The folder {folder} keeps its capitals, as a program uses something in it.",
                folder
            )
        }));
        if let Err(error) = self.follow(done) {
            notes.push(tr!(
                "The library could not take the new names: {error}. It tries again when the app \
                 starts.",
                error
            ));
        }
        Renamed::Done { notes, undone }
    }

    /// Have the index follow files that have other names now.
    fn follow(&mut self, done: Done) -> library::Result<()> {
        let _ = self.out.send(Message::Following(done.renames()));
        let send = |event| self.out.send(Message::Event(event)).is_ok();
        follow(self.store, self.renames, done, send)
    }
}

/// Why a rename is still halfway.
fn reason(failure: Failure) -> String {
    match failure {
        Failure::Stuck(reason) => reason,
        failure => format!("{failure:?}"),
    }
}

/// Have the index follow files that have other names now, and keep these as the last rename.
fn follow(
    store: &mut Store,
    renames: &Renames,
    done: Done,
    send: impl FnMut(Event) -> bool,
) -> library::Result<()> {
    // The files have their names already, so nothing stops this.
    let stop = AtomicBool::new(false);
    library::follow(store, &done.renames(), LOADER_THREADS, &stop, send)?;
    // If the notes cannot be written, the index follows again at the next start.
    let _ = renames.close(done);
    Ok(())
}

fn open(
    path: &Path,
    in_use: impl FnOnce() -> Vec<Field>,
    renames: &Renames,
) -> Result<(Store, Index), String> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let mut store = Store::open_with_tags(path, in_use).map_err(|error| error.to_string())?;
    // The files are to be where the index looks for them.
    let mut finished = None;
    let halfway = match renames.recover() {
        Ok(Recovered::Nothing | Recovered::PutBack(_)) => None,
        Ok(Recovered::Finished(done)) => {
            finished = Some(done.renames());
            let followed = follow(&mut store, renames, *done, |_| true);
            followed.map_err(|error| error.to_string())?;
            None
        }
        Err(failure) => Some(reason(failure)),
    };
    let index = Index {
        libraries: store.libraries().map_err(|error| error.to_string())?,
        roots: store.roots().map_err(|error| error.to_string())?,
        entries: store.entries().map_err(|error| error.to_string())?,
        custom: store.custom_tags().map_err(|error| error.to_string())?,
        last: renames.last(),
        halfway,
        renamed: finished,
    };
    Ok((store, index))
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, time::Instant};

    use media_organizer::tags::{self, Field};

    use super::*;

    #[test]
    fn an_index_that_another_copy_may_have_is_not_opened() {
        let reason = "nobody knows".to_owned();
        let (jobs, messages) = spawn(Err(reason.clone()), || unreachable!());
        assert!(matches!(messages.recv(), Ok(Message::Unavailable(error)) if error == reason));
        assert!(matches!(messages.recv(), Ok(Message::Done)));
        assert!(messages.recv().is_err());
        drop(jobs);
    }

    #[test]
    fn the_index_gets_smaller_after_a_folder_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let (music, index) = (dir.path().join("Music"), dir.path().join("Index"));
        fs::create_dir(&music).unwrap();
        let file = music.join("a.flac");
        let tone = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
        fs::copy(tone, &file).unwrap();
        let comment = vec!["Long ".repeat(1 << 20)];
        tags::write(
            &file,
            &BTreeMap::from([(Field::Comment, comment)]),
            &Custom::default(),
        )
        .unwrap();
        let size = || -> u64 {
            let files = fs::read_dir(&index).unwrap();
            files
                .map(|file| file.unwrap().metadata().unwrap().len())
                .sum()
        };

        let (jobs, messages) = spawn(Ok(index.join("library.sqlite3")), Vec::new);
        let finish = |job: Option<Job>| {
            if let Some(job) = job {
                jobs.send((job, Arc::default())).unwrap();
            }
            loop {
                match messages.recv().unwrap() {
                    Message::Failed(error) | Message::Unavailable(error) => panic!("{error}"),
                    Message::Done => return,
                    _ => {}
                }
            }
        };
        finish(None);
        let mut store = Store::open(&index.join("library.sqlite3")).unwrap();
        let library = store.libraries().unwrap()[0].id;
        let root = store.add_root(library, &music).unwrap().id;
        drop(store);
        finish(Some(Job::Refresh(Refresh::default())));
        assert!(size() > 5 << 20);
        finish(Some(Job::Remove(root, Vec::new())));
        let start = Instant::now();
        while size() > 1 << 20 {
            assert!(start.elapsed() < Duration::from_secs(20), "{}", size());
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// A backup can have the index open when the app starts.
    #[cfg(windows)]
    #[test]
    fn an_index_that_another_program_keeps_is_written_later() {
        use windows::Win32::Storage::FileSystem::{FILE_SHARE_NONE, FILE_SHARE_READ};

        use crate::testing::keep;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let mut store = Store::open(&path).unwrap();
        let library = store.libraries().unwrap()[0].id;
        let root = store.add_root(library, &dir.path().join("Music"));
        let root = root.unwrap().id;
        drop(store);

        for share in [FILE_SHARE_NONE, FILE_SHARE_READ] {
            let kept = keep(&path, share);
            let done = thread::spawn(move || {
                thread::sleep(Duration::from_millis(300));
                drop(kept);
            });
            assert!(!Store::open(&path).unwrap().is_read_only());
            done.join().unwrap();
        }

        let kept = keep(&path, FILE_SHARE_READ);
        let (jobs, messages) = spawn(Ok(path.clone()), Vec::new);
        assert!(matches!(messages.recv(), Ok(Message::Opened(_))));
        assert!(matches!(messages.recv(), Ok(Message::Done)));
        drop(kept);
        let job = Job::Remove(root, Vec::new());
        jobs.send((job, Arc::default())).unwrap();
        assert!(matches!(messages.recv(), Ok(Message::Removed(_))));
        let roots = Store::open(&path).unwrap().roots().unwrap();
        assert_eq!(roots.len(), 0);
    }
}
