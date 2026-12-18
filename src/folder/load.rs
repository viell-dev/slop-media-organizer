//! Reading the tags of many files on worker threads.

use std::{
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
};

use crate::{
    grid::RecordId,
    tags::{self, Custom, Metadata},
};

/// The outcome of reading one file.
#[derive(Debug)]
pub struct Loaded {
    /// The record whose file was read: its index in the list given to [`load`].
    pub record: RecordId,
    /// The file's tags and properties, or why they could not be read.
    pub result: Result<Metadata, String>,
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

/// Read files on `threads` worker threads, roughly in list order, and pass each outcome to
/// `deliver`. The metadata has the values of the custom tags in `custom`.
///
/// Loading stops early when `deliver` returns `false`, for example because the receiving side
/// closed, or after [`Loading::cancel`].
///
/// # Panics
///
/// Panics if a thread cannot be started or there are more files than fit in a `u32`.
pub fn load(
    paths: Vec<PathBuf>,
    custom: &Custom,
    threads: NonZeroUsize,
    deliver: impl Fn(Loaded) -> bool + Send + Sync + 'static,
) -> Loading {
    assert!(u32::try_from(paths.len()).is_ok(), "file count fits u32");
    let paths: Arc<[PathBuf]> = paths.into();
    let next = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let deliver = Arc::new(deliver);
    let workers = (0..threads.get().min(paths.len().max(1)))
        .map(|index| {
            let (paths, custom, next, stop, deliver) = (
                Arc::clone(&paths),
                custom.clone(),
                Arc::clone(&next),
                Arc::clone(&stop),
                Arc::clone(&deliver),
            );
            thread::Builder::new()
                .name(format!("tag-loader-{index}"))
                .spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(path) = paths.get(index) else {
                            break;
                        };
                        let loaded = Loaded {
                            record: RecordId(
                                u32::try_from(index).expect("checked before spawning"),
                            ),
                            result: read(path, &custom),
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

/// Read one file, turning a panic in the tag reader into an error for that file alone.
fn read(path: &Path, custom: &Custom) -> Result<Metadata, String> {
    std::panic::catch_unwind(|| tags::read(path, custom))
        .unwrap_or_else(|_| Err(tags::Error::Unreadable("the tag reader crashed".into())))
        .map_err(|error| error.to_string())
}
