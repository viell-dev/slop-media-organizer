//! Reconcile scans with the index and read changed files in batches.

mod reading;

use std::{
    collections::{HashMap, HashSet},
    io,
    num::NonZeroUsize,
    panic,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel},
    },
    thread::{self, ScopedJoinHandle},
    time::{Duration, Instant},
};

use super::{
    Content, Edited, Entry, Error, FileId, Presence, Result, Root, RootId, Stamp, Store, Update,
    absence::{Absences, is_gone},
    moves::{Familiar, Fate, File, Scanned, recognize},
    store::{Tracked, let_others_write},
};
use crate::{
    folder::{self, Errors, Media, file_key, path_key},
    paths,
    tags::{self, Kept, Version},
};

pub(super) use reading::read_batches;
use reading::{BATCH_TIME, More, Reader};

/// When to list new files while others are still being looked for, and which ones to read then.
#[derive(Clone, Copy, Debug)]
pub(super) struct Pace {
    /// How long a scan takes at least before that. After a shorter one, all files are listed at once.
    pub first: Duration,
    /// How much time there is between two times, as each costs the window some work.
    pub next: Duration,
    /// How many of the files are read before the scan has ended, to fill the first pages of the list.
    /// Reading all of them would make the scan take several times as long on a network share.
    pub early: usize,
}

const PACE: Pace = Pace {
    first: Duration::from_millis(250),
    next: Duration::from_secs(1),
    early: 256,
};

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

/// Changes found by scanning one folder.
#[derive(Debug)]
pub struct Listing {
    /// Library folder that was scanned or that contains the scanned folder.
    pub root: RootId,
    /// The scanned folder, relative to the library folder.
    pub folder: PathBuf,
    /// Newly indexed files, still unread. Those of an [`Event::Found`] are not among them.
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
    /// The refresh is looking through this library folder now, or a folder in it. This comes only if
    /// looking takes long, and not for a folder that is done before the next look.
    Looking(RootId),
    /// The app has made these files, and the index has more for them than is in them. The refresh that
    /// follows reads them.
    Added(Vec<Entry>),
    /// These files are new. This comes while the refresh still looks for others, if that takes long.
    /// It only reads the first few before that has ended.
    Found(Vec<Entry>),
    /// A folder has been looked through, and what was found there has been committed.
    Listed(Listing),
    /// The results of these reads have been committed.
    Read(Vec<(FileId, Stamp, Content)>),
    /// What the index has for these files beside what is in them: for all of a [`reread`], and for
    /// those of which this version of the app reads more than the one before. This comes before the
    /// [`Event::Read`] with them.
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

/// Look through all folders, read files and commit what was found. New and changed files are read,
/// and those whose last read failed.
///
/// If looking takes long, files that can only be new are listed meanwhile, and the first of them are
/// read. All others wait for the end of that, as only then it is certain what became of the known
/// files.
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
    emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    refresh_at(PACE, store, what, threads, stop, emit)
}

/// Refresh as [`refresh`] does, and list files at this pace while looking for others.
pub(super) fn refresh_at(
    pace: Pace,
    store: &mut Store,
    what: &Refresh,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    let emit = |event| {
        let_others_write();
        emit(event)
    };
    let roots = store.roots()?;
    let known = store.tracked()?;
    let asked = match &what.folders {
        None => whole(&roots),
        Some(folders) => chosen(&roots, folders),
    };
    let familiar = Familiar::new(&roots, &known);
    let ended = AtomicBool::new(false);
    let stopped = || stop.load(Ordering::Relaxed) || ended.load(Ordering::Relaxed);
    let (sender, found) = channel();
    thread::scope(|scope| {
        let scan = || {
            // The other end hears of the end of the scan when this is gone.
            let sender = sender;
            // Nobody takes these after a refresh that was stopped.
            let entered = |root| drop(sender.send(Seen::Folder(root)));
            scan_all(&asked, &known, &stopped, entered, |root, path, stamp| {
                if familiar.is_new(root, path, &stamp) {
                    let _ = sender.send(Seen::New(root, path.to_owned(), stamp));
                }
            })
        };
        let scanner = thread::Builder::new()
            .name("library scan".into())
            .spawn_scoped(scope, scan)
            .expect("start the scan thread");
        let start = Instant::now();
        let mut running = Running {
            store,
            emit,
            what,
            roots: &roots,
            known: &known,
            asked: &asked,
            stopped: &stopped,
            scanner: Some(scanner),
            found,
            start,
            entered: None,
            waiting: Vec::new(),
            listed: HashSet::new(),
            unread: Vec::new(),
            pace,
            due: start.checked_add(pace.first),
            missing: Vec::new(),
        };
        let result = match reading::read(&mut running, threads, stop) {
            Ok(true) => running.finish(),
            result => result.map(|_| ()),
        };
        // The scan may still go on.
        ended.store(true, Ordering::Relaxed);
        result
    })
}

/// What the thread that looks through the folders tells while it does.
enum Seen<'a> {
    /// It goes on with this library folder, or a folder in it.
    Folder(&'a Root),
    /// This file can only be new.
    New(&'a Root, PathBuf, Stamp),
}

/// A refresh while folders are looked through and files are read.
struct Running<'a, 'scope, Emit, Stopped> {
    store: &'a mut Store,
    emit: Emit,
    what: &'a Refresh,
    roots: &'a [Root],
    /// The files that were known at the start.
    known: &'a [Tracked],
    asked: &'a [(&'a Root, &'a Path)],
    stopped: &'a Stopped,
    /// The thread that looks through the folders, until its result was taken.
    scanner: Option<ScopedJoinHandle<'scope, Option<Vec<Scanned<'a>>>>>,
    found: Receiver<Seen<'a>>,
    start: Instant,
    /// The library folder that it is at, until that was told.
    entered: Option<RootId>,
    /// The files that it has found so far and that can only be new, and that are still to be listed.
    waiting: Vec<(&'a Root, PathBuf, Stamp)>,
    listed: HashSet<(RootId, PathBuf)>,
    /// Those of the listed files that are to be read once the scan has ended.
    unread: Vec<(PathBuf, (FileId, Stamp))>,
    pace: Pace,
    /// When to list files the next time, if that is ever.
    due: Option<Instant>,
    /// The missing files of the folders to refresh.
    missing: Vec<FileId>,
}

impl<Emit, Stopped> Reader for Running<'_, '_, Emit, Stopped>
where
    Emit: FnMut(Event) -> bool,
    Stopped: Fn() -> bool + Sync,
{
    type File = (FileId, Stamp);
    type Error = Error;

    fn more(&mut self, idle: bool) -> Result<More<Self::File>> {
        if self.scanner.is_none() {
            return Ok(More::End);
        }
        let complete = self.hear(idle);
        if self.start.elapsed() >= self.pace.first
            && let Some(root) = self.entered.take()
            && !(self.emit)(Event::Looking(root))
        {
            return Ok(More::Stop);
        }
        if !self.waiting.is_empty() && self.due.is_some_and(|due| due <= Instant::now()) {
            return self.list();
        }
        if !complete {
            return Ok(More::Files(Vec::new()));
        }
        let scans = self.scanner.take().map(ScopedJoinHandle::join);
        match scans.transpose() {
            Ok(Some(Some(scans))) => self.settle(scans),
            Ok(_) => Ok(More::Stop),
            Err(reason) => panic::resume_unwind(reason),
        }
    }

    fn take(&mut self, batch: Vec<(Self::File, Content)>) -> Result<bool> {
        record_read(self.store, batch, &mut self.emit)
    }
}

impl<'a, Emit, Stopped> Running<'a, '_, Emit, Stopped>
where
    Emit: FnMut(Event) -> bool,
    Stopped: Fn() -> bool + Sync,
{
    /// Take what the scan has found, and `wait` a moment for more. Return whether that was all.
    fn hear(&mut self, wait: bool) -> bool {
        let end = Instant::now() + BATCH_TIME;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let seen = if wait {
                self.found.recv_timeout(left)
            } else {
                self.found.try_recv().map_err(|error| match error {
                    TryRecvError::Empty => RecvTimeoutError::Timeout,
                    TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
                })
            };
            match seen {
                Ok(Seen::Folder(root)) => self.entered = Some(root.id),
                Ok(Seen::New(root, path, stamp)) => self.waiting.push((root, path, stamp)),
                Err(RecvTimeoutError::Timeout) => return false,
                Err(RecvTimeoutError::Disconnected) => return true,
            }
            if left.is_zero() {
                return false;
            }
        }
    }

    /// List the files that have been found so far, and have the first ones read.
    fn list(&mut self) -> Result<More<(FileId, Stamp)>> {
        let early = self.pace.early.saturating_sub(self.listed.len());
        let mut folders = Vec::<New<'_>>::new();
        for (root, path, stamp) in self.waiting.drain(..) {
            self.listed.insert((root.id, path.clone()));
            // The scan goes through one library folder after the other.
            if folders.last().is_none_or(|new| new.root.id != root.id) {
                folders.push(New::none(root));
            }
            if let Some(new) = folders.last_mut() {
                new.paths.push(path);
                new.stamps.push(Some(stamp));
            }
        }
        let new = folders.iter().map(|new| (new.root.id, &new.paths[..]));
        let ids = self.store.record_found(&[], &[], &[], new)?;
        let mut reads = Vec::new();
        let folders = folders.into_iter().zip(ids);
        let entries = folders.flat_map(|(new, ids)| new.entries(ids, &mut reads));
        let entries = entries.collect();
        self.unread.extend(reads.drain(early.min(reads.len())..));
        self.due = Instant::now().checked_add(self.pace.next);
        Ok(if (self.emit)(Event::Found(entries)) {
            More::Files(reads)
        } else {
            More::Stop
        })
    }

    /// Commit what the scan has found beside the files that are listed already, and have files read.
    fn settle(&mut self, mut scans: Vec<Scanned<'a>>) -> Result<More<(FileId, Stamp)>> {
        let (what, known) = (self.what, self.known);
        self.leave_out_listed(&mut scans);
        let (mut fates, uncertain) = recognize(self.roots, &mut scans, known);
        // A file that is not in its folder may have moved to one that was not asked for.
        let forgets = || {
            let mut absent = known.iter().zip(&fates);
            let forgets = absent.any(|(file, fate)| {
                *fate == Fate::Absent && is_in(self.asked, file.root, &file.path)
            });
            what.remove_missing && forgets
        };
        if what.folders.is_some() && (uncertain || forgets()) {
            let every = scan_all(
                &whole(self.roots),
                known,
                self.stopped,
                |_| {},
                |_, _, _| {},
            );
            let Some(every) = every else {
                return Ok(More::Stop);
            };
            scans = every;
            self.leave_out_listed(&mut scans);
            (fates, _) = recognize(self.roots, &mut scans, known);
        }
        let mut found = Found {
            known,
            fates: &fates,
            what,
            asked: self.asked,
            stopped: self.stopped,
            moved: Vec::new(),
            presences: Vec::new(),
            renumbered: Vec::new(),
            reads: Vec::new(),
            missing: Vec::new(),
        };
        let folders = scans.into_iter().map(|scan| found.list(scan));
        let Some(folders) = folders.collect::<Option<Vec<_>>>() else {
            return Ok(More::Stop);
        };
        let go_on = found.commit(self.store, folders, &mut self.emit)?;
        self.missing = found.missing;
        let mut reads = std::mem::take(&mut self.unread);
        reads.append(&mut found.reads);
        Ok(if go_on {
            More::Files(reads)
        } else {
            More::Stop
        })
    }

    fn leave_out_listed(&self, scans: &mut [Scanned<'_>]) {
        for scan in scans {
            let root = scan.root.id;
            // The set needs a path of its own to look one up.
            let mut key = (root, PathBuf::new());
            scan.files.retain_mut(|file| {
                key.1 = std::mem::take(&mut file.path);
                let listed = self.listed.contains(&key);
                file.path = std::mem::take(&mut key.1);
                !listed
            });
        }
    }

    /// Forget missing files if that was asked for, once all others have been read.
    fn finish(&mut self) -> Result<()> {
        if self.what.remove_missing && !self.missing.is_empty() {
            let (forgotten, spared) = self.store.forget_unless_kept(&self.missing)?;
            if !(self.emit)(Event::Forgotten(forgotten))
                || !spared.is_empty() && !(self.emit)(Event::Spared(spared))
            {
                return Ok(());
            }
        }
        (self.emit)(Event::Finished);
        Ok(())
    }
}

/// All library folders with everything in them.
fn whole(roots: &[Root]) -> Vec<(&Root, &Path)> {
    roots.iter().map(|root| (root, Path::new(""))).collect()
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

/// Look through folders. Pass the library folder of each to `entered` before that, and each file with
/// its stamp to `found` as soon as that is known. Returns `None` if that was `stopped`.
fn scan_all<'a>(
    folders: &[(&'a Root, &'a Path)],
    known: &[Tracked],
    stopped: &(impl Fn() -> bool + Sync),
    entered: impl Fn(&'a Root),
    mut found: impl FnMut(&'a Root, &Path, Stamp),
) -> Option<Vec<Scanned<'a>>> {
    let stamps = known.iter().filter(|file| tags::is_unclear(&file.path));
    let stamps = stamps.filter_map(|file| Some(((file.root, file.path.as_path()), file.stamp?)));
    let stamps: HashMap<_, _> = stamps.collect();
    let scan = |&(root, folder): &(&'a Root, &'a Path)| {
        entered(root);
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
        let take = |file: Media| {
            if stopped() {
                return;
            }
            let Media {
                path,
                version,
                sheet,
            } = file;
            let version = version.map_or_else(|| Version::at(&root.path.join(&path)), Ok);
            let stamp = match version.and_then(|version| Stamp::of_version(&version)) {
                Ok(stamp) => {
                    found(root, &path, stamp);
                    Some(stamp)
                }
                Err(error) => {
                    scanned.errors.push((path.clone(), error));
                    None
                }
            };
            scanned.files.push(File {
                path,
                stamp,
                sheet,
                known: None,
            });
        };
        let errors = scan(root, folder, unchanged, stopped, take);
        if stopped() {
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
    stopped: impl Fn() -> bool,
    mut take: impl FnMut(Media),
) -> io::Result<Option<Errors>> {
    let whole = folder.as_os_str().is_empty();
    let within = |path: PathBuf| if whole { path } else { folder.join(path) };
    let errors = folder::walk(
        &root.folder(folder),
        true,
        &[],
        |path| {
            let _ = crate::pending::clean(path);
        },
        |path| unchanged(&folder.join(path)),
        stopped,
        |file| {
            let path = within(file.path);
            take(Media { path, ..file });
        },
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
    let mut emit = |event| {
        let_others_write();
        emit(event)
    };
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
    let read = read_batches(reads, threads, stop, |batch| {
        record_read(store, batch, &mut emit)
    })?;
    if read && !replaced.is_empty() {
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

impl<'a> New<'a> {
    fn none(root: &'a Root) -> Self {
        Self {
            root,
            paths: Vec::new(),
            stamps: Vec::new(),
        }
    }

    /// The entries of these files, given the identities that they got in the index. Those that can
    /// be read are added to `reads`.
    fn entries(self, ids: Vec<FileId>, reads: &mut Vec<ToRead>) -> Vec<Entry> {
        let files = self.paths.into_iter().zip(self.stamps).zip(ids);
        let files = files.map(|((path, stamp), id)| {
            reads.extend(stamp.map(|stamp| (self.root.path.join(&path), (id, stamp))));
            Entry {
                id,
                root: self.root.id,
                path,
                stamp: None,
                content: Content::Unread,
                kept: Kept::default(),
                presence: Presence::Found,
                within: None,
            }
        });
        files.collect()
    }
}

/// Collects what the index is to learn from looking through folders.
struct Found<'a, Stopped> {
    known: &'a [Tracked],
    /// What became of each known file.
    fates: &'a [Fate],
    what: &'a Refresh,
    /// The folders that are to be refreshed. Others were only looked through as well.
    asked: &'a [(&'a Root, &'a Path)],
    stopped: &'a Stopped,
    moved: Vec<Moved>,
    presences: Vec<(FileId, Presence)>,
    /// The files of which only the number has changed.
    renumbered: Vec<(FileId, Stamp)>,
    /// The files to read. New ones follow when they have an identity.
    reads: Vec<ToRead>,
    /// The missing files of the folders to refresh.
    missing: Vec<FileId>,
}

impl<Stopped: Fn() -> bool> Found<'_, Stopped> {
    /// Take what was found in a folder, and return the event that tells about it with the new
    /// files, which it does not list yet. Returns `None` if the refresh was stopped.
    fn list<'s>(&mut self, scan: Scanned<'s>) -> Option<(Event, New<'s>)> {
        let (root, folder) = (scan.root, scan.folder);
        let mut absences = Absences::new(&root.path);
        let failed: HashSet<_> = scan.errors.iter().map(|(path, _)| path.as_path()).collect();
        let mut changed = Vec::new();
        let mut new = Vec::new();
        let mut to_read = 0;
        for file in scan.files {
            let File {
                path,
                stamp,
                sheet,
                known,
            } = file;
            let reread = self.what.reread && is_in(self.asked, root.id, &path);
            let Some(known) = known.map(|known| &self.known[known]) else {
                to_read += usize::from(stamp.is_some());
                new.push((path, stamp));
                continue;
            };
            let in_place = (known.root, &known.path) == (root.id, &path);
            if let Some(stamp) = stamp {
                if reread || known.sheet != sheet || is_news(known, &stamp, in_place) {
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
            if (self.stopped)() {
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
                listing.added = new.entries(ids, &mut self.reads);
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

/// Commit what was read before reporting it. A sheet that could not be read keeps the text that is
/// known. Return whether to go on.
fn record_read(
    store: &mut Store,
    mut batch: Vec<((FileId, Stamp), Content)>,
    emit: &mut impl FnMut(Event) -> bool,
) -> Result<bool> {
    for ((file, _), content) in &mut batch {
        let sheet = content.info().and_then(|info| info.sheet.as_ref());
        if sheet.is_some_and(|sheet| sheet.problem.is_some()) {
            let known = store.sheet_text(*file)?;
            let sheet = content.info_mut().and_then(|info| info.sheet.as_mut());
            sheet.expect("it was there").text = known;
        }
    }
    let updates: Vec<_> = batch
        .iter()
        .map(|((id, stamp), content)| Update::Read {
            id: *id,
            stamp: *stamp,
            content,
        })
        .collect();
    let followed = store.apply(&updates)?;
    if !followed.is_empty() && !emit(Event::Kept(store.kept(&followed)?)) {
        return Ok(false);
    }
    let batch = batch.into_iter();
    let batch = batch.map(|((id, stamp), content)| (id, stamp, content));
    Ok(emit(Event::Read(batch.collect())))
}
