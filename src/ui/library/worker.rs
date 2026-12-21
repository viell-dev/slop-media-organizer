//! The library index on a background thread. Jobs run one at a time in the order they were sent,
//! so the window never waits for SQLite or the file system.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

use slop_media_organizer::{
    library::{
        self, Edited, Entry, Event, FileId, Library, LibraryId, Refresh, Root, RootId, Store,
    },
    tags::{Custom, Field},
};

use super::super::editor::LOADER_THREADS;

/// How long no job has come before the index is compacted.
const QUIET: Duration = Duration::from_secs(1);

type Jobs = Receiver<(Job, Arc<AtomicBool>)>;

/// Work for the index thread.
pub(super) enum Job {
    /// Scan folders of the libraries and read new and changed files.
    Refresh(Refresh),
    /// Add a folder to a library, then refresh it.
    Add(LibraryId, PathBuf),
    /// Forget a library folder and its files. The library has values that are nowhere else for
    /// these of them, as the user knows.
    Remove(RootId, Vec<FileId>),
    /// Forget those of these files that are missing.
    Forget(Vec<FileId>),
    /// Read files again after the editor may have saved them.
    Reread(Vec<Edited>),
}

/// News from the index thread.
pub(super) enum Message {
    /// The stored index, sent once at the start.
    Opened {
        libraries: Vec<Library>,
        roots: Vec<Root>,
        entries: Vec<Entry>,
        /// The custom tags, which decide the columns the entries are shown in.
        custom: Custom,
    },
    /// The index could not be opened. No jobs will run.
    Unavailable(String),
    /// Progress of a refresh or reread.
    Event(Event),
    /// A library folder was added. Its refresh follows.
    Added(Root),
    /// A library folder and its files were forgotten.
    Removed(RootId),
    /// A library folder is still there, as more would be lost with it than the user knows.
    NotRemoved(RootId),
    /// A job could not be completed.
    Failed { adding: bool, error: String },
    /// The current job, or opening the index, has ended.
    Done,
}

/// Start the index thread on the database at `path`.
///
/// Each job comes with a flag that cancels it. The thread ends when the job sender is dropped.
pub(super) fn spawn(
    path: PathBuf,
    in_use: Vec<Field>,
) -> (Sender<(Job, Arc<AtomicBool>)>, Receiver<Message>) {
    let (jobs, inbox) = mpsc::channel();
    let (outbox, messages) = mpsc::channel();
    thread::Builder::new()
        .name("library index".into())
        .spawn(move || run(&path, &in_use, &inbox, &outbox))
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

fn run(path: &Path, in_use: &[Field], jobs: &Jobs, out: &Sender<Message>) {
    let mut store = match open(path, in_use) {
        Ok((store, libraries, roots, entries, custom)) => {
            let opened = Message::Opened {
                libraries,
                roots,
                entries,
                custom,
            };
            if out.send(opened).is_err() {
                return;
            }
            store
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
        let adding = matches!(job, Job::Add(..));
        let result = match job {
            Job::Refresh(what) => library::refresh(&mut store, &what, LOADER_THREADS, &stop, send),
            Job::Add(library, path) => store.add_root(library, &path).and_then(|root| {
                let what = Refresh {
                    folders: Some(vec![(root.id, PathBuf::new())]),
                    ..Refresh::default()
                };
                if out.send(Message::Added(root)).is_err() {
                    return Ok(());
                }
                library::refresh(&mut store, &what, LOADER_THREADS, &stop, send)
            }),
            Job::Remove(root, lost) => store.remove_root(root, &lost).map(|removed| {
                let message = if removed {
                    Message::Removed
                } else {
                    Message::NotRemoved
                };
                let _ = out.send(message(root));
            }),
            Job::Forget(files) => store.forget(&files).map(|files| {
                send(Event::Forgotten(files));
            }),
            Job::Reread(files) => library::reread(&mut store, &files, LOADER_THREADS, &stop, send),
        };
        if let Err(error) = result {
            let error = error.to_string();
            if out.send(Message::Failed { adding, error }).is_err() {
                return;
            }
        }
        if out.send(Message::Done).is_err() {
            return;
        }
    }
}

type Opened = (Store, Vec<Library>, Vec<Root>, Vec<Entry>, Custom);

fn open(path: &Path, in_use: &[Field]) -> Result<Opened, String> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let mut store = Store::open(path).map_err(|error| error.to_string())?;
    store
        .initialize_visibility(in_use)
        .map_err(|error| error.to_string())?;
    let libraries = store.libraries().map_err(|error| error.to_string())?;
    let roots = store.roots().map_err(|error| error.to_string())?;
    let entries = store.entries().map_err(|error| error.to_string())?;
    let custom = store.custom_tags().map_err(|error| error.to_string())?;
    Ok((store, libraries, roots, entries, custom))
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, time::Instant};

    use slop_media_organizer::tags::{self, Field};

    use super::*;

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

        let (jobs, messages) = spawn(index.join("library.sqlite3"), Vec::new());
        let mut library = None;
        let mut root = None;
        let mut finish = |job: Option<Job>| {
            if let Some(job) = job {
                jobs.send((job, Arc::default())).unwrap();
            }
            loop {
                match messages.recv().unwrap() {
                    Message::Opened { libraries, .. } => library = Some(libraries[0].id),
                    Message::Added(added) => root = Some(added.id),
                    Message::Failed { error, .. } | Message::Unavailable(error) => {
                        panic!("{error}")
                    }
                    Message::Done => return (library, root),
                    Message::Event(_) | Message::Removed(_) | Message::NotRemoved(_) => {}
                }
            }
        };
        let (library, _) = finish(None);
        let (_, root) = finish(Some(Job::Add(library.unwrap(), music.clone())));
        assert!(size() > 5 << 20);
        finish(Some(Job::Remove(root.unwrap(), Vec::new())));
        let start = Instant::now();
        while size() > 1 << 20 {
            assert!(start.elapsed() < Duration::from_secs(20), "{}", size());
            thread::sleep(Duration::from_millis(20));
        }
    }
}
