//! Reconcile scans with the index and read changed files in batches.

use std::{
    collections::{HashMap, HashSet},
    io,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, sync_channel},
    },
    time::{Duration, Instant},
};

use super::{
    Content, Entry, FileId, Info, Presence, Result, Root, RootId, Stamp, Store, Update,
    absence::{Absences, is_gone},
    moves::{New, moved},
    store::Tracked,
};
use crate::{
    folder::{self, Loaded, Scan, path_key},
    tags::{self, Kept},
};

const BATCH_SIZE: usize = 256;
const BATCH_TIME: Duration = Duration::from_millis(50);

/// What to refresh, and how.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Refresh {
    /// The folders to refresh with their subfolders, each as a library folder and a path in it,
    /// which is empty for the library folder itself. `None` stands for every library folder.
    pub folders: Option<Vec<(RootId, PathBuf)>>,
    /// Whether to forget missing files instead of marking them. Files that cannot be reached stay,
    /// and so do those for which only the index has some values.
    pub remove_missing: bool,
    /// Whether to read every file again, also those that look unchanged.
    pub reread: bool,
}

/// Changes found by scanning one folder, before metadata reads begin.
#[derive(Debug)]
pub struct Listing {
    /// Library folder that was scanned or that contains the scanned folder.
    pub root: RootId,
    /// The scanned folder, relative to the library folder.
    pub folder: PathBuf,
    /// Newly indexed files, still unread.
    pub added: Vec<Entry>,
    /// Known files that were found at a new path in the library folder, moved or renamed. They
    /// may have been in another library folder before.
    pub moved: Vec<(FileId, PathBuf)>,
    /// Files that went away or came back.
    pub changed: Vec<(FileId, Presence)>,
    /// Number of files queued for reading.
    pub to_read: usize,
    /// Folders and entries that could not be listed, relative to the library folder.
    pub unlisted: Vec<(PathBuf, io::Error)>,
}

/// Progress from a refresh.
#[derive(Debug)]
pub enum Event {
    /// Discovery changes for one folder have been committed.
    Listed(Listing),
    /// The results of these reads have been committed.
    Read(Vec<(FileId, Stamp, Content)>),
    /// What the index has for the files of a [`reread`] beside what is in them.
    Kept(Vec<(FileId, Kept)>),
    /// The index has forgotten these files, as they are missing.
    Forgotten(Vec<FileId>),
    /// The index still has these files although they are missing, as it has values for them that
    /// are in no file. [`Store::forget`] forgets them.
    Spared(Vec<FileId>),
    /// [`reread`] did not find these files and has marked them.
    Absent(Vec<(FileId, Presence)>),
    /// A folder could not be scanned. Its files have been marked as not reachable.
    Failed {
        /// Library folder that could not be scanned or that contains the folder.
        root: RootId,
        /// The folder, relative to the library folder.
        folder: PathBuf,
        /// Reason for the scan failure.
        error: io::Error,
        /// The files that were still taken to be there.
        changed: Vec<(FileId, Presence)>,
    },
    /// All folders have been processed.
    Finished,
}

/// Scan each folder in order, committing listing changes and then metadata reads. New and changed
/// files are read, and those whose last read failed.
///
/// A file that was not found is missing if its folder could be read, and not reachable otherwise,
/// as [`Presence`] describes. A new file that is a known one under another path keeps its
/// identity. A library folder that the index no longer has is passed over.
///
/// Files can be read through separate store connections while refreshing. Serialize refreshes that
/// write to the same library folders. To cancel, set the stop flag or return false from the event
/// callback. In-flight filesystem operations can finish, and a cancelled run has no
/// [`Event::Finished`] event.
///
/// # Errors
/// Returns an error if SQLite cannot read or update the index. Scan failures are sent as events.
pub fn refresh(
    store: &mut Store,
    what: &Refresh,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    let roots = store.roots()?;
    let folders: Vec<(&Root, &Path)> = match &what.folders {
        None => roots.iter().map(|root| (root, Path::new(""))).collect(),
        Some(folders) => folders
            .iter()
            .filter_map(|(id, folder)| {
                let root = roots.iter().find(|root| root.id == *id)?;
                Some((root, folder.as_path()))
            })
            .collect(),
    };
    let mut lister = Lister {
        roots: &roots,
        reread: what.reread,
        stop,
        missing: HashSet::new(),
    };
    for (root, folder) in folders {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let scan = match scan(root, folder, stop) {
            Ok(Some(scan)) => scan,
            Ok(None) => return Ok(()),
            Err(error) => {
                let changed = lose_folder(store, root, folder)?;
                if !emit(Event::Failed {
                    root: root.id,
                    folder: folder.to_owned(),
                    error,
                    changed,
                }) {
                    return Ok(());
                }
                continue;
            }
        };
        let Some((listing, reads)) = lister.list(store, root, folder, scan)? else {
            continue;
        };
        if !emit(Event::Listed(listing)) || !read_files(store, reads, threads, stop, &mut emit)? {
            return Ok(());
        }
    }
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    // Only now is it known that none of them has moved to a folder that came later.
    if what.remove_missing && !lister.missing.is_empty() {
        let kept = store.files_with_kept()?;
        let mut missing: Vec<_> = lister.missing.into_iter().collect();
        missing.sort_unstable();
        let (spared, missing): (Vec<_>, Vec<_>) =
            missing.into_iter().partition(|file| kept.contains(file));
        let forgotten = Event::Forgotten(store.forget(&missing)?);
        if !emit(forgotten) || !spared.is_empty() && !emit(Event::Spared(spared)) {
            return Ok(());
        }
    }
    emit(Event::Finished);
    Ok(())
}

/// Scan a folder within a library folder, with its paths relative to the latter. A subfolder that
/// is gone has no files.
fn scan(root: &Root, folder: &Path, stop: &AtomicBool) -> io::Result<Option<Scan>> {
    let found = folder::scan_until(&root.folder(folder), true, &[], stop);
    if folder.as_os_str().is_empty() {
        return found;
    }
    match found {
        Ok(Some(mut scan)) => {
            for path in &mut scan.files {
                *path = folder.join(&*path);
            }
            for (path, _) in &mut scan.errors {
                *path = folder.join(&*path);
            }
            Ok(Some(scan))
        }
        Err(error) if is_gone(&error) => Ok(Some(Scan::default())),
        found => found,
    }
}

/// Mark the files in a folder that could not be read as not reachable. Return those that were
/// taken to be there. Others stay as they were.
fn lose_folder(store: &mut Store, root: &Root, folder: &Path) -> Result<Vec<(FileId, Presence)>> {
    let mut changed: Vec<_> = store
        .tracked(root.id)?
        .into_iter()
        .filter(|(path, file)| path.starts_with(folder) && file.presence == Presence::Found)
        .map(|(_, file)| (file.id, Presence::Unreachable))
        .collect();
    changed.sort_unstable_by_key(|(id, _)| *id);
    store.apply(&presence_updates(&changed))?;
    Ok(changed)
}

fn presence_updates(changed: &[(FileId, Presence)]) -> Vec<Update<'static>> {
    changed
        .iter()
        .map(|(id, presence)| Update::Presence(*id, *presence))
        .collect()
}

/// Read files again after they may have changed, such as after an editor saved them, and commit
/// the results.
///
/// First comes an [`Event::Kept`] event, as the editor may have left values to the index. Files
/// that no longer exist are marked as [`refresh`] marks them and reported in one
/// [`Event::Absent`] event. Reads then arrive as [`Event::Read`] batches, as in a refresh. Each
/// event follows the commit of its changes. A file whose status cannot be checked for another
/// reason is left as it was. Cancelling works as in [`refresh`].
///
/// # Errors
/// Returns an error if SQLite cannot update the index.
pub fn reread(
    store: &mut Store,
    files: &[FileId],
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    if !emit(Event::Kept(store.kept(files)?)) {
        return Ok(());
    }
    let roots = store.roots()?;
    let mut absences: Vec<_> = roots.iter().map(|root| Absences::new(&root.path)).collect();
    let mut absent = Vec::new();
    let mut reads = Vec::new();
    for (id, path) in store.paths(files)? {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        match Stamp::of(&path) {
            Ok(stamp) => reads.push((path, (id, stamp))),
            Err(error) if is_gone(&error) => {
                let mut within = roots.iter().zip(&mut absences);
                let presence = within.find_map(|(root, absences)| {
                    Some(absences.presence(path.strip_prefix(&root.path).ok()?))
                });
                absent.extend(presence.map(|presence| (id, presence)));
            }
            Err(_) => {}
        }
    }
    if !absent.is_empty() {
        store.apply(&presence_updates(&absent))?;
        if !emit(Event::Absent(absent)) {
            return Ok(());
        }
    }
    read_files(store, reads, threads, stop, &mut emit)?;
    Ok(())
}

type ToRead = (PathBuf, (FileId, Stamp));

/// Compares the files of one folder after another with the index.
struct Lister<'a> {
    /// All library folders.
    roots: &'a [Root],
    /// Whether to read files again that look unchanged.
    reread: bool,
    stop: &'a AtomicBool,
    /// The missing files of the folders so far.
    missing: HashSet<FileId>,
}

impl Lister<'_> {
    /// Commit what a scan of a folder found, and return it with the files to read. Returns `None`
    /// if the refresh was stopped, or the index no longer has the library folder.
    fn list(
        &mut self,
        store: &mut Store,
        root: &Root,
        folder: &Path,
        scan: Scan,
    ) -> Result<Option<(Listing, Vec<ToRead>)>> {
        let mut tracked = store.tracked(root.id)?;
        tracked.retain(|path, _| path.starts_with(folder));
        let mut listing = Listing {
            root: root.id,
            folder: folder.to_owned(),
            added: Vec::new(),
            moved: Vec::new(),
            changed: Vec::new(),
            to_read: 0,
            unlisted: Vec::new(),
        };
        let mut new = Vec::new();
        let mut reads = Vec::new();
        for path in scan.files {
            if self.stop.load(Ordering::Relaxed) {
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
                    if file.presence != Presence::Found {
                        listing.changed.push((file.id, Presence::Found));
                    }
                    if self.reads(&file, &stamp) {
                        reads.push((absolute, (file.id, stamp)));
                    }
                }
            } else {
                new.push((path, stamp));
            }
        }

        // From the last one on, so that those before it keep their places.
        for (index, known) in moved(store, self.roots, &new)?.into_iter().rev() {
            let (path, stamp) = new.swap_remove(index);
            let file = known.file;
            if let Some(stamp) = stamp.filter(|stamp| self.reads(&file, stamp)) {
                reads.push((root.path.join(&path), (file.id, stamp)));
            }
            if known.root == root.id {
                tracked.remove(&known.path);
            }
            self.missing.remove(&file.id);
            listing.moved.push((file.id, path));
        }
        if !self.look_for(tracked, root, &scan.errors, &mut listing.changed) {
            return Ok(None);
        }
        listing.unlisted.extend(scan.errors);
        listing
            .unlisted
            .sort_by_cached_key(|(path, _)| path_key(path));
        self.commit(store, root, listing, new, reads)
    }

    /// Whether to read a file that has this stamp now.
    fn reads(&self, file: &Tracked, stamp: &Stamp) -> bool {
        let known = file.stamp.filter(|known| stamp.continues(known));
        // A failed read can succeed without a change the stamp would show, such as once the
        // permissions allow it.
        self.reread || !file.readable || known.is_none()
    }

    /// Find out why files were not found, and add those for which that is news to `changed`.
    /// Returns whether it was not stopped.
    fn look_for(
        &mut self,
        files: HashMap<PathBuf, Tracked>,
        root: &Root,
        errors: &[(PathBuf, io::Error)],
        changed: &mut Vec<(FileId, Presence)>,
    ) -> bool {
        let mut absences = Absences::new(&root.path);
        let uncertain: HashSet<_> = errors.iter().map(|(path, _)| path.as_path()).collect();
        for (path, file) in files {
            if self.stop.load(Ordering::Relaxed) {
                return false;
            }
            // A failed directory read tells us nothing about the previous entries underneath it.
            let presence = if path.ancestors().any(|path| uncertain.contains(path)) {
                Presence::Unreachable
            } else {
                absences.presence(&path)
            };
            if presence == Presence::Missing {
                self.missing.insert(file.id);
            }
            match presence {
                // What is known to be missing stays so while nobody can look.
                Presence::Unreachable if file.presence == Presence::Missing => {}
                presence if presence != file.presence => changed.push((file.id, presence)),
                _ => {}
            }
        }
        changed.sort_unstable_by_key(|(id, _)| *id);
        true
    }

    /// Store a listing and its new files, and add these to it.
    fn commit(
        &self,
        store: &mut Store,
        root: &Root,
        mut listing: Listing,
        mut new: Vec<New>,
        mut reads: Vec<ToRead>,
    ) -> Result<Option<(Listing, Vec<ToRead>)>> {
        // The files known before stay in the order in which they are listed.
        new.sort_by_cached_key(|(path, _)| path_key(path));
        let (paths, stamps): (Vec<_>, Vec<_>) = new.into_iter().unzip();
        let mut updates = presence_updates(&listing.changed);
        updates.extend(listing.moved.iter().map(|(id, path)| Update::Moved {
            id: *id,
            root: root.id,
            path,
        }));
        if self.stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let Some(ids) = store.record_listing(root.id, &paths, &updates)? else {
            return Ok(None);
        };
        for ((path, id), stamp) in paths.into_iter().zip(ids).zip(stamps) {
            if let Some(stamp) = stamp {
                reads.push((root.path.join(&path), (id, stamp)));
            }
            listing.added.push(Entry {
                id,
                root: root.id,
                path,
                stamp: None,
                content: Content::Unread,
                kept: Kept::default(),
                presence: Presence::Found,
            });
        }
        listing.to_read = reads.len();
        Ok(Some((listing, reads)))
    }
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
                content,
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
    let read = |path: &Path| tags::summary(path).map(Info::from);
    let loading = folder::load(paths, threads, read, move |loaded| {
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
    receiver: &Receiver<Loaded<Info>>,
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
                    let content = match loaded.result {
                        Ok(info) => Content::Readable(Box::new(info)),
                        Err(error) => Content::from(&error),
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
