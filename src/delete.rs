//! Deleting files and folders, for good or by moving them to the trash.
//!
//! What is deleted is found first, so that the user knows what goes. Nothing that comes into a folder
//! after that is deleted for good with it.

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

use crate::{
    disc,
    folder::is_media,
    mounts,
    stat::{
        Stat,
        listing::{Drive, Kind, list},
    },
};

/// What the user wants to delete.
#[derive(Clone, Debug)]
pub enum What {
    /// Files by themselves. The index of a disc in a folder stands for the whole disc.
    Files(Vec<PathBuf>),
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

/// Folders that are not to be deleted.
#[derive(Clone, Debug, Default)]
pub struct Guard {
    /// Folders that have to stay, with what they are. Nothing is deleted that one of them is in.
    pub vital: Vec<(PathBuf, &'static str)>,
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

/// Files and folders, with all that is in those.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Places(HashSet<PathBuf>);

impl Places {
    /// Whether a path is one of them, or in one of them.
    #[must_use]
    pub fn have(&self, path: &Path) -> bool {
        path.ancestors().any(|path| self.0.contains(path))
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
    /// How many of the files that were asked for are not there.
    pub missing: usize,
    /// The folders in it that could not be read, and so cannot be emptied.
    pub unread: Vec<PathBuf>,
    /// Whether the folder is only a link, which does not take anything with it.
    pub link: bool,
    /// Whether the system has a trash for all of it.
    pub trash: bool,
}

/// Something that is deleted as a whole, and what that takes: a file by itself, or everything in a
/// folder, with each folder after what is in it.
#[derive(Debug, Default)]
struct Item {
    path: PathBuf,
    parts: Vec<(PathBuf, Part)>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Part {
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
    /// What was deleted.
    pub gone: Places,
    /// What was not, and why.
    pub left: Vec<(PathBuf, io::Error)>,
    /// Whether the user has stopped it.
    pub stopped: bool,
}

impl Deletion {
    /// Find what there is to delete, until `stop` is set.
    ///
    /// # Errors
    /// Returns why it must not be deleted.
    pub fn find(what: What, guard: &Guard, stop: &AtomicBool) -> Result<Self, Refusal> {
        let mut deletion = Self::default();
        match what {
            What::Folder(folder) => match fs::symlink_metadata(&folder) {
                Ok(stat) if stat.is_symlink() => {
                    guard.check_link(&folder)?;
                    deletion.found.link = true;
                    deletion.add(folder, Part::Link);
                }
                Ok(_) => deletion.add_folder(folder, guard, stop)?,
                Err(error) => return Err(Refusal::Because(error.to_string())),
            },
            What::Files(files) => {
                let mut known = HashSet::new();
                for file in files {
                    if stop.load(Ordering::Relaxed) {
                        return Err(Refusal::Stopped);
                    }
                    // A playlist can have it several times.
                    if known.insert(file.clone()) {
                        deletion.add_file(file, guard, stop)?;
                    }
                }
            }
        }
        deletion.found.trash = deletion.has_trash();
        Ok(deletion)
    }

    /// How much was found.
    #[must_use]
    pub fn found(&self) -> &Found {
        &self.found
    }

    /// What is deleted.
    #[must_use]
    pub fn places(&self) -> Places {
        Places(self.items.iter().map(|item| item.path.clone()).collect())
    }

    /// How many steps it takes, for [`run`](Self::run) to count.
    #[must_use]
    pub fn steps(&self, way: Way) -> usize {
        match way {
            Way::Trash => self.items.len(),
            Way::Forever => self.items.iter().map(|item| item.parts.len()).sum(),
        }
    }

    fn add_file(&mut self, file: PathBuf, guard: &Guard, stop: &AtomicBool) -> Result<(), Refusal> {
        let Ok(stat) = Stat::itself(&file) else {
            self.found.missing += 1;
            return Ok(());
        };
        if disc::folder(&file).is_some() {
            return self.add_disc(&file, guard, stop);
        }
        self.found.media += 1;
        self.found.size += stat.size;
        self.add(file, Part::File);
        Ok(())
    }

    fn add(&mut self, path: PathBuf, part: Part) {
        let parts = vec![(path.clone(), part)];
        self.items.push(Item { path, parts });
    }

    /// Add the disc that has this index: its folder, or only its parts if anything else is in there.
    fn add_disc(&mut self, index: &Path, guard: &Guard, stop: &AtomicBool) -> Result<(), Refusal> {
        let Ok((folder, parts, whole)) = disc::parts(index) else {
            self.found.missing += 1;
            return Ok(());
        };
        let before = (self.found.media, self.found.others);
        if whole && !guard.shared.contains(&folder) && !guard.keeps(&folder) {
            self.add_folder(folder, guard, stop)?;
        } else {
            for part in parts {
                if part.is_dir() {
                    self.add_folder(part, guard, stop)?;
                } else {
                    self.found.size += Stat::itself(&part).map_or(0, |stat| stat.size);
                    self.add(part, Part::File);
                }
            }
        }
        // It is one row in the list.
        (self.found.media, self.found.others) = (before.0 + 1, before.1);
        Ok(())
    }

    fn add_folder(
        &mut self,
        top: PathBuf,
        guard: &Guard,
        stop: &AtomicBool,
    ) -> Result<(), Refusal> {
        guard.check(&top)?;
        let mut item = Item::default();
        let mut folders = Vec::new();
        let mut pending = vec![(top.clone(), Drive::default(), false)];
        while let Some((folder, drive, on_disc)) = pending.pop() {
            if stop.load(Ordering::Relaxed) {
                return Err(Refusal::Stopped);
            }
            let on_disc = on_disc || disc::is_part_name(folder.file_name());
            let entries = list(&folder, drive).unwrap_or_else(|_| {
                self.found.unread.push(folder.clone());
                Vec::new()
            });
            for entry in entries {
                let Ok(entry) = entry else {
                    self.found.unread.push(folder.clone());
                    continue;
                };
                let path = folder.join(&entry.name);
                let part = match entry.kind {
                    Ok(Kind::Folder(drive)) => {
                        pending.push((path, drive, on_disc));
                        continue;
                    }
                    Ok(Kind::Link) => Part::Link,
                    // Deleting it says what is wrong with an entry that cannot be looked at.
                    Ok(Kind::File | Kind::Other) | Err(_) => Part::File,
                };
                self.found.size += Stat::itself(&path).map_or(0, |stat| stat.size);
                if on_disc || disc::is_of_dvd(&path) || is_media(&path) {
                    self.found.media += 1;
                } else {
                    self.found.others += 1;
                    self.found.other.get_or_insert(entry.name);
                }
                item.parts.push((path, part));
            }
            folders.push((folder, Part::Folder));
        }
        // Each one came before those in it.
        item.parts.extend(folders.into_iter().rev());
        item.path = top;
        self.items.push(item);
        Ok(())
    }

    /// Whether the system has a trash for all of it. That depends on the folder that something is in.
    fn has_trash(&self) -> bool {
        let mut known = HashSet::new();
        !self.items.is_empty()
            && self
                .items
                .iter()
                .all(|item| !known.insert(item.path.parent()) || system::has_trash(&item.path))
    }

    /// Delete what was found, until `stop` is set. That ends it before the next file, or folder if
    /// these go to the trash. `progress` learns how many [steps](Self::steps) are done.
    #[must_use]
    pub fn run(self, way: Way, stop: &AtomicBool, mut progress: impl FnMut(usize)) -> Deleted {
        let mut deleted = Deleted::default();
        let parts = self.items.into_iter().flat_map(|item| match way {
            Way::Trash => vec![(item.path, None)],
            Way::Forever => {
                let parts = item.parts.into_iter();
                parts.map(|(path, part)| (path, Some(part))).collect()
            }
        });
        for (done, (path, part)) in parts.enumerate() {
            progress(done);
            if stop.load(Ordering::Relaxed) {
                deleted.stopped = true;
                break;
            }
            let result = match part {
                None => system::trash(&path),
                Some(Part::File) => fs::remove_file(&path),
                Some(Part::Link) => system::remove_link(&path),
                Some(Part::Folder) => fs::remove_dir(&path),
            };
            match result {
                Ok(()) => {
                    deleted.gone.0.insert(path);
                }
                // It cannot be empty, and what is left in it says why.
                Err(error)
                    if part == Some(Part::Folder)
                        && error.kind() == ErrorKind::DirectoryNotEmpty
                        && deleted.left.iter().any(|(left, _)| left.starts_with(&path)) => {}
                Err(error) => deleted.left.push((path, error)),
            }
        }
        deleted
    }
}

impl Guard {
    /// Whether something in a folder has to stay.
    fn keeps(&self, folder: &Path) -> bool {
        self.check(folder).is_err()
    }

    /// Return an error with the reason if a link to a folder must not be deleted.
    fn check_link(&self, link: &Path) -> Result<(), Refusal> {
        let mut vital = self.vital.iter();
        vital.try_for_each(|(vital, what)| refuse(vital, what, link))
    }

    /// The same for a folder.
    fn check(&self, folder: &Path) -> Result<(), Refusal> {
        self.check_link(folder)?;
        let because = |reason| Err(Refusal::Because(reason));
        // It can be reached by a link in its path, as can what has to stay.
        let real = fs::canonicalize(folder);
        let real = real.as_deref().unwrap_or(folder);
        for (vital, what) in &self.vital {
            let vital = fs::canonicalize(vital);
            vital.map_or(Ok(()), |vital| refuse(&vital, what, real))?;
        }
        match mounts::mounted_in(real) {
            Ok(None) => Ok(()),
            Ok(Some(drive)) if drive == real => because("This is the folder of a drive.".into()),
            Ok(Some(drive)) => because(format!(
                "Another drive is mounted in it, at {}. What is on that drive would be deleted \
                 as well.",
                drive.display()
            )),
            Err(error) => because(format!(
                "The app could not find out whether another drive is mounted in it: {error}"
            )),
        }
    }
}

/// Return an error if something that has to stay is a folder or in it.
fn refuse(vital: &Path, what: &str, folder: &Path) -> Result<(), Refusal> {
    let reason = if vital == folder {
        format!("This is {what}.")
    } else if vital.starts_with(folder) {
        format!("This folder has {what} in it.")
    } else {
        return Ok(());
    };
    Err(Refusal::Because(reason))
}

#[cfg(test)]
mod tests;
