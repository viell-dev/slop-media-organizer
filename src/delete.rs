//! Deleting files and folders, for good or by moving them to the trash.
//!
//! What is deleted is found first, so that the user knows what goes. Nothing is deleted for good that
//! was not found then: neither what comes into a folder after that, nor what takes the place of a file
//! or of a folder on the way to it.

#[cfg_attr(windows, path = "delete/windows.rs")]
#[cfg_attr(not(windows), path = "delete/unix.rs")]
mod system;

use std::{
    collections::HashSet,
    ffi::OsString,
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) use system::remove_folder;

use crate::{
    disc,
    folder::is_media,
    issues::access_reason,
    mounts,
    stat::{
        Stat,
        listing::{self, Drive, list},
    },
    tags::{Container, Version},
    tr,
};

/// What the user wants to delete.
#[derive(Clone, Debug)]
pub enum What {
    /// Files by themselves. The index of a disc in a folder stands for the whole disc.
    Files {
        /// Their paths, each with the versions that the app knows of the file. Without any, whatever
        /// is there is the file.
        files: Vec<(PathBuf, Vec<Version>)>,
        /// How many more were asked for that the library knows to be unavailable. If something is at
        /// their paths again, the user has not seen it yet.
        unavailable: usize,
    },
    /// A folder with everything in it.
    Folder(PathBuf),
}

/// How to delete something.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Way {
    /// Move it to the trash of the system.
    Trash,
    /// Delete it for good.
    Forever,
}

/// Why the app must keep a folder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Vital {
    /// The user's home folder.
    Home,
    /// Where the app stores the library index.
    Index,
    /// Where the app stores its settings.
    Settings,
}

impl Vital {
    /// The folder itself was selected.
    fn itself(self) -> Refusal {
        let reason = match self {
            Self::Home => tr!("This is your home folder."),
            Self::Index => tr!("The app keeps its library index in this folder."),
            Self::Settings => tr!("The app keeps its settings in this folder."),
        };
        Refusal::Because(reason.to_owned())
    }

    /// The folder was found inside the one the user selected.
    fn within(self) -> Refusal {
        let reason = match self {
            Self::Home => tr!("This folder has your home folder in it."),
            Self::Index => tr!("The app keeps its library index in a folder inside this one."),
            Self::Settings => tr!("The app keeps its settings in a folder inside this one."),
        };
        Refusal::Because(reason.to_owned())
    }
}

/// Folders that are not to be deleted.
#[derive(Clone, Debug, Default)]
pub struct Guard {
    /// Folders that have to stay, with what they are. Nothing is deleted that one of them is in.
    pub vital: Vec<(PathBuf, Vital)>,
    /// Folders that do not go with a disc in them, even if it is all that they have.
    pub shared: HashSet<PathBuf>,
}

/// Why nothing can be deleted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// The user has stopped the search.
    Stopped,
    /// For this reason.
    Because(String),
}

/// Why something was not deleted.
#[derive(Debug)]
pub enum Reason {
    /// It has changed since, or something else has taken its place or that of a folder that it is in.
    Changed,
    /// Something was added to the folder.
    NotEmpty,
    /// The trash does not take it.
    NoTrash(io::Error),
    /// The system refuses it.
    Refused(io::Error),
}

/// The paths of files and folders.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Places(HashSet<PathBuf>);

impl Places {
    /// Whether this path is one of them. One in a folder is only if it has its own place here.
    #[must_use]
    pub fn have(&self, path: &Path) -> bool {
        self.0.contains(path)
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// How much there is to delete.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Found {
    /// The songs, videos and discs that were asked for, or else those in the folder.
    pub media: usize,
    /// The other files in the folder, which the app does not list.
    pub others: usize,
    /// The name of one of those.
    pub other: Option<OsString>,
    /// The length of all files in bytes.
    pub size: u64,
    /// How many of the files that were asked for are unavailable.
    pub unavailable: usize,
    /// How many of them another file has taken the place of. The user has not seen that one yet.
    pub replaced: usize,
    /// The folders in it that could not be read, and so cannot be emptied.
    pub unread: Vec<PathBuf>,
    /// Whether the folder is only a link, which does not take anything with it.
    pub link: bool,
    /// Whether the system has a trash for all of it.
    pub trash: bool,
}

/// Something that is deleted as a whole: a file by itself, or a folder with everything in it.
#[derive(Debug, Default)]
struct Item {
    /// The path of the folder that it is in, without links.
    place: PathBuf,
    /// What it takes, each folder after what is in it. So the last one is the file or the folder
    /// itself.
    parts: Vec<Part>,
}

#[derive(Clone, Debug)]
struct Part {
    path: PathBuf,
    kind: Kind,
    /// What was found there, if it could be looked at.
    stat: Option<Stat>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    File,
    Folder,
    Link,
}

/// Files and folders that were found and can be deleted.
#[derive(Debug, Default)]
pub struct Deletion {
    items: Vec<Item>,
    found: Found,
}

/// What came of a deletion.
#[derive(Debug, Default)]
pub struct Deleted {
    /// What was deleted, with each file and folder in it.
    pub gone: Places,
    /// What was not, and why.
    pub left: Vec<(PathBuf, Reason)>,
    /// Whether the user has stopped it.
    pub stopped: bool,
}

impl Deletion {
    /// Find what there is to delete, until `stop` is set.
    ///
    /// # Errors
    /// Returns why it must not be deleted.
    pub fn find(what: What, guard: &Guard, stop: &AtomicBool) -> Result<Self, Refusal> {
        let mut search = Search::new(guard, stop);
        match what {
            What::Folder(folder) => search.add(folder)?,
            What::Files { files, unavailable } => {
                search.deletion.found.unavailable = unavailable;
                let mut known = HashSet::new();
                for (file, versions) in files {
                    search.go_on()?;
                    // A playlist can have it several times.
                    if known.insert(file.clone()) {
                        search.add_file(file, &versions)?;
                    }
                }
            }
        }
        let mut deletion = search.deletion;
        deletion.found.trash = deletion.has_trash();
        Ok(deletion)
    }

    /// How much was found.
    #[must_use]
    pub fn found(&self) -> &Found {
        &self.found
    }

    /// What is deleted, with each file and folder in it.
    #[must_use]
    pub fn places(&self) -> Places {
        let parts = self.items.iter().flat_map(|item| &item.parts);
        Places(parts.map(|part| part.path.clone()).collect())
    }

    /// How many steps it takes, for [`run`](Self::run) to count.
    #[must_use]
    pub fn steps(&self, way: Way) -> usize {
        match way {
            Way::Trash => self.items.len(),
            Way::Forever => self.items.iter().map(|item| item.parts.len()).sum(),
        }
    }

    /// Whether the system has a trash for all of it. That depends on the folder that something is in.
    fn has_trash(&self) -> bool {
        let mut known = HashSet::new();
        !self.items.is_empty()
            && self.items.iter().all(|item| {
                let itself = item.itself();
                !known.insert(itself.path.parent()) || system::has_trash(&itself.path)
            })
    }

    /// Delete what was found, until `stop` is set. That ends it before the next file, or folder if
    /// these go to the trash. `progress` learns how many [steps](Self::steps) are done.
    #[must_use]
    pub fn run(self, way: Way, stop: &AtomicBool, mut progress: impl FnMut(usize)) -> Deleted {
        let mut deleted = Deleted::default();
        let mut done = 0;
        for item in self.items {
            let parts = match way {
                Way::Trash => std::slice::from_ref(item.itself()),
                Way::Forever => &item.parts,
            };
            let mut checked = None;
            for part in parts {
                progress(done);
                done += 1;
                if stop.load(Ordering::Relaxed) {
                    deleted.stopped = true;
                    return deleted;
                }
                match item.delete(part, way, &mut checked) {
                    Ok(()) if way == Way::Trash => {
                        let parts = item.parts.iter();
                        deleted.gone.0.extend(parts.map(|part| part.path.clone()));
                    }
                    Ok(()) => {
                        deleted.gone.0.insert(part.path.clone());
                    }
                    // What is left in it says why.
                    Err(Reason::NotEmpty) if deleted.has_left(&part.path) => {}
                    Err(reason) => deleted.left.push((part.path.clone(), reason)),
                }
            }
        }
        deleted
    }
}

/// How a file is taken out of the way that has nothing left to say, without deleting it for good.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Away {
    /// It goes to the trash of the system.
    Trash,
    /// Its name gets `.bak` at the end.
    Rename,
}

impl Away {
    /// What is possible for a file. Not every drive has a trash.
    #[must_use]
    pub fn of(path: &Path) -> Self {
        if system::has_trash(path) {
            Self::Trash
        } else {
            Self::Rename
        }
    }

    /// Take the file out of the way.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be moved.
    pub fn put(self, path: &Path) -> io::Result<()> {
        if self == Self::Trash {
            return system::trash(path);
        }
        let mut number = 1;
        let free = loop {
            let mut name = path.as_os_str().to_owned();
            name.push(".bak");
            if number > 1 {
                name.push(number.to_string());
            }
            match fs::symlink_metadata(&name) {
                Err(error) if error.kind() == ErrorKind::NotFound => break name,
                Err(error) => return Err(error),
                Ok(_) => number += 1,
            }
        };
        fs::rename(path, free)
    }
}

impl Deleted {
    fn has_left(&self, folder: &Path) -> bool {
        self.left.iter().any(|(left, _)| left.starts_with(folder))
    }
}

impl Item {
    fn itself(&self) -> &Part {
        self.parts.last().expect("it takes itself at least")
    }

    /// Delete a part of it. `checked` is the folder that was last seen to be in its place.
    fn delete<'a>(
        &self,
        part: &'a Part,
        way: Way,
        checked: &mut Option<&'a Path>,
    ) -> Result<(), Reason> {
        let folder = part.path.parent();
        if *checked != folder {
            self.check(folder)?;
            *checked = folder;
        }
        // Only an empty folder is deleted for good, so it does not matter which one it is.
        if part.kind != Kind::Folder || way == Way::Trash {
            part.check()?;
        }
        let deleted = match (way, part.kind) {
            (Way::Trash, _) => system::trash(&part.path),
            (Way::Forever, Kind::File) => system::remove_file(&part.path),
            (Way::Forever, Kind::Link) => system::remove_link(&part.path),
            (Way::Forever, Kind::Folder) => remove_folder(&part.path),
        };
        deleted.map_err(|error| match error.kind() {
            ErrorKind::DirectoryNotEmpty if way == Way::Forever => Reason::NotEmpty,
            ErrorKind::Other if way == Way::Trash => Reason::NoTrash(error),
            _ => Reason::Refused(error),
        })
    }

    /// Make sure that no link leads to `folder` now that did not when it was found.
    fn check(&self, folder: Option<&Path>) -> Result<(), Reason> {
        let top = self.itself().path.parent();
        let (Some(folder), Some(top)) = (folder, top) else {
            return Err(Reason::Changed);
        };
        let within = folder.strip_prefix(top).map_err(|_| Reason::Changed)?;
        let real = fs::canonicalize(folder).map_err(Reason::Refused)?;
        // The path of a network share has no separator at its end here, and joining an empty path adds
        // one. Then it would not be the same.
        let expected = if within.as_os_str().is_empty() {
            self.place.clone()
        } else {
            self.place.join(within)
        };
        if real == expected {
            Ok(())
        } else {
            Err(Reason::Changed)
        }
    }
}

impl Part {
    /// Look at something that can be a link.
    fn at(path: PathBuf, kind: Kind) -> Self {
        let stat = Stat::itself(&path).ok();
        Self { path, kind, stat }
    }

    fn size(&self) -> u64 {
        self.stat.map_or(0, |stat| stat.size)
    }

    /// Make sure that it is still what was found.
    fn check(&self) -> Result<(), Reason> {
        let now = Stat::itself(&self.path).map_err(Reason::Refused)?;
        let is_same = |known: Stat| match self.kind {
            Kind::Folder => now.id == known.id,
            // A new file can get the number of a deleted one, and some drives make the numbers up.
            Kind::File | Kind::Link => (now.size, now.modified) == (known.size, known.modified),
        };
        if self.stat.is_some_and(is_same) {
            Ok(())
        } else {
            Err(Reason::Changed)
        }
    }
}

/// Finds what there is to delete.
struct Search<'a> {
    deletion: Deletion,
    guard: &'a Guard,
    /// The numbers of the folders that have to stay, as they can have several paths.
    vital: Vec<((u64, u64), Vital)>,
    stop: &'a AtomicBool,
}

impl<'a> Search<'a> {
    fn new(guard: &'a Guard, stop: &'a AtomicBool) -> Self {
        let vital = guard.vital.iter();
        let vital = vital.filter_map(|(folder, what)| Some((Stat::at(folder).ok()?.id, *what)));
        Self {
            deletion: Deletion::default(),
            guard,
            vital: vital.collect(),
            stop,
        }
    }

    fn go_on(&self) -> Result<(), Refusal> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Refusal::Stopped);
        }
        Ok(())
    }

    /// Add a folder, or a link to one. Of a link, only that goes.
    fn add(&mut self, folder: PathBuf) -> Result<(), Refusal> {
        let kind = fs::symlink_metadata(&folder).map_err(because)?;
        if !kind.is_symlink() {
            return self.add_folder(folder);
        }
        self.check_path(&folder)?;
        self.deletion.found.link = true;
        self.add_alone(Part::at(folder, Kind::Link))
    }

    fn add_file(&mut self, file: PathBuf, versions: &[Version]) -> Result<(), Refusal> {
        let there = fs::symlink_metadata(&file).is_ok_and(|kind| !kind.is_dir());
        if !there {
            self.deletion.found.unavailable += 1;
            return Ok(());
        }
        let is_other = |now: Version| !versions.iter().any(|known| now.is_same_file(known));
        if !versions.is_empty() && Version::at(&file).is_ok_and(is_other) {
            self.deletion.found.replaced += 1;
            return Ok(());
        }
        let part = Part::at(file, Kind::File);
        if disc::folder(&part.path).is_some() {
            return self.add_disc(&part.path);
        }
        self.deletion.found.media += 1;
        self.add_alone(part)
    }

    /// Add a file or a link, which takes nothing with it.
    fn add_alone(&mut self, part: Part) -> Result<(), Refusal> {
        self.deletion.found.size += part.size();
        self.deletion.items.push(Item {
            place: place(&part.path)?,
            parts: vec![part],
        });
        Ok(())
    }

    /// Add the disc that has this index: its folder, or only its parts if anything else is in there. If
    /// the user has opened the folder, and that is a link, these are where it leads, like all files that
    /// are listed then.
    fn add_disc(&mut self, index: &Path) -> Result<(), Refusal> {
        let (folder, parts, whole) = disc::parts(index).map_err(because)?;
        let found = &self.deletion.found;
        let (media, others) = (found.media + 1, found.others);
        if whole && !self.guard.shared.contains(&folder) && self.check(&folder).is_ok() {
            self.add(folder)?;
        } else {
            for part in parts {
                let kind = fs::symlink_metadata(&part).map_err(because)?;
                if kind.is_file() {
                    self.add_alone(Part::at(part, Kind::File))?;
                } else {
                    self.add(part)?;
                }
            }
        }
        // It is one row in the list, and the user was not asked about a folder.
        let found = &mut self.deletion.found;
        (found.media, found.others, found.link) = (media, others, false);
        Ok(())
    }

    fn add_folder(&mut self, top: PathBuf) -> Result<(), Refusal> {
        self.check(&top)?;
        let place = place(&top)?;
        let mut parts = Vec::new();
        let mut folders = Vec::new();
        let on_disc = disc::directly_around(&top).is_some();
        let mut pending = vec![(top, Drive::default(), on_disc)];
        while let Some((folder, drive, on_disc)) = pending.pop() {
            self.go_on()?;
            let folder = Part::at(folder, Kind::Folder);
            if let Some(what) = self.vital(&folder) {
                return Err(what.within());
            }
            for (path, drive) in self.look_into(&folder.path, drive, on_disc, &mut parts) {
                let on_disc = on_disc || disc::directly_around(&path).is_some();
                pending.push((path, drive, on_disc));
            }
            folders.push(folder);
        }
        // Each one came before those in it.
        parts.extend(folders.into_iter().rev());
        self.deletion.items.push(Item { place, parts });
        Ok(())
    }

    /// Add the files of a folder to `parts` and count them. Return the folders in it.
    fn look_into(
        &mut self,
        folder: &Path,
        drive: Drive,
        on_disc: bool,
        parts: &mut Vec<Part>,
    ) -> Vec<(PathBuf, Drive)> {
        let found = &mut self.deletion.found;
        let mut folders = Vec::new();
        let entries = list(folder, drive).unwrap_or_else(|error| vec![Err(error)]);
        // Someone can have left the folder of a DVD out. Without its index, its videos are files like
        // any other.
        let mut paths = entries
            .iter()
            .flatten()
            .map(|entry| folder.join(&entry.name));
        let is_dvd = paths.any(|path| disc::index(&path) == Some(Container::Dvd));
        let is_of_disc = |path: &Path| on_disc || is_dvd && disc::is_of_dvd(path);
        for entry in entries {
            let Ok(entry) = entry else {
                found.unread.push(folder.to_owned());
                continue;
            };
            let path = folder.join(&entry.name);
            let kind = match entry.kind {
                Ok(listing::Kind::Folder(drive)) => {
                    folders.push((path, drive));
                    continue;
                }
                Ok(listing::Kind::Link) => Kind::Link,
                // Deleting it says what is wrong with an entry that cannot be looked at.
                Ok(listing::Kind::File | listing::Kind::Other) | Err(_) => Kind::File,
            };
            let part = Part::at(path, kind);
            found.size += part.size();
            if disc::index(&part.path).is_some() {
                found.media += 1;
            } else if is_of_disc(&part.path) {
                // The disc is counted by its index.
            } else if is_media(&part.path) {
                found.media += 1;
            } else {
                found.others += 1;
                found.other.get_or_insert(entry.name);
            }
            parts.push(part);
        }
        folders
    }

    /// What a folder is, if it has to stay.
    fn vital(&self, folder: &Part) -> Option<Vital> {
        let id = folder.stat?.id;
        let mut vital = self.vital.iter();
        vital.find_map(|(known, what)| (*known == id).then_some(*what))
    }

    /// Return an error with the reason if something that has to stay would lose its path.
    fn check_path(&self, folder: &Path) -> Result<(), Refusal> {
        for (vital, what) in &self.guard.vital {
            if vital == folder {
                return Err(what.itself());
            } else if vital.starts_with(folder) {
                return Err(what.within());
            }
        }
        Ok(())
    }

    /// Return an error with the reason if a folder itself has to stay, or if a drive is in it.
    fn check(&self, folder: &Path) -> Result<(), Refusal> {
        self.check_path(folder)?;
        if let Some(what) = self.vital(&Part::at(folder.to_owned(), Kind::Folder)) {
            return Err(what.itself());
        }
        let real = fs::canonicalize(folder).map_err(because)?;
        match mounts::mounted_in(&real) {
            Ok(None) => Ok(()),
            Ok(Some(drive)) if drive == real => Err(Refusal::Because(
                tr!("This is the folder of a drive.").to_owned(),
            )),
            Ok(Some(drive)) => Err(Refusal::Because(tr!(
                // Translators: “it” is the folder selected for deletion. {path} is the mount point.
                "Another drive is mounted in it, at {path}. What is on that drive would be deleted \
                 as well.",
                path = drive.display()
            ))),
            Err(error) => Err(Refusal::Because(tr!(
                // Translators: “it” is the folder selected for deletion.
                "The app could not find out whether another drive is mounted in it: {error}",
                error = access_reason(&error)
            ))),
        }
    }
}

#[expect(clippy::needless_pass_by_value, reason = "errors are passed like this")]
fn because(error: io::Error) -> Refusal {
    Refusal::Because(tr!(
        "Cannot access the file or folder: {reason}.",
        reason = access_reason(&error)
    ))
}

/// The path of the folder that something is in, without links.
fn place(path: &Path) -> Result<PathBuf, Refusal> {
    let folder = path.parent().unwrap_or(path);
    fs::canonicalize(folder).map_err(because)
}

#[cfg(test)]
mod tests;
