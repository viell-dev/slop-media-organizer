//! The library index on a background thread. Jobs run one at a time in the order they were sent,
//! so the window never waits for SQLite or the file system.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use slop_media_organizer::{
    library::{self, Entry, Event, FileId, Library, LibraryId, Refresh, Root, RootId, Store},
    tags::Custom,
};

use super::super::editor::LOADER_THREADS;

/// Work for the index thread.
pub(super) enum Job {
    /// Scan folders of the libraries and read new and changed files.
    Refresh(Refresh),
    /// Add a folder to a library, then refresh it.
    Add(LibraryId, PathBuf),
    /// Forget a library folder and its files.
    Remove(RootId),
    /// Forget those of these files that are missing.
    Forget(Vec<FileId>),
    /// Read files again after the editor may have saved them.
    Reread(Vec<FileId>),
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
    /// A job could not be completed.
    Failed { adding: bool, error: String },
    /// The current job, or opening the index, has ended.
    Done,
}

/// Start the index thread on the database at `path`.
///
/// Each job comes with a flag that cancels it. The thread ends when the job sender is dropped.
pub(super) fn spawn(path: PathBuf) -> (Sender<(Job, Arc<AtomicBool>)>, Receiver<Message>) {
    let (jobs, inbox) = mpsc::channel();
    let (outbox, messages) = mpsc::channel();
    thread::Builder::new()
        .name("library index".into())
        .spawn(move || run(&path, &inbox, &outbox))
        .expect("index thread starts");
    (jobs, messages)
}

fn run(path: &Path, jobs: &Receiver<(Job, Arc<AtomicBool>)>, out: &Sender<Message>) {
    let mut store = match open(path) {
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
    while let Ok((job, stop)) = jobs.recv() {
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
            Job::Remove(root) => store
                .remove_root(root)
                .map(|()| drop(out.send(Message::Removed(root)))),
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

fn open(path: &Path) -> Result<Opened, String> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let store = Store::open(path).map_err(|error| error.to_string())?;
    let libraries = store.libraries().map_err(|error| error.to_string())?;
    let roots = store.roots().map_err(|error| error.to_string())?;
    let entries = store.entries().map_err(|error| error.to_string())?;
    let custom = store.custom_tags().map_err(|error| error.to_string())?;
    Ok((store, libraries, roots, entries, custom))
}
