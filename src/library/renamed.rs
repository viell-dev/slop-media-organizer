//! Have the index follow files that the app has renamed, moved or copied.

use std::{
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant, SystemTime},
};

use super::{
    Content, Entry, Event, FileId, Moved, Presence, Refresh, Result, Root, RootId, Stamp, Store,
    Update,
    absence::is_gone,
    refresh::{refresh, replaced},
    store::Tracked,
};
use crate::{mounts, paths, tags::Kept};

/// How long to look for copies before the library gets those. An app that closes waits only as long as
/// it hears of some.
const PART: Duration = Duration::from_secs(1);

/// A file that the app has given another path, or copied.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Renamed {
    /// Its full path before, which it still has if this is a copy.
    pub from: PathBuf,
    /// Its full path now, or that of the copy.
    pub to: PathBuf,
    /// What only the index had for it.
    pub kept: Kept,
}

/// What the app has done with files.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RenamedFiles {
    /// The files with their new paths.
    pub files: Vec<Renamed>,
    /// Whether these are copies.
    pub copies: bool,
    /// Files that it has deleted.
    pub deleted: Vec<PathBuf>,
    /// When the files had their new paths.
    pub when: Option<SystemTime>,
}

/// The library folder that has a path, with the rest of the path.
pub(super) fn place<'a>(roots: &[Root], path: &'a Path) -> Option<(RootId, &'a Path)> {
    let within = |root: &Root| Some((root.id, paths::within(path, &root.path)?));
    roots.iter().find_map(within)
}

/// Whether the index has a file where it is now. This can be the second time that it follows, after
/// a crash, when other files have the old paths already.
fn is_there(known: &Tracked, path: &Path) -> bool {
    let stamp = Stamp::of(path).ok().zip(known.stamp);
    stamp.is_some_and(|(stamp, known)| stamp.continues(&known))
}

/// Whether the app has renamed another file than the one that the index has, as another drive has
/// got the letter of that one's drive since.
fn is_other(known: &Tracked, Renamed { from, to, .. }: &Renamed) -> bool {
    // The folder that the file was in can be gone by now.
    let drive = from.ancestors().skip(1).find_map(mounts::number);
    let stamps = Stamp::of(to).ok().zip(known.stamp).zip(drive);
    stamps.is_some_and(|((stamp, known), device)| Stamp { device, ..stamp }.is_elsewhere(&known))
}

/// Have the index follow renames that have happened, and commit that.
///
/// Files keep their identity while they are in a library folder, and the index forgets those that
/// are in none any more. The folders that files have come to are refreshed, which adds copies and
/// files from elsewhere. They get what only the index had for the originals. The events are those
/// of a [`refresh`].
///
/// To `stop` this ends the refresh, after which a later one can find the files. Copies have their
/// values before it begins, as it can take long on a network drive. Files that come from elsewhere
/// have them only after it, so nothing may stop those.
///
/// # Errors
/// Returns an error if SQLite cannot read or update the index.
pub fn follow(
    store: &mut Store,
    renames: &RenamedFiles,
    threads: NonZeroUsize,
    stop: &AtomicBool,
    mut emit: impl FnMut(Event) -> bool,
) -> Result<()> {
    let roots = store.roots()?;
    let known = store.tracked()?;
    let places = known
        .iter()
        .map(|file| ((file.root, file.path.as_path()), file));
    let places: HashMap<_, _> = places.collect();
    let find = |path: &Path| places.get(&place(&roots, path)?).copied();

    let mut moved = Vec::new();
    let mut gone = Vec::new();
    for renamed in renames.files.iter().filter(|_| !renames.copies) {
        let Renamed { from, to, .. } = renamed;
        let known = find(from).filter(|file| !is_there(file, from) && !is_other(file, renamed));
        let Some(file) = known else {
            continue;
        };
        match place(&roots, to) {
            Some((root, path)) => moved.push(Moved {
                file: file.id,
                root,
                path: path.to_owned(),
                presence: Presence::Found,
            }),
            None => gone.push(file.id),
        }
    }
    gone.extend(
        renames
            .deleted
            .iter()
            .filter_map(|path| Some(find(path)?.id)),
    );
    make_room(&places, &mut moved, &gone);
    if !moved.is_empty() {
        store.record_found(&moved, &[], &[], std::iter::empty())?;
        if !emit(Event::Moved(moved)) {
            return Ok(());
        }
    }
    if !gone.is_empty() {
        let updates: Vec<_> = gone.iter().map(|file| Update::Remove(*file)).collect();
        store.apply(&updates)?;
        if !emit(Event::Forgotten(gone)) {
            return Ok(());
        }
    }

    if renames.copies && !add_copies(store, &roots, renames, &mut emit)? {
        return Ok(());
    }

    let folders = renames.files.iter().filter_map(|file| {
        let (root, folder) = place(&roots, file.to.parent()?)?;
        Some((root, folder.to_owned()))
    });
    let folders: HashSet<_> = folders.collect();
    let what = Refresh {
        folders: Some(folders.into_iter().collect()),
        ..Refresh::default()
    };
    let mut finished = false;
    refresh(store, &what, threads, stop, |event| {
        finished = matches!(event, Event::Finished);
        finished || emit(event)
    })?;
    if finished && (renames.copies || give_kept(store, &roots, renames, &mut emit)?) {
        emit(Event::Finished);
    }
    Ok(())
}

/// Give copies their values, for which the index gets those that it does not have yet. Another file
/// that had the path of one makes room and keeps what the index has for it, as it can turn up under
/// another name. Returns whether to go on.
fn add_copies(
    store: &mut Store,
    roots: &[Root],
    renames: &RenamedFiles,
    emit: &mut impl FnMut(Event) -> bool,
) -> Result<bool> {
    let mut copies = renames.files.iter().peekable();
    while copies.peek().is_some() {
        let began = Instant::now();
        let mut moved = Vec::new();
        let mut files = Vec::new();
        while let Some(Renamed { to, kept, .. }) = copies.next_if(|_| began.elapsed() < PART) {
            let Some((root, path)) = place(roots, to) else {
                continue;
            };
            // On Windows, a path can have slashes of both kinds, and the index has those of a refresh.
            let path: PathBuf = path.components().collect();
            let known = store.tracked_at(root, &path)?;
            let ids: Vec<_> = known.iter().map(|known| known.id).collect();
            let values = store.kept(&ids)?;
            if kept.is_empty() && values.iter().all(|(_, values)| values.is_empty()) {
                continue;
            }
            let stamp = match Stamp::of(to) {
                Err(error) if is_gone(&error) => continue,
                stamp => stamp.ok(),
            };
            if let Some(known) = known {
                // The index can have the copy itself, if it follows for the second time.
                let same = stamp.zip(known.stamp);
                if same.is_some_and(|(stamp, known)| stamp.continues(&known)) {
                    continue;
                }
                moved.push(replaced(&known, Presence::Missing));
            }
            files.push((root, path, stamp, kept));
        }
        if files.is_empty() {
            continue;
        }
        let ids = store.add_with(&files, &moved)?;
        let files = files.into_iter().zip(ids);
        let added = files.map(|((root, path, stamp, kept), id)| Entry {
            id,
            root,
            path,
            stamp,
            content: Content::Unread,
            kept: kept.clone(),
            presence: Presence::Found,
            within: None,
        });
        let added = Event::Added(added.collect());
        if !moved.is_empty() && !emit(Event::Moved(moved)) || !emit(added) {
            return Ok(false);
        }
    }
    give_kept(store, roots, renames, emit)
}

/// Have files that are gone make room for those that have their paths now.
fn make_room(places: &HashMap<(RootId, &Path), &Tracked>, moved: &mut Vec<Moved>, gone: &[FileId]) {
    let leaving: HashSet<_> = moved
        .iter()
        .map(|moved| moved.file)
        .chain(gone.iter().copied())
        .collect();
    let old = moved
        .iter()
        .filter_map(|moved| places.get(&(moved.root, moved.path.as_path())));
    let old = old.filter(|file| !leaving.contains(&file.id));
    let old: Vec<_> = old.map(|file| replaced(file, Presence::Missing)).collect();
    moved.extend(old);
}

/// Keep for the files that are new to the index what it had for the originals. Those that were in a
/// library folder before are not new, and have what the user has left them by now. Returns whether to
/// go on.
fn give_kept(
    store: &mut Store,
    roots: &[Root],
    renames: &RenamedFiles,
    emit: &mut impl FnMut(Event) -> bool,
) -> Result<bool> {
    let is_new = |file: &&Renamed| renames.copies || place(roots, &file.from).is_none();
    let files = renames.files.iter().filter(is_new);
    let files = files.filter(|file| !file.kept.is_empty());
    let files: Vec<_> = files
        .filter_map(|file| Some((place(roots, &file.to)?, &file.kept)))
        .collect();
    if files.is_empty() {
        return Ok(true);
    }
    let known = store.tracked()?;
    let known = known
        .iter()
        .map(|file| ((file.root, file.path.as_path()), file.id));
    let known: HashMap<_, _> = known.collect();
    let files = files.into_iter();
    let files = files.filter_map(|(place, kept)| Some((*known.get(&place)?, kept)));
    let mut files: Vec<_> = files.collect();
    let ids: Vec<_> = files.iter().map(|(file, _)| *file).collect();
    let having = store.kept(&ids)?;
    let having = having.iter().filter(|(_, kept)| !kept.is_empty());
    let having: HashSet<_> = having.map(|(file, _)| *file).collect();
    files.retain(|(file, _)| !having.contains(file));
    store.keep(&files)?;
    let files: Vec<_> = files.into_iter().map(|(file, _)| file).collect();
    Ok(files.is_empty() || emit(Event::Kept(store.kept(&files)?)))
}
