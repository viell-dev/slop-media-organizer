//! Reconcile scans with the index and read changed files in batches.

use std::{
    collections::{HashMap, HashSet, hash_map},
    fs, io,
    num::NonZeroUsize,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    time::{Duration, Instant},
};

use super::{Content, Entry, FileId, Info, Result, Root, RootId, Stamp, Store, Update};
use crate::{
    folder::{self, Loaded, Scan},
    tags::Custom,
};

const BATCH_SIZE: usize = 256;
const BATCH_TIME: Duration = Duration::from_millis(50);

/// Changes found by scanning one folder, before metadata reads begin.
#[derive(Debug)]
pub struct Listing {
    /// Folder that was scanned.
    pub root: RootId,
    /// Newly indexed files, still unread.
    pub added: Vec<Entry>,
    /// Files newly marked missing.
    pub missing: Vec<FileId>,
    /// Previously missing files found again.
    pub present: Vec<FileId>,
    /// Number of files queued for reading.
    pub to_read: usize,
    /// Folders and entries that could not be listed, relative to the scanned folder.
    pub unlisted: Vec<(PathBuf, io::Error)>,
}

/// Progress from a refresh.
#[derive(Debug)]
pub enum Event {
    /// Discovery changes for one root have been committed.
    Listed(Listing),
    /// The results of these reads have been committed.
    Read(Vec<(FileId, Stamp, Content)>),
    /// These files have been marked missing by [`reread`].
    Missing(Vec<FileId>),
    /// The root could not be scanned. Its index was left intact.
    RootFailed {
        /// Folder that could not be scanned.
        root: RootId,
        /// Reason for the scan failure.
        error: io::Error,
    },
    /// All roots have been processed.
    Finished,
}

/// Scan each root in order, committing listing changes and then metadata reads. New and changed
/// files are read, and those whose last read failed.
///
/// Sets of roots can be read through separate store connections while refreshing. Serialize
/// refreshes that write to the same roots. To cancel, set the stop flag or return false from the
/// event callback. In-flight filesystem operations can finish, and a cancelled run has no
/// [`Event::Finished`] event.
///
/// # Errors
/// Returns an error if SQLite cannot read or update the index. Scan failures are sent as events.
pub fn refresh(
    store: &mut Store,
    roots: &[Root],
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    for root in roots {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let scan = match folder::scan_until(&root.path, true, &[], stop) {
            Ok(Some(scan)) => scan,
            Ok(None) => return Ok(()),
            Err(error) => {
                if !emit(Event::RootFailed {
                    root: root.id,
                    error,
                }) {
                    return Ok(());
                }
                continue;
            }
        };
        let Some((listing, reads)) = list_files(store, root, scan, stop)? else {
            continue;
        };
        if !emit(Event::Listed(listing)) || !read_files(store, reads, threads, stop, &mut emit)? {
            return Ok(());
        }
    }
    if !stop.load(Ordering::Relaxed) {
        emit(Event::Finished);
    }
    Ok(())
}

/// Read files again after they may have changed, such as after an editor saved them, and commit
/// the results.
///
/// Files that no longer exist are marked missing and reported in one [`Event::Missing`] event.
/// Reads then arrive as [`Event::Read`] batches, as in [`refresh`]. Each event follows the commit
/// of its changes. As in a refresh, files in a library folder that cannot be read, such as one on
/// a disconnected drive, are left as they were and the folder is reported as
/// [`Event::RootFailed`]. A file whose status cannot be checked for another reason is left as it
/// was too. Cancelling works as in [`refresh`].
///
/// # Errors
/// Returns an error if SQLite cannot update the index.
pub fn reread(
    store: &mut Store,
    files: Vec<(FileId, PathBuf)>,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    let roots = store.roots()?;
    // Whether each library folder can be read, checked once a file in it has gone.
    let mut available = HashMap::new();
    let mut missing = Vec::new();
    let mut reads = Vec::new();
    for (id, path) in files {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        match Stamp::of(&path) {
            Ok(stamp) => reads.push((path, (id, stamp))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let Some(root) = roots.iter().find(|root| path.starts_with(&root.path)) else {
                    continue;
                };
                if let hash_map::Entry::Vacant(slot) = available.entry(root.id) {
                    let result = fs::read_dir(&root.path);
                    slot.insert(result.is_ok());
                    if let Err(error) = result
                        && !emit(Event::RootFailed {
                            root: root.id,
                            error,
                        })
                    {
                        return Ok(());
                    }
                }
                if available[&root.id] {
                    missing.push(id);
                }
            }
            Err(_) => {}
        }
    }
    if !missing.is_empty() {
        let updates: Vec<_> = missing.iter().copied().map(Update::Missing).collect();
        store.apply(&updates)?;
        if !emit(Event::Missing(missing)) {
            return Ok(());
        }
    }
    read_files(store, reads, threads, stop, &mut emit)?;
    Ok(())
}

type ToRead = (PathBuf, (FileId, Stamp));

fn list_files(
    store: &mut Store,
    root: &Root,
    scan: Scan,
    stop: &AtomicBool,
) -> Result<Option<(Listing, Vec<ToRead>)>> {
    let mut tracked = store.tracked(root.id)?;
    let mut listing = Listing {
        root: root.id,
        added: Vec::new(),
        missing: Vec::new(),
        present: Vec::new(),
        to_read: 0,
        unlisted: Vec::new(),
    };
    let mut paths = Vec::new();
    let mut new_stamps = Vec::new();
    let mut reads = Vec::new();
    for path in scan.files {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let absolute = root.path.join(&path);
        let stamp = match Stamp::of(&absolute) {
            Ok(stamp) => Some(stamp),
            Err(error) => {
                listing.unlisted.push((path.clone(), error));
                None
            }
        };
        if let Some(file) = tracked.remove(&path) {
            if let Some(stamp) = stamp {
                if file.missing {
                    listing.present.push(file.id);
                }
                // A failed read can succeed without a change the stamp would show, such as
                // once the permissions allow it.
                if !file.readable || file.stamp != Some(stamp) {
                    reads.push((absolute, (file.id, stamp)));
                }
            }
        } else {
            paths.push(path);
            new_stamps.push(stamp);
        }
    }

    let uncertain: HashSet<_> = scan.errors.iter().map(|(path, _)| path.as_path()).collect();
    for (path, file) in tracked {
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        // A failed directory read tells us nothing about the previous entries underneath it.
        if !file.missing && !path.ancestors().any(|path| uncertain.contains(path)) {
            listing.missing.push(file.id);
        }
    }
    listing.missing.sort_unstable();
    listing.unlisted.extend(scan.errors);
    let updates: Vec<_> = listing
        .missing
        .iter()
        .copied()
        .map(Update::Missing)
        .chain(listing.present.iter().copied().map(Update::Present))
        .collect();
    if stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let Some(ids) = store.record_listing(root.id, &paths, &updates)? else {
        return Ok(None);
    };
    for ((path, id), stamp) in paths.into_iter().zip(ids).zip(new_stamps) {
        if let Some(stamp) = stamp {
            reads.push((root.path.join(&path), (id, stamp)));
        }
        listing.added.push(Entry {
            id,
            root: root.id,
            path,
            stamp: None,
            content: Content::Unread,
            missing: false,
        });
    }
    listing.to_read = reads.len();
    Ok(Some((listing, reads)))
}

/// Read files and commit each batch of results before reporting it.
fn read_files(
    store: &mut Store,
    reads: Vec<ToRead>,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    emit: &mut impl FnMut(Event) -> bool,
) -> Result<bool> {
    read_batches(reads, threads, stop, |batch| {
        let updates: Vec<_> = batch
            .iter()
            .map(|((id, stamp), content)| Update::Read {
                id: *id,
                stamp: *stamp,
                content: content.clone(),
            })
            .collect();
        store.apply(&updates)?;
        let batch = batch.into_iter();
        Ok(emit(Event::Read(
            batch
                .map(|((id, stamp), content)| (id, stamp, content))
                .collect(),
        )))
    })
}

/// Read files on worker threads and pass the results to `deliver` in batches, each file with
/// the value given beside its path. A batch is as many results as arrive within a short time,
/// up to a fixed number.
///
/// Reading stops when `stop` is set, or when `deliver` returns `Ok(false)` or an error. Return
/// whether every file was read and delivered.
pub(super) fn read_batches<T: Copy, E>(
    reads: Vec<(PathBuf, T)>,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut deliver: impl FnMut(Vec<(T, Content)>) -> std::result::Result<bool, E>,
) -> std::result::Result<bool, E> {
    if reads.is_empty() || stop.load(Ordering::Relaxed) {
        return Ok(!stop.load(Ordering::Relaxed));
    }
    let (paths, files): (Vec<_>, Vec<_>) = reads.into_iter().unzip();
    let (sender, receiver) = sync_channel(BATCH_SIZE);
    // Callers keep the items, so the read needs no custom tag definitions.
    let loading = folder::load(paths, &Custom::default(), threads, move |loaded| {
        sender.send(loaded).is_ok()
    });
    let result = collect_reads(&files, &receiver, stop, &mut deliver);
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

fn collect_reads<T: Copy, E>(
    files: &[T],
    receiver: &Receiver<Loaded>,
    stop: &AtomicBool,
    deliver: &mut impl FnMut(Vec<(T, Content)>) -> std::result::Result<bool, E>,
) -> std::result::Result<bool, E> {
    loop {
        let mut batch = Vec::new();
        let deadline = Instant::now() + BATCH_TIME;
        let mut done = false;
        while batch.len() < BATCH_SIZE && !stop.load(Ordering::Relaxed) {
            let Some(timeout) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            match receiver.recv_timeout(timeout) {
                Ok(loaded) => {
                    let content = match &loaded.result {
                        Ok(data) => Content::Readable(Box::new(Info::from(data))),
                        Err(error) => Content::from(error),
                    };
                    batch.push((files[loaded.record.0 as usize], content));
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        if !batch.is_empty() && !deliver(batch)? {
            return Ok(false);
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        if done {
            return Ok(true);
        }
    }
}
