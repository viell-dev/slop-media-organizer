//! Reading the tags of many files on worker threads.

use std::{
    num::NonZeroUsize,
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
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
    stop: Arc<AtomicBool>,
}

impl Loading {
    /// Ask the workers to stop after the files they are reading.
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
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
    assert!(u32::try_from(paths.len()).is_ok(), "file count fits u32");
    let paths: Arc<[PathBuf]> = paths.into();
    let next = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let work = Arc::new((read, deliver));
    let workers = (0..threads.get().min(paths.len().max(1)))
        .map(|index| {
            let (paths, next, stop, work) = (
                Arc::clone(&paths),
                Arc::clone(&next),
                Arc::clone(&stop),
                Arc::clone(&work),
            );
            thread::Builder::new()
                .name(format!("tag-loader-{index}"))
                .spawn(move || {
                    let (read, deliver) = &*work;
                    while !stop.load(Ordering::Relaxed) {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = paths.get(index) else {
                            break;
                        };
                        let loaded = Loaded {
                            record: RecordId(
                                u32::try_from(index).expect("checked before spawning"),
                            ),
                            result: guarded(path, read),
                        };
                        if !deliver(loaded) {
                            stop.store(true, Ordering::Relaxed);
                        }
                    }
                })
                .expect("start a loader thread")
        })
        .collect();
    Loading { workers, stop }
}

/// Read one file, turning a panic into an error.
fn guarded<T>(
    path: &Path,
    read: impl Fn(&Path) -> Result<T, tags::Error>,
) -> Result<T, tags::Error> {
    std::panic::catch_unwind(AssertUnwindSafe(|| read(path)))
        .unwrap_or_else(|_| Err(tags::Error::Unreadable("the tag reader crashed".into())))
}
