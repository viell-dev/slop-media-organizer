//! Reading files on worker threads while more of them are found.

use std::{
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    time::{Duration, Instant},
};

use super::super::{Content, Info};
use crate::{
    folder::{Loaded, load_fed},
    subtracks::Beside,
    tags,
};

const BATCH_SIZE: usize = 256;
pub(super) const BATCH_TIME: Duration = Duration::from_millis(50);

/// What to read next.
pub(super) enum More<T> {
    /// These files, after those that are being read. Each comes with a value for its result.
    Files(Vec<(PathBuf, T)>),
    /// Nothing but the files that were given before.
    End,
    /// Nothing at all, whatever was given before.
    Stop,
}

/// Gives the files to read and takes the results.
pub(super) trait Reader {
    /// What tells the files apart.
    type File: Copy;
    type Error;

    /// Give more files. This is asked again and again, until there are no more. It can wait for
    /// some for up to [`BATCH_TIME`] if the readers are `idle`.
    fn more(&mut self, idle: bool) -> Result<More<Self::File>, Self::Error>;

    /// Take a batch of results, which are as many as arrive within a short time, up to a fixed
    /// number. Return whether to go on.
    fn take(&mut self, batch: Vec<(Self::File, Content)>) -> Result<bool, Self::Error>;
}

/// Read files on worker threads.
///
/// Reading stops when `stop` is set, or when the `reader` says so or fails. Return whether every file
/// was read and taken.
pub(super) fn read<R: Reader>(
    reader: &mut R,
    threads: NonZeroUsize,
    stop: &AtomicBool,
) -> Result<bool, R::Error> {
    let (sender, receiver) = sync_channel(BATCH_SIZE);
    let summary = |path: &Path| {
        let summary = tags::summary(path)?;
        let sheet = Beside::read(path).unwrap_or_else(|error| Some(Beside::unread(&error)));
        Ok(Info {
            sheet: sheet.map(Box::new),
            ..summary.into()
        })
    };
    let (feed, loading) = load_fed(threads, summary, move |loaded| sender.send(loaded).is_ok());
    let mut feed = Some(feed);
    let mut files = Vec::new();
    let mut outstanding = 0;
    let result = loop {
        if stop.load(Ordering::Relaxed) {
            break Ok(false);
        }
        if let Some(open) = &mut feed {
            match reader.more(outstanding == 0) {
                Ok(More::Files(more)) => {
                    outstanding += more.len();
                    let (paths, more): (Vec<_>, Vec<_>) = more.into_iter().unzip();
                    files.extend(more);
                    open.add(paths);
                }
                Ok(More::End) => feed = None,
                Ok(More::Stop) => break Ok(false),
                Err(error) => break Err(error),
            }
        }
        if outstanding == 0 {
            if feed.is_some() {
                continue;
            }
            break Ok(!stop.load(Ordering::Relaxed));
        }
        let (batch, gone) = next_batch(&files, &receiver, stop);
        outstanding -= batch.len();
        let taken = if batch.is_empty() {
            Ok(true)
        } else {
            reader.take(batch)
        };
        match taken {
            // Waiting for the workers tells what became of them.
            Ok(true) if gone => break Ok(true),
            Ok(true) => {}
            end => break end,
        }
    };
    drop(feed);
    if matches!(result, Ok(true)) {
        loading.wait();
    } else {
        loading.cancel();
        // Release any workers blocked delivering to a full queue. A file read already in
        // progress may finish in the background.
        drop(receiver);
    }
    result
}

/// Wait for results. Return them, and whether the workers are gone.
fn next_batch<T: Copy>(
    files: &[T],
    receiver: &Receiver<Loaded<Info>>,
    stop: &AtomicBool,
) -> (Vec<(T, Content)>, bool) {
    let mut batch = Vec::new();
    let deadline = Instant::now() + BATCH_TIME;
    while batch.len() < BATCH_SIZE && !stop.load(Ordering::Relaxed) {
        let Some(timeout) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        match receiver.recv_timeout(timeout) {
            Ok(loaded) => {
                let content = match loaded.result {
                    Ok(info) => Content::Readable(Arc::new(info)),
                    Err(error) => Content::from(&error),
                };
                batch.push((files[loaded.record.0 as usize], content));
            }
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => return (batch, true),
        }
    }
    (batch, false)
}

/// Read these files as [`read`] does, and pass the results to `take`.
pub(in crate::library) fn read_batches<T: Copy, E>(
    files: Vec<(PathBuf, T)>,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    take: impl FnMut(Vec<(T, Content)>) -> Result<bool, E>,
) -> Result<bool, E> {
    struct Given<T, F> {
        files: Option<Vec<(PathBuf, T)>>,
        take: F,
    }

    impl<T: Copy, E, F: FnMut(Vec<(T, Content)>) -> Result<bool, E>> Reader for Given<T, F> {
        type File = T;
        type Error = E;

        fn more(&mut self, _idle: bool) -> Result<More<T>, E> {
            Ok(self.files.take().map_or(More::End, More::Files))
        }

        fn take(&mut self, batch: Vec<(T, Content)>) -> Result<bool, E> {
            (self.take)(batch)
        }
    }

    let threads = threads.min(NonZeroUsize::new(files.len()).unwrap_or(NonZeroUsize::MIN));
    let files = Some(files);
    read(&mut Given { files, take }, threads, stop)
}
