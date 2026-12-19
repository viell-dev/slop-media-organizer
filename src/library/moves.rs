//! Recognize files that were moved or renamed outside the app.

use std::{
    collections::{HashMap, HashSet},
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use super::{
    Presence, Result, Root, RootId, Stamp, Store,
    absence::{Absences, is_gone},
    store::Known,
};

/// The times of a file and of its copy on another drive can differ by less than this, as some
/// drives store only even seconds.
const ROUNDING_NS: u64 = 2_000_000_000;

/// A file at a path that the index does not know, with its stamp if that could be read.
pub(super) type New = (PathBuf, Option<Stamp>);

type Place<'a> = (&'a Path, &'a Stamp);

/// Find out which of the files in `new` are known ones that have moved, as the index of the new
/// file with the known one.
///
/// The moved file has to be gone from where it was, and no other file may match it, or it the new
/// one, so that copies and hard links are not taken for one another. A file that has changed as
/// well is a new one, as its inode number alone can be that of a deleted file.
pub(super) fn moved(store: &Store, roots: &[Root], new: &[New]) -> Result<Vec<(usize, Known)>> {
    let mut by_size = HashMap::<_, (Vec<(usize, Place<'_>)>, Vec<Known>)>::new();
    for (index, (path, stamp)) in new.iter().enumerate() {
        if let Some(stamp) = stamp {
            let (files, _) = by_size.entry(stamp.size).or_default();
            files.push((index, (path, stamp)));
        }
    }
    let sizes: HashSet<_> = by_size.keys().copied().collect();
    for known in store.known(|stamp| sizes.contains(&stamp.size))? {
        let (_, files) = by_size
            .get_mut(&known.stamp.size)
            .expect("one of the sizes");
        files.push(known);
    }
    let mut places = Places::new(roots);
    let mut moves = Vec::new();
    for (mut new, mut known) in by_size.into_values() {
        // The same file on its drive is certain, whatever else looks like it.
        for same in [is_file, is_copy] {
            let pairs = pairs(&new, &known, same);
            let pairs = pairs.filter(|(_, known)| places.left(known));
            let found: HashMap<_, _> = pairs.map(|(index, known)| (known.file.id, index)).collect();
            let done: HashSet<_> = found.values().copied().collect();
            new.retain(|(index, _)| !done.contains(index));
            let gone = known.extract_if(.., |known| found.contains_key(&known.file.id));
            moves.extend(gone.map(|known| (found[&known.file.id], known)));
        }
    }
    moves.sort_unstable_by_key(|(index, _)| *index);
    Ok(moves)
}

/// Whether a file is the known one on the same drive, possibly under another name.
fn is_file((_, new): Place<'_>, (_, known): Place<'_>) -> bool {
    new.continues(known)
}

/// Whether a file is the known one or a copy of it, as a move to another drive makes it.
fn is_copy((path, new): Place<'_>, (known_path, known): Place<'_>) -> bool {
    path.file_name() == known_path.file_name()
        && new.size == known.size
        && new.modified_ns.abs_diff(known.modified_ns) < ROUNDING_NS
}

/// The new and the known files that match each other and nothing else.
fn pairs<'a>(
    new: &'a [(usize, Place<'a>)],
    known: &'a [Known],
    same: fn(Place<'_>, Place<'_>) -> bool,
) -> impl Iterator<Item = (usize, &'a Known)> {
    let matches = move |file: &Place<'_>, known: &Known| same(*file, (&known.path, &known.stamp));
    new.iter().filter_map(move |(index, file)| {
        let one = only(known.iter().filter(|known| matches(file, known)))?;
        only(new.iter().filter(|(_, file)| matches(file, one)))?;
        Some((*index, one))
    })
}

/// The only item, if there is just one.
fn only<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.next().is_none().then_some(first)
}

/// Where files were, to tell whether they are still there.
struct Places<'a> {
    roots: &'a [Root],
    absences: HashMap<RootId, Absences<'a>>,
}

impl<'a> Places<'a> {
    fn new(roots: &'a [Root]) -> Self {
        Self {
            roots,
            absences: HashMap::new(),
        }
    }

    /// Whether a file is certainly no longer in its place. A drive that is not connected says
    /// nothing about its files.
    fn left(&mut self, known: &Known) -> bool {
        let Some(root) = self.roots.iter().find(|root| root.id == known.root) else {
            return false;
        };
        let path = root.path.join(&known.path);
        // A link to a file that is gone is still there itself.
        let there = fs::symlink_metadata(&path);
        if !there.is_err_and(|error| is_gone(&error)) {
            return false;
        }
        // The drive is connected if the nearest folder that is left is on it, also where that is
        // an empty library folder or one above it.
        let mut folders = path.ancestors().skip(1);
        let folder = folders.find_map(|folder| fs::metadata(folder).ok());
        folder.is_some_and(|folder| folder.dev() == known.stamp.device)
            || known.file.presence == Presence::Missing
            || {
                let absences = self.absences.entry(root.id);
                let absences = absences.or_insert_with(|| Absences::new(&root.path));
                absences.presence(&known.path) == Presence::Missing
            }
    }
}
