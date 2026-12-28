//! Tell which known file each file that a refresh found is, also when it was moved or renamed
//! outside the app.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs,
    hash::Hash,
    io,
    path::{Path, PathBuf},
};

use super::{
    Presence, Root, RootId, Stamp,
    absence::{Absences, is_gone},
    store::Tracked,
};
use crate::{disc, paths, stat::Stat, subtracks::SheetStamp};

/// A folder that was looked through.
pub(super) struct Scanned<'a> {
    pub root: &'a Root,
    /// The folder, relative to the library folder.
    pub folder: &'a Path,
    pub files: Vec<File>,
    /// Folders and entries that could not be listed, relative to the library folder.
    pub errors: Vec<(PathBuf, io::Error)>,
    /// Why the whole folder could not be looked through.
    pub failure: Option<io::Error>,
}

/// A file that was found.
pub(super) struct File {
    /// The path within the library folder.
    pub path: PathBuf,
    /// The stamp, if that could be read.
    pub stamp: Option<Stamp>,
    /// The CUE sheet beside it.
    pub sheet: Option<SheetStamp>,
    /// Which of the known files this is, as [`recognize`] finds out.
    pub known: Option<usize>,
}

/// What became of a known file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fate {
    /// It was found, in its place or in another one.
    Found,
    /// It was not found, and another known file is in its place.
    Replaced,
    /// It was not found, and neither was anything in its place.
    Absent,
}

/// What tells that a file can be a known one, whether or not it is.
pub(super) struct Familiar<'a> {
    places: HashSet<(RootId, &'a Path)>,
    /// The inode numbers, sizes and times.
    stamps: HashSet<(u64, u64, i64)>,
    /// The names and sizes.
    names: HashSet<(OsString, u64)>,
}

impl<'a> Familiar<'a> {
    pub(super) fn new(roots: &[Root], known: &'a [Tracked]) -> Self {
        let stamped = || known.iter().filter_map(|file| Some((file, file.stamp?)));
        let names = stamped().map(|(file, stamp)| (name(roots, file.root, &file.path), stamp.size));
        Self {
            places: known.iter().map(|file| (file.root, &*file.path)).collect(),
            stamps: stamped().map(|(_, stamp)| number(&stamp)).collect(),
            names: names.collect(),
        }
    }

    /// Whether [`recognize`] takes a file for a new one, whatever else is found. That goes by what
    /// it compares.
    pub(super) fn is_new(&self, root: &Root, path: &Path, stamp: &Stamp) -> bool {
        !self.places.contains(&(root.id, path))
            && !self.stamps.contains(&number(stamp))
            && !self
                .names
                .contains(&(name(std::slice::from_ref(root), root.id, path), stamp.size))
    }
}

/// What stays the same of a file that is moved on its drive.
fn number(stamp: &Stamp) -> (u64, u64, i64) {
    (stamp.inode, stamp.size, stamp.modified_ns)
}

/// What a file goes by. That can be the name of its library folder, or of the one around that.
fn name(roots: &[Root], root: RootId, path: &Path) -> OsString {
    let root = roots.iter().find(|known| known.id == root);
    let path = root.map_or_else(|| path.to_owned(), |root| root.path.join(path));
    disc::name(&path).to_owned()
}

/// Find out which known file each file is, and return what became of every known one. Also return
/// whether that could turn out differently if more folders were looked through.
///
/// What the index alone has for a file must not end up with another one, so a file that could be
/// several known ones, or the other way round, is a new file. These tell what a file is, in this
/// order:
///
/// 1. A file that is in its place with the inode number it had is the same, also when it changed.
///    One that was missing also needs its size and time, as it can be known by another path since.
/// 2. A file with the inode number, size and time of a known one that has left its place is that
///    one, also in the place of another. The inode number alone can be that of a deleted file, so
///    a file that was moved and has changed as well is a new one.
/// 3. A file that is in its place with the size and time it had is the same. The files of a network
///    share can get other inode numbers.
/// 4. A file with the name, size and time of a known one that is gone came from another drive. If
///    there is a file in the known one's place, either could be that one.
/// 5. Any other file in the place of a known one is that one, as many programs replace a file to
///    change it.
///
/// Where the numbers of drives tell that a file is on another drive than the known one was, 1 and 5
/// do not count. Nobody has changed that one, but its drive is away.
pub(super) fn recognize(
    roots: &[Root],
    scans: &mut [Scanned<'_>],
    known: &[Tracked],
) -> (Vec<Fate>, bool) {
    let files = scans.iter_mut().flat_map(|scan| {
        let root = scan.root.id;
        scan.files.iter_mut().map(move |file| (root, file))
    });
    let mut files = Recognition {
        files: files.collect(),
        known,
        fates: vec![Fate::Absent; known.len()],
        ambiguous: HashSet::new(),
        ambiguous_known: HashSet::new(),
        uncertain: false,
        places: Places::new(roots),
    };
    let others = files.take_in_place();
    files.take_moved(true);
    files.take_moved(false);
    files.take_replaced(&others, true);
    files.take_copied(&others);
    files.take_replaced(&others, false);
    files.uncertain |= files.fates.contains(&Fate::Replaced);
    (files.fates, files.uncertain)
}

/// The files that were found and the known ones, while they are being matched.
struct Recognition<'a> {
    files: Vec<(RootId, &'a mut File)>,
    known: &'a [Tracked],
    /// What became of each known file, as far as that is clear.
    fates: Vec<Fate>,
    /// The files that could be one of several known ones, or one of several files that could be
    /// the same known one.
    ambiguous: HashSet<usize>,
    /// The known files that these could be.
    ambiguous_known: HashSet<usize>,
    /// Whether a file in another folder could change what was found out.
    uncertain: bool,
    places: Places<'a>,
}

impl<'a> Recognition<'a> {
    fn take(&mut self, file: usize, known: usize) {
        self.files[file].1.known = Some(known);
        self.fates[known] = Fate::Found;
    }

    /// Take the files that have not left their places. Return the other files in the places of
    /// known ones, with these.
    fn take_in_place(&mut self) -> Vec<(usize, usize)> {
        let places = self.known.iter().enumerate();
        let places = places.map(|(index, known)| ((known.root, known.path.as_path()), index));
        let places: HashMap<_, _> = places.collect();
        let files = self.files.iter().enumerate();
        let files = files.filter_map(|(index, (root, file))| {
            Some((index, *places.get(&(*root, file.path.as_path()))?))
        });
        let (same, others): (Vec<_>, Vec<_>) = files.partition(|&(file, known)| {
            // A file whose stamp cannot be read now has not become another one.
            let Some(stamp) = self.files[file].1.stamp else {
                return true;
            };
            if self.is_elsewhere(file, known) {
                return false;
            }
            let known = &self.known[known];
            known.stamp.is_some_and(|old| match known.presence {
                Presence::Missing => stamp.continues(&old),
                _ => stamp.inode == old.inode,
            })
        });
        for (file, known) in same {
            self.take(file, known);
        }
        for &(_, known) in &others {
            self.fates[known] = Fate::Replaced;
        }
        others
    }

    /// Take the files that have another path on their drive, which can be that of another known
    /// file. A file and the links to it have the same stamp, so `named` first takes those that have
    /// kept their names, as in a folder that was moved.
    fn take_moved(&mut self, named: bool) {
        let alike = self.alike(|_, path, stamp| {
            let name = path.file_name().filter(|_| named);
            (number(stamp), name)
        });
        for (new, mut old) in alike {
            old.retain(|&known| self.is_free(known, Places::left));
            match (&new[..], &old[..]) {
                (_, []) => {}
                ([file], [known]) => {
                    self.take(*file, *known);
                    self.uncertain = true;
                }
                _ if named => {}
                _ => {
                    self.ambiguous.extend(new);
                    self.ambiguous_known.extend(old);
                    self.uncertain = true;
                }
            }
        }
    }

    /// Take the files in the places of known ones that were not found elsewhere, either those that
    /// are `unchanged` or any.
    fn take_replaced(&mut self, others: &[(usize, usize)], unchanged: bool) {
        for &(file, known) in others {
            // Nothing tells where a file could be that has not been read.
            let same = self.known[known].stamp.is_none() || self.is_copy(file, known);
            if (same || !unchanged && !self.is_elsewhere(file, known))
                && self.files[file].1.known.is_none()
                && self.fates[known] == Fate::Replaced
                && !self.ambiguous.contains(&file)
                && !self.ambiguous_known.contains(&known)
            {
                self.take(file, known);
                self.uncertain |= !same;
            }
        }
    }

    /// Whether a known file can be one that was found in another place. `left` tells whether it
    /// has certainly left its own if nothing was found there.
    fn is_free(&mut self, known: usize, left: fn(&mut Places<'a>, &Tracked) -> bool) -> bool {
        !self.ambiguous_known.contains(&known)
            && match self.fates[known] {
                Fate::Found => false,
                Fate::Replaced => true,
                Fate::Absent => left(&mut self.places, &self.known[known]),
            }
    }

    /// Take the files that have come from another drive. `others` are the files that were found in
    /// the places of known ones.
    fn take_copied(&mut self, others: &[(usize, usize)]) {
        let others = others
            .iter()
            .filter(|(file, _)| self.files[*file].1.known.is_none());
        let replaced: HashSet<_> = others.map(|&(_, known)| known).collect();
        let roots = self.places.roots;
        for (new, old) in self.alike(|root, path, stamp| (name(roots, root, path), stamp.size)) {
            for &known in &old {
                let copies = new.iter().filter(|&&file| self.is_copy(file, known));
                let copies: Vec<_> = copies.copied().collect();
                // A copy can be one of another known file, which may still be there.
                let mut several = old.iter().filter(|&&other| other != known);
                if copies.is_empty()
                    || several.any(|&other| copies.iter().any(|&file| self.is_copy(file, other)))
                    || !self.is_free(known, Places::gone)
                {
                    continue;
                }
                if replaced.contains(&known) {
                    self.ambiguous.extend(copies);
                    self.ambiguous_known.insert(known);
                } else if let [file] = copies[..]
                    && !self.ambiguous.contains(&file)
                {
                    self.take(file, known);
                } else {
                    continue;
                }
                self.uncertain = true;
            }
        }
    }

    /// Whether a file is on another drive than a known one was, and no copy of it either.
    fn is_elsewhere(&self, file: usize, known: usize) -> bool {
        let stamps = self.files[file].1.stamp.zip(self.known[known].stamp);
        stamps.is_some_and(|(new, old)| new.is_elsewhere(&old))
    }

    /// Whether a file has the size and time of a known one.
    fn is_copy(&self, file: usize, known: usize) -> bool {
        let stamps = self.files[file].1.stamp.zip(self.known[known].stamp);
        stamps.is_some_and(|(new, old)| new.is_copy(&old))
    }

    /// The files that are none of the known ones so far, and all known files that have the same
    /// `key` as one of them, as indexes.
    fn alike<'s, Key: Eq + Hash>(
        &'s self,
        key: impl Fn(RootId, &'s Path, &Stamp) -> Key,
    ) -> Vec<(Vec<usize>, Vec<usize>)> {
        let mut by_key = HashMap::<_, (Vec<_>, Vec<_>)>::new();
        for (index, (root, file)) in self.files.iter().enumerate() {
            if let (None, Some(stamp)) = (file.known, &file.stamp) {
                let (files, _) = by_key.entry(key(*root, &file.path, stamp)).or_default();
                files.push(index);
            }
        }
        if !by_key.is_empty() {
            for (index, file) in self.known.iter().enumerate() {
                if let Some(stamp) = &file.stamp
                    && let Some((_, known)) = by_key.get_mut(&key(file.root, &file.path, stamp))
                {
                    known.push(index);
                }
            }
        }
        by_key.into_values().collect()
    }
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

    /// Whether a file is certainly no longer in its place, where another one may be.
    fn left(&mut self, known: &Tracked) -> bool {
        let root = self.root(known);
        let now = root.and_then(|root| Stamp::of(&root.path.join(&known.path)).ok());
        match (known.stamp, now) {
            (Some(stamp), Some(now)) if now.inode == stamp.inode => {
                root.is_some_and(|root| paths::has_other_case(&root.path, &known.path))
            }
            (Some(_), Some(_)) => true,
            _ => self.gone(known),
        }
    }

    fn root(&self, known: &Tracked) -> Option<&'a Root> {
        self.roots.iter().find(|root| root.id == known.root)
    }

    /// Whether a file is certainly gone, with nothing in its place. A drive that is not connected
    /// says nothing about its files.
    fn gone(&mut self, known: &Tracked) -> bool {
        let (Some(root), Some(stamp)) = (self.root(known), known.stamp) else {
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
        let folder = folders.find_map(|folder| Stat::at(folder).ok());
        folder.is_some_and(|folder| folder.id.0 == stamp.device)
            || known.presence == Presence::Missing
            || {
                let absences = self.absences.entry(root.id);
                let absences = absences.or_insert_with(|| Absences::new(&root.path));
                absences.presence(&known.path, known.stamp) == Presence::Missing
            }
    }
}
