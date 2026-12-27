//! Reading the tags of many files on worker threads.

use std::{
    collections::VecDeque,
    num::NonZeroUsize,
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::{self, JoinHandle},
};

use crate::{grid::RecordId, tags};

/// The outcome of reading one file.
#[derive(Debug)]
pub struct Loaded<T> {
    /// The record whose file was read: its index in the list given to [`load`].
    pub record: RecordId,
    /// What was read, or why it could not be.
    pub result: Result<T, tags::Error>,
}

/// Worker threads reading files. Dropping it lets them run to completion in the background.
#[derive(Debug)]
pub struct Loading {
    workers: Vec<JoinHandle<()>>,
    queue: Arc<Queue>,
}

impl Loading {
    /// Ask the workers to stop after the files they are reading.
    pub fn cancel(&self) {
        self.queue.cancel();
    }

    /// Wait until every worker has finished.
    ///
    /// # Panics
    ///
    /// Panics if a worker panicked.
    pub fn wait(self) {
        for worker in self.workers {
            worker.join().expect("a loader thread panicked");
        }
    }
}

/// The files that wait to be read.
#[derive(Debug, Default)]
struct Queue {
    waiting: Mutex<Waiting>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct Waiting {
    files: VecDeque<(RecordId, PathBuf)>,
    /// Whether no more files will come.
    closed: bool,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        // Nothing here can panic halfway through a change.
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next file, once there is one, or `None` after the last.
    fn next(&self) -> Option<(RecordId, PathBuf)> {
        let waiting = self.lock();
        let more = |waiting: &mut Waiting| waiting.files.is_empty() && !waiting.closed;
        let waiting = self.changed.wait_while(waiting, more);
        waiting
            .unwrap_or_else(PoisonError::into_inner)
            .files
            .pop_front()
    }

    fn close(&self) {
        self.lock().closed = true;
        self.changed.notify_all();
    }

    fn cancel(&self) {
        self.lock().files.clear();
        self.close();
    }
}

/// Takes files to read, until it is dropped.
#[derive(Debug)]
pub(crate) struct Feed {
    queue: Arc<Queue>,
    count: u32,
}

impl Feed {
    /// Have these files read after those that came before. Their records go on from those.
    ///
    /// # Panics
    ///
    /// Panics if there are more files than fit in a `u32`.
    pub(crate) fn add(&mut self, paths: Vec<PathBuf>) {
        let mut waiting = self.queue.lock();
        for path in paths {
            waiting.files.push_back((RecordId(self.count), path));
            self.count = self.count.checked_add(1).expect("file count fits u32");
        }
        drop(waiting);
        self.queue.changed.notify_all();
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.queue.close();
    }
}

/// Read files with `read` on `threads` worker threads, roughly in list order, and pass each outcome
/// to `deliver`. A panic of `read` is an error for that file alone.
///
/// Loading stops early when `deliver` returns `false`, for example because the receiving side
/// closed, or after [`Loading::cancel`].
///
/// # Panics
///
/// Panics if a thread cannot be started or there are more files than fit in a `u32`.
pub fn load<T>(
    paths: Vec<PathBuf>,
    threads: NonZeroUsize,
    read: impl Fn(&Path) -> Result<T, tags::Error> + Send + Sync + 'static,
    deliver: impl Fn(Loaded<T>) -> bool + Send + Sync + 'static,
) -> Loading {
    let needed = NonZeroUsize::new(paths.len()).unwrap_or(NonZeroUsize::MIN);
    let (mut feed, loading) = load_fed(threads.min(needed), read, deliver);
    feed.add(paths);
    loading
}

/// Read files as [`load`] does, which are given bit by bit. The workers wait for more until the
/// [`Feed`] is dropped.
pub(crate) fn load_fed<T>(
    threads: NonZeroUsize,
    read: impl Fn(&Path) -> Result<T, tags::Error> + Send + Sync + 'static,
    deliver: impl Fn(Loaded<T>) -> bool + Send + Sync + 'static,
) -> (Feed, Loading) {
    let queue = Arc::<Queue>::default();
    let work = Arc::new((read, deliver));
    let workers = (0..threads.get())
        .map(|index| {
            let (queue, work) = (Arc::clone(&queue), Arc::clone(&work));
            thread::Builder::new()
                .name(format!("tag-loader-{index}"))
                .spawn(move || {
                    let (read, deliver) = &*work;
                    while let Some((record, path)) = queue.next() {
                        let result = guarded(&path, read);
                        if !deliver(Loaded { record, result }) {
                            queue.cancel();
                        }
                    }
                })
                .expect("start a loader thread")
        })
        .collect();
    let feed = Feed {
        queue: Arc::clone(&queue),
        count: 0,
    };
    (feed, Loading { workers, queue })
}

/// Read one file, turning a panic into an error.
fn guarded<T>(
    path: &Path,
    read: impl Fn(&Path) -> Result<T, tags::Error>,
) -> Result<T, tags::Error> {
    std::panic::catch_unwind(AssertUnwindSafe(|| read(path)))
        .unwrap_or_else(|_| Err(tags::Error::Unreadable("the tag reader crashed".into())))
}
