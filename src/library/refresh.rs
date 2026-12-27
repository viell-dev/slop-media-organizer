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
    Content, Edited, Entry, FileId, Info, Presence, Result, Root, RootId, Stamp, Store, Update,
    absence::{Absences, is_gone},
    moves::{Fate, File, Scanned, recognize},
    store::Tracked,
};
use crate::{
    folder::{self, Errors, Loaded, file_key, path_key},
    paths,
    tags::{self, Kept, Version},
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
    /// Files that went away or came back.
    pub changed: Vec<(FileId, Presence)>,
    /// Number of files queued for reading.
    pub to_read: usize,
    /// Folders and entries that could not be listed, relative to the library folder.
    pub unlisted: Vec<(PathBuf, io::Error)>,
}

/// A known file that is listed under another path now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Moved {
    /// The file.
    pub file: FileId,
    /// The library folder it is in now.
    pub root: RootId,
    /// The path within that folder.
    pub path: PathBuf,
    /// Found if the file was moved or renamed. Otherwise another file has its path by now, and it
    /// got a name that says so.
    pub presence: Presence,
}

/// Progress from a refresh.
#[derive(Debug)]
pub enum Event {
    /// Files of any library folder have other paths now, all at once, as they can have traded
    /// places.
    Moved(Vec<Moved>),
    /// What was found in one folder has been committed.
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
    /// [`reread`] found other files than the known ones in these folders, each given as in
    /// [`Refresh::folders`]. Refreshing them tells which files those are.
    Replaced(Vec<(RootId, PathBuf)>),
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

/// Look through all folders, commit what was found, and then read files and commit the results.
/// New and changed files are read, and those whose last read failed.
///
/// A file that was not found is missing if its folder could be read, and not reachable otherwise,
/// as [`Presence`] describes. A file that is a known one under another path keeps its identity. To
/// be sure of that, a refresh of some folders looks through the others too if a file has been moved
/// or replaced or is about to be forgotten, and then commits what it found there. A library folder
/// that the index no longer has is passed over.
///
/// The index gets the new inode number of a file that has only another one, without an event.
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
    let known = store.tracked()?;
    let all = || roots.iter().map(|root| (root, Path::new(""))).collect();
    let asked = match &what.folders {
        None => all(),
        Some(folders) => chosen(&roots, folders),
    };
    let Some(mut scans) = scan_all(&asked, &known, stop) else {
        return Ok(());
    };
    let (mut fates, uncertain) = recognize(&roots, &mut scans, &known);
    // A file that is not in its folder may have moved to one that was not asked for.
    let forgets = || {
        let mut absent = known.iter().zip(&fates);
        let forgets = absent
            .any(|(file, fate)| *fate == Fate::Absent && is_in(&asked, file.root, &file.path));
        what.remove_missing && forgets
    };
    if what.folders.is_some() && (uncertain || forgets()) {
        let Some(every) = scan_all(&all(), &known, stop) else {
            return Ok(());
        };
        scans = every;
        (fates, _) = recognize(&roots, &mut scans, &known);
    }
    let mut found = Found {
        known: &known,
        fates: &fates,
        what,
        asked: &asked,
        stop,
        moved: Vec::new(),
        presences: Vec::new(),
        renumbered: Vec::new(),
        reads: Vec::new(),
        missing: Vec::new(),
    };
    let folders = scans.into_iter().map(|scan| found.list(scan));
    let Some(folders) = folders.collect::<Option<Vec<_>>>() else {
        return Ok(());
    };
    if !found.commit(store, folders, &mut emit)? {
        return Ok(());
    }
    let Found { reads, missing, .. } = found;
    if !read_files(store, reads, threads, stop, &mut emit)? || stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    if what.remove_missing && !missing.is_empty() {
        let (forgotten, spared) = store.forget_unless_kept(&missing)?;
        if !emit(Event::Forgotten(forgotten)) || !spared.is_empty() && !emit(Event::Spared(spared))
        {
            return Ok(());
        }
    }
    emit(Event::Finished);
    Ok(())
}

/// Whether a path of a library folder is in one of these folders.
fn is_in(folders: &[(&Root, &Path)], library: RootId, path: &Path) -> bool {
    let mut folders = folders.iter();
    folders.any(|(root, folder)| root.id == library && path.starts_with(folder))
}

/// The folders to refresh, without those that are in others of them.
fn chosen<'a>(roots: &'a [Root], folders: &'a [(RootId, PathBuf)]) -> Vec<(&'a Root, &'a Path)> {
    let mut chosen = Vec::<(&Root, &Path)>::new();
    for (id, folder) in folders {
        let within = |outer: &Path, inner: &Path| inner.starts_with(outer);
        if let Some(root) = roots.iter().find(|root| root.id == *id)
            && !chosen
                .iter()
                .any(|(other, outer)| other.id == *id && within(outer, folder))
        {
            chosen.retain(|(other, inner)| other.id != *id || !within(folder, inner));
            chosen.push((root, folder));
        }
    }
    chosen
}

/// Look through folders. Returns `None` if that was stopped.
fn scan_all<'a>(
    folders: &[(&'a Root, &'a Path)],
    known: &[Tracked],
    stop: &AtomicBool,
) -> Option<Vec<Scanned<'a>>> {
    let stamps = known.iter().filter(|file| tags::is_unclear(&file.path));
    let stamps = stamps.filter_map(|file| Some(((file.root, file.path.as_path()), file.stamp?)));
    let stamps: HashMap<_, _> = stamps.collect();
    let scan = |&(root, folder): &(&'a Root, &'a Path)| {
        let mut scanned = Scanned {
            root,
            folder,
            files: Vec::new(),
            errors: Vec::new(),
            failure: None,
        };
        let unchanged = |path: &Path| {
            let stamp = stamps.get(&(root.id, path));
            stamp.is_some_and(|known| {
                Stamp::of(&root.path.join(path)).is_ok_and(|stamp| stamp.seems_unchanged(known))
            })
        };
        let take = |path: PathBuf, version: Option<Version>| {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let version = version.map_or_else(|| Version::at(&root.path.join(&path)), Ok);
            let stamp = match version.and_then(|version| Stamp::of_version(&version)) {
                Ok(stamp) => Some(stamp),
                Err(error) => {
                    scanned.errors.push((path.clone(), error));
                    None
                }
            };
            scanned.files.push(File {
                path,
                stamp,
                known: None,
            });
        };
        let errors = scan(root, folder, unchanged, stop, take);
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        match errors {
            Ok(errors) => scanned.errors.extend(errors?),
            Err(error) => scanned.failure = Some(error),
        }
        scanned
            .errors
            .sort_by_cached_key(|(path, _)| path_key(path));
        Some(scanned)
    };
    folders.iter().map(scan).collect()
}

/// Scan a folder within a library folder as [`folder::walk`] does, with its paths relative to the
/// latter. A subfolder that is gone has no files.
fn scan(
    root: &Root,
    folder: &Path,
    unchanged: impl Fn(&Path) -> bool,
    stop: &AtomicBool,
    mut take: impl FnMut(PathBuf, Option<Version>),
) -> io::Result<Option<Errors>> {
    let whole = folder.as_os_str().is_empty();
    let within = |path: PathBuf| if whole { path } else { folder.join(path) };
    let errors = folder::walk(
        &root.folder(folder),
        true,
        &[],
        |path| unchanged(&folder.join(path)),
        || stop.load(Ordering::Relaxed),
        |path, version| take(within(path), version),
    );
    match errors {
        Err(error) if !whole && is_gone(&error) => Ok(Some(Errors::new())),
        errors => Ok(errors?.map(|errors| {
            let errors = errors.into_iter();
            errors.map(|(path, error)| (within(path), error)).collect()
        })),
    }
}

/// Read files again after they may have changed, such as after an editor saved them, and commit
/// the results.
///
/// First comes an [`Event::Kept`] event, as the editor may have left values to the index. Files
/// that no longer exist are marked as [`refresh`] marks them and reported in one
/// [`Event::Absent`] event. Reads then arrive as [`Event::Read`] batches, as in a refresh. Each
/// event follows the commit of its changes. A file whose status cannot be checked for another
/// reason is left as it was, and so is one that another file may have replaced since the index last
/// saw it, which one [`Event::Replaced`] event reports. Cancelling works as in [`refresh`].
///
/// # Errors
/// Returns an error if SQLite cannot update the index.
pub fn reread(
    store: &mut Store,
    files: &[Edited],
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    let ids: Vec<_> = files.iter().map(|edited| edited.file).collect();
    if !emit(Event::Kept(store.kept(&ids)?)) {
        return Ok(());
    }
    let roots = store.roots()?;
    let mut absences: Vec<_> = roots.iter().map(|root| Absences::new(&root.path)).collect();
    let mut absent = Vec::new();
    let mut reads = Vec::new();
    let mut replaced = Vec::new();
    for edited in files {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        let Some(known) = store.tracked_file(edited.file)? else {
            continue;
        };
        let mut within = roots.iter().zip(&mut absences);
        let Some((root, absences)) = within.find(|(root, _)| root.id == known.root) else {
            continue;
        };
        let path = root.path.join(&known.path);
        let mut elsewhere = path != edited.path;
        match Stamp::of(&path) {
            // It is the same file as in the index, or the one that the editor has read or written.
            Ok(stamp)
                if known.stamp.is_some_and(|known| stamp.is_same_file(&known))
                    || edited.is(&path, known.stamp) && edited.had(stamp) =>
            {
                reads.push((path, (known.id, stamp)));
            }
            Ok(_) => elsewhere = true,
            Err(error) if is_gone(&error) => {
                absent.push((known.id, absences.presence(&known.path, known.stamp)));
            }
            Err(_) => {}
        }
        if elsewhere && let Some(folder) = edited.path.parent() {
            let mut within = roots.iter();
            replaced.extend(within.find_map(|root| {
                let folder = paths::within(folder, &root.path)?;
                Some((root.id, folder.to_owned()))
            }));
        }
    }
    if !absent.is_empty() {
        let updates = absent.iter();
        let updates = updates.map(|(id, presence)| Update::Presence(*id, *presence));
        store.apply(&updates.collect::<Vec<_>>())?;
        if !emit(Event::Absent(absent)) {
            return Ok(());
        }
    }
    if read_files(store, reads, threads, stop, &mut emit)? && !replaced.is_empty() {
        emit(Event::Replaced(replaced));
    }
    Ok(())
}

type ToRead = (PathBuf, (FileId, Stamp));

/// The new files of a folder.
struct New<'a> {
    root: &'a Root,
    /// Their paths within the library folder, in the order in which they are listed.
    paths: Vec<PathBuf>,
    /// Their stamps, where those could be read.
    stamps: Vec<Option<Stamp>>,
}

/// Collects what the index is to learn from looking through folders.
struct Found<'a> {
    known: &'a [Tracked],
    /// What became of each known file.
    fates: &'a [Fate],
    what: &'a Refresh,
    /// The folders that are to be refreshed. Others were only looked through as well.
    asked: &'a [(&'a Root, &'a Path)],
    stop: &'a AtomicBool,
    moved: Vec<Moved>,
    presences: Vec<(FileId, Presence)>,
    /// The files of which only the number has changed.
    renumbered: Vec<(FileId, Stamp)>,
    /// The files to read. New ones follow when they have an identity.
    reads: Vec<ToRead>,
    /// The missing files of the folders to refresh.
    missing: Vec<FileId>,
}

impl Found<'_> {
    /// Take what was found in a folder, and return the event that tells about it with the new
    /// files, which it does not list yet. Returns `None` if the refresh was stopped.
    fn list<'s>(&mut self, scan: Scanned<'s>) -> Option<(Event, New<'s>)> {
        let (root, folder) = (scan.root, scan.folder);
        let mut absences = Absences::new(&root.path);
        let failed: HashSet<_> = scan.errors.iter().map(|(path, _)| path.as_path()).collect();
        let mut changed = Vec::new();
        let mut new = Vec::new();
        let mut to_read = 0;
        for File { path, stamp, known } in scan.files {
            let reread = self.what.reread && is_in(self.asked, root.id, &path);
            let Some(known) = known.map(|known| &self.known[known]) else {
                to_read += usize::from(stamp.is_some());
                new.push((path, stamp));
                continue;
            };
            let in_place = (known.root, &known.path) == (root.id, &path);
            if let Some(stamp) = stamp {
                if reread || is_news(known, &stamp, in_place) {
                    to_read += 1;
                    self.reads.push((root.path.join(&path), (known.id, stamp)));
                } else if known.stamp.is_some_and(|old| old.inode != stamp.inode) {
                    self.renumbered.push((known.id, stamp));
                }
            }
            if !in_place {
                self.moved.push(Moved {
                    file: known.id,
                    root: root.id,
                    path,
                    presence: Presence::Found,
                });
            } else if stamp.is_some() && known.presence != Presence::Found {
                changed.push((known.id, Presence::Found));
            }
        }

        let within = |known: &Tracked| known.root == root.id && known.path.starts_with(folder);
        let known = self.known.iter().zip(self.fates);
        for (file, fate) in known.filter(|(known, _)| within(known)) {
            if self.stop.load(Ordering::Relaxed) {
                return None;
            }
            let presence = match fate {
                Fate::Found => continue,
                Fate::Absent if scan.failure.is_some() => Presence::Unreachable,
                // A failed directory read tells us nothing about the entries underneath it.
                Fate::Absent if file.path.ancestors().any(|path| failed.contains(path)) => {
                    Presence::Unreachable
                }
                Fate::Absent | Fate::Replaced => absences.presence(&file.path, file.stamp),
            };
            if presence == Presence::Missing && is_in(self.asked, file.root, &file.path) {
                self.missing.push(file.id);
            }
            // What is known to be missing stays so while nobody can look.
            let unknown = presence == Presence::Unreachable && file.presence == Presence::Missing;
            let presence = if unknown { file.presence } else { presence };
            if *fate == Fate::Replaced {
                self.moved.push(replaced(file, presence));
            } else if presence != file.presence {
                changed.push((file.id, presence));
            }
        }
        changed.sort_unstable_by_key(|(id, _)| *id);
        self.presences.extend(&changed);
        new.sort_by_cached_key(|(path, _)| file_key(path));
        let (paths, stamps) = new.into_iter().unzip();
        let new = New {
            root,
            paths,
            stamps,
        };
        let (root, folder) = (root.id, folder.to_owned());
        let event = match scan.failure {
            Some(error) => Event::Failed {
                root,
                folder,
                error,
                changed,
            },
            None => Event::Listed(Listing {
                root,
                folder,
                added: Vec::new(),
                changed,
                to_read,
                unlisted: scan.errors,
            }),
        };
        Some((event, new))
    }

    /// Commit what was found in the folders and tell about it. Return whether to go on.
    fn commit(
        &mut self,
        store: &mut Store,
        folders: Vec<(Event, New<'_>)>,
        emit: &mut impl FnMut(Event) -> bool,
    ) -> Result<bool> {
        let new = folders.iter().map(|(_, new)| (new.root.id, &new.paths[..]));
        let ids = store.record_found(&self.moved, &self.presences, &self.renumbered, new)?;
        let moved = std::mem::take(&mut self.moved);
        if !moved.is_empty() && !emit(Event::Moved(moved)) {
            return Ok(false);
        }
        for ((mut event, new), ids) in folders.into_iter().zip(ids) {
            if let Event::Listed(listing) = &mut event {
                let files = new.paths.into_iter().zip(new.stamps).zip(ids);
                let files = files.map(|((path, stamp), id)| {
                    let read = stamp.map(|stamp| (new.root.path.join(&path), (id, stamp)));
                    self.reads.extend(read);
                    Entry {
                        id,
                        root: new.root.id,
                        path,
                        stamp: None,
                        content: Content::Unread,
                        kept: Kept::default(),
                        presence: Presence::Found,
                    }
                });
                listing.added.extend(files);
            }
            if !emit(event) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Where to list a file that is gone while another one is in its place, as the index has only one
/// file for each path. Its identity makes the name one that no other file has.
pub(super) fn replaced(file: &Tracked, presence: Presence) -> Moved {
    let [name, extension] = [file.path.file_stem(), file.path.extension()];
    let mut path = name.unwrap_or_default().to_owned();
    path.push(format!(" (replaced #{})", file.id.0));
    if let Some(extension) = extension {
        path.push(".");
        path.push(extension);
    }
    Moved {
        file: file.id,
        root: file.root,
        path: file.path.with_file_name(path),
        presence,
    }
}

/// Whether a known file with this stamp can have other tags than when it was last read. `in_place`
/// tells whether it is still where it was then.
fn is_news(file: &Tracked, stamp: &Stamp, in_place: bool) -> bool {
    let known = file
        .stamp
        .filter(|known| stamp.continues(known) || in_place && stamp.seems_unchanged(known));
    // A failed read can succeed without a change the stamp would show, such as once the
    // permissions allow it.
    !file.readable || known.is_none()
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
