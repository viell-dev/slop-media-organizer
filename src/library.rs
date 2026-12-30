//! Persistent index of audio files and their last known metadata.
//!
//! Use a separate [Store] connection on each thread. [refresh] scans folders and
//! reads audio files in the background, committing changes before delivering events. [Files]
//! shows indexed files in a grid, and [folders] and [choices] list the folders, and the artists,
//! albums and other things files have in common, for choosing a [Scope].
//! [`list_folder`] lists a folder that is not in the index, without a store. A [Query] searches
//! the files of either.
//!
//! Files belong to a library folder, a [Root], and each library folder to one [Library]. The
//! custom tags are shared by all libraries.
//!
//! The index keeps the text items of all metadata in each file under their native keys rather than
//! field values. Fields derive from the items through the tag mappings, so the definitions of tags
//! that the [Store] also holds can change without reading any file again.

use std::{
    borrow::Cow,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    mounts,
    subtracks::Beside,
    tags::{
        self, Custom, DatePart, Field, Format, InFile, Kept, Metadata, Split, Summary, Tags,
        Version,
    },
    tr_mark, translation,
};

mod absence;
mod browse;
mod deleted;
mod list;
mod live;
mod moves;
mod names;
mod playlist;
mod refresh;
mod renamed;
mod saving;
mod search;
mod songs;
mod store;
mod view;

pub use browse::{Choice, Condition, Initial, Level, Request, SortOrder, choices};
pub use deleted::{Forgotten, forget_deleted};
pub use list::{Change, ListState, Rules, Step, Test, sort_files};
pub use live::{LiveEvent, SYSTEM_FOLDERS, list_folder, read_listed};
pub use names::Names;
pub use playlist::{Playlist, Progress, Song};
pub use refresh::{Event, Listing, Moved, Refresh, refresh, reread};
pub use renamed::{Renamed, RenamedFiles, follow};
pub use saving::{Job, Left, Outcome, SavedList, SavedSongs, Saver, save_in_file, save_new_list};
pub use search::{Query, Targets, Texts};
pub use songs::{Songs, Within};
pub use store::{Error, Staged, Store};
pub use view::{Files, Folder, Playing, Scope, folders, unavailable_folders};

/// What asking the index comes to.
pub type Result<T> = std::result::Result<T, Error>;

/// Stable SQLite rowid of an indexed file, never reused for another path.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FileId(pub i64);

/// Stable identity of an indexed folder.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RootId(pub i64);

/// Stable identity of a library, never reused for another one.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LibraryId(pub i64);

/// A named collection of library folders.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Library {
    /// The library's identity.
    pub id: LibraryId,
    /// The name to show.
    pub name: String,
}

/// A folder included in a library.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    /// The indexed folder's identity.
    pub id: RootId,
    /// The library the folder belongs to.
    pub library: LibraryId,
    /// Absolute path to the folder.
    pub path: PathBuf,
}

impl Root {
    /// The absolute path of a folder in this one, given relative to it. An empty path stands for
    /// this folder itself.
    #[must_use]
    pub fn folder(&self, path: &Path) -> PathBuf {
        if path.as_os_str().is_empty() {
            // Joining would add a slash at the end.
            self.path.clone()
        } else {
            self.path.join(path)
        }
    }
}

/// The times of a file and of its copy on another drive can differ by less than this, as some
/// drives store only even seconds.
const ROUNDING_NS: u64 = 2_000_000_000;

/// File properties used to decide whether to read its metadata again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stamp {
    /// File size in bytes.
    pub size: u64,
    /// Last modification time in nanoseconds since the Unix epoch.
    pub modified_ns: i64,
    /// Device number.
    pub device: u64,
    /// Inode number on that device.
    pub inode: u64,
}

impl Stamp {
    /// Read the stamp of the file at the given path, following symbolic links.
    ///
    /// # Errors
    /// Returns an error if metadata cannot be read or the timestamp does not fit in an i64.
    pub fn of(path: &Path) -> io::Result<Self> {
        Self::of_version(&Version::at(path)?)
    }

    fn of_version(version: &Version) -> io::Result<Self> {
        let ((seconds, nanoseconds), (device, inode)) = (version.modified, version.file_id);
        let modified_ns = i128::from(seconds) * 1_000_000_000 + i128::from(nanoseconds);
        Ok(Self {
            size: version.size,
            modified_ns: i64::try_from(modified_ns).map_err(io::Error::other)?,
            device,
            inode,
        })
    }

    /// Whether a file whose stamp was `known` is unchanged now that it has this one. The device
    /// does not count, as a network share or a removable drive can have another number each time
    /// it is mounted.
    pub(crate) fn continues(&self, known: &Self) -> bool {
        let device = known.device;
        Self { device, ..*self } == *known
    }

    /// Whether a file at the same path seems unchanged, given the stamp that it had. Its number does
    /// not count, as [`Version::is_same_file`] explains.
    pub(crate) fn seems_unchanged(&self, known: &Self) -> bool {
        (self.size, self.modified_ns) == (known.size, known.modified_ns)
    }

    /// Whether a file has the size and time of the one whose stamp was `known`.
    fn is_copy(&self, known: &Self) -> bool {
        let apart = self.modified_ns.abs_diff(known.modified_ns);
        self.size == known.size && apart < ROUNDING_NS
    }

    /// Whether a file is the one whose stamp was `known`, if that was at the same path. See
    /// [`Version::is_same_file`], but the device does not count, as for
    /// [`continues`](Self::continues).
    fn is_same_file(&self, known: &Self) -> bool {
        self.inode == known.inode || self.seems_unchanged(known)
    }

    /// Whether a file is on another drive than the one whose stamp was `known`, and no copy of it
    /// either.
    pub(crate) fn is_elsewhere(&self, known: &Self) -> bool {
        mounts::NUMBERED && self.device != known.device && !self.is_copy(known)
    }
}

impl From<Stamp> for Version {
    fn from(stamp: Stamp) -> Self {
        let second = 1_000_000_000;
        Self {
            file_id: (stamp.device, stamp.inode),
            size: stamp.size,
            modified: (
                stamp.modified_ns.div_euclid(second),
                stamp.modified_ns.rem_euclid(second),
            ),
        }
    }
}

/// A file of the index that an editor has or had open.
#[derive(Clone, Debug)]
pub struct Edited {
    /// The file that the index had at the path when the editor opened it.
    pub file: FileId,
    /// Where the editor opened it.
    pub path: PathBuf,
    /// The versions that the file at this path has had since. There can be several, as each save
    /// replaces it.
    pub versions: Vec<Version>,
}

impl Edited {
    /// Whether the index means the file that the editor opened, given where it has that file now
    /// and what it knows of it. Programs can have put another one there since it last looked.
    fn is(&self, path: &Path, known: Option<Stamp>) -> bool {
        path == self.path && known.is_none_or(|known| self.had(known))
    }

    /// Whether the file with this stamp is one that the editor has read or written.
    fn had(&self, stamp: Stamp) -> bool {
        let mut versions = self.versions.iter().map(Stamp::of_version);
        versions.any(|version| version.is_ok_and(|version| stamp.is_same_file(&version)))
    }
}

/// Display metadata for a readable file.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    /// The audio format.
    pub format: Format,
    /// Playback duration in milliseconds.
    pub duration_ms: u64,
    /// Audio or overall bitrate in kilobits per second.
    pub bitrate_kbps: Option<u32>,
    /// Samples per second, when known.
    pub sample_rate: Option<u32>,
    /// Audio channel count, when known.
    pub channels: Option<u8>,
    /// The width and height of a video in pixels.
    pub resolution: Option<(u32, u32)>,
    /// File size in bytes when the metadata was read.
    pub size: u64,
    /// Every text item of the metadata in the file, from the same read. Field values derive from
    /// them, so a custom tag defined later shows its values without another read.
    pub tags: Tags,
    /// The CUE sheet beside the file.
    pub sheet: Option<Box<Beside>>,
}

impl Info {
    /// The metadata of the file with the definitions that say what it means.
    #[must_use]
    pub fn in_file<'a>(&'a self, custom: &'a Custom) -> InFile<'a> {
        InFile {
            format: self.format,
            tags: &self.tags,
            custom,
        }
    }
}

impl Info {
    /// Whether both files have the same sound, as far as these numbers tell.
    fn sounds_like(&self, other: &Self) -> bool {
        let sound = |info: &Self| {
            let (duration, rate) = (info.duration_ms, info.sample_rate);
            (info.format, duration, rate, info.channels)
        };
        sound(self) == sound(other)
    }
}

impl From<&Metadata> for Info {
    fn from(data: &Metadata) -> Self {
        Summary {
            format: data.format,
            properties: data.properties.clone(),
            resolution: data.resolution,
            size: data.size,
            tags: data.tags.clone(),
        }
        .into()
    }
}

impl From<Summary> for Info {
    fn from(summary: Summary) -> Self {
        let properties = &summary.properties;
        Self {
            format: summary.format,
            duration_ms: u64::try_from(properties.duration().as_millis()).unwrap_or(u64::MAX),
            bitrate_kbps: properties.audio_bitrate().or(properties.overall_bitrate()),
            sample_rate: properties.sample_rate(),
            channels: properties.channels(),
            resolution: summary.resolution,
            size: summary.size,
            tags: summary.tags,
            sheet: None,
        }
    }
}

/// The file's last metadata read result.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// The file is waiting to be read.
    Unread,
    /// The read succeeded.
    Readable(Arc<Info>),
    /// The read failed.
    Unreadable {
        /// The short English reason. [`Entry::problem`] looks it up for display.
        reason: Box<str>,
        /// The full technical message.
        error: Box<str>,
    },
}

impl Content {
    /// What is known of a file that could be read.
    #[must_use]
    pub fn info(&self) -> Option<&Info> {
        match self {
            Self::Readable(info) => Some(info),
            Self::Unread | Self::Unreadable { .. } => None,
        }
    }

    /// The same to change it.
    pub(crate) fn info_mut(&mut self) -> Option<&mut Info> {
        match self {
            Self::Readable(info) => Some(Arc::make_mut(info)),
            Self::Unread | Self::Unreadable { .. } => None,
        }
    }
}

impl From<&tags::Error> for Content {
    fn from(error: &tags::Error) -> Self {
        Self::Unreadable {
            reason: error.english_reason().into(),
            error: error.to_string().into(),
        }
    }
}

/// Whether an indexed file was in its place when that was last looked at.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Presence {
    /// The file was there.
    Found,
    /// Its folder could be read, and the file was not in it.
    Missing,
    /// Its folder could not be read, such as on a drive that is not connected, so nothing is
    /// known about the file.
    Unreachable,
}

/// An indexed file and its last known state.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The file's stable identity.
    pub id: FileId,
    /// Folder that owns the file.
    pub root: RootId,
    /// Path relative to that folder.
    pub path: PathBuf,
    /// Stamp sampled before the last read.
    pub stamp: Option<Stamp>,
    /// Last known metadata or read error.
    pub content: Content,
    /// The values that the file cannot hold.
    pub kept: Kept,
    /// Whether the last look found the file.
    pub presence: Presence,
    /// Which song of the file this is, if it is not the file itself.
    pub within: Option<Box<Within>>,
}

const MISSING: &str = tr_mark!(
    "Missing: the last refresh did not find this file in its folder. It may \
     have been deleted, or moved out of the library. Its last known values are \
     kept."
);
const UNREACHABLE: &str = tr_mark!(
    "Not reachable: the last refresh could not read the folder of this file. \
     Its drive or network share may not be connected. Its last known values \
     are kept."
);

impl Entry {
    /// Why the file could not be read, as a short reason and the full message. A file that was
    /// not found has no such reason, whatever its last read gave.
    #[must_use]
    pub fn problem(&self) -> Option<(Cow<'_, str>, Cow<'_, str>)> {
        match &self.content {
            Content::Unreadable { reason, error } if self.presence == Presence::Found => {
                Some(tags::read_problem(reason, error))
            }
            _ => None,
        }
    }

    /// What to know about the file beside its values: that it was not found, or why it could
    /// not be read.
    #[must_use]
    pub fn note(&self) -> Option<Cow<'_, str>> {
        match self.presence {
            Presence::Found => self.problem().map(|(reason, _)| reason),
            Presence::Missing => Some(translation::find(MISSING).into()),
            Presence::Unreachable => Some(translation::find(UNREACHABLE).into()),
        }
    }

    /// Whether the index has the file, rather than a list of a folder outside the library.
    #[must_use]
    pub fn is_indexed(&self) -> bool {
        self.root.0 >= 0
    }

    /// The last known values of a field. Those that only the library has take the place of the
    /// file's. A song within a file has the values of that where it has none.
    #[must_use]
    pub fn values<'a>(&'a self, field: Field, custom: &'a Custom) -> Vec<Cow<'a, str>> {
        let in_file = self.stored(field, custom);
        match self.kept.values(field, &in_file) {
            Some(values) => values
                .iter()
                .map(|value| Cow::Borrowed(value.as_str()))
                .collect(),
            None => match &self.within {
                Some(within) if self.inherits(field) => {
                    let of_file = || self.values_of_file(field, custom);
                    within.song.inherited(field, &self.kept, of_file)
                }
                _ => in_file,
            },
        }
    }

    /// The split of the text of a field, as it is stored, if it has one.
    #[must_use]
    pub fn split<'a>(&'a self, field: Field, custom: &'a Custom) -> Option<Cow<'a, str>> {
        self.split_of(field, &self.values(field, custom), custom)
    }

    fn split_of<'a>(
        &'a self,
        field: Field,
        values: &[Cow<'_, str>],
        custom: &'a Custom,
    ) -> Option<Cow<'a, str>> {
        let mut stored = self.values(field.split()?, custom);
        tags::split_of(values, &stored)?;
        stored.pop()
    }

    /// What a field has to be found by: the names in the split of its text, or else its values.
    #[must_use]
    pub fn names<'a>(&'a self, field: Field, custom: &'a Custom) -> Vec<Cow<'a, str>> {
        let values = self.values(field, custom);
        let split = self.split_of(field, &values, custom);
        let names = split.and_then(|split| match split {
            Cow::Borrowed(stored) => Some(Split::new(stored)?.names().map(Cow::Borrowed).collect()),
            Cow::Owned(stored) => {
                let names = Split::new(&stored)?.names();
                Some(names.map(|name| Cow::Owned(name.to_owned())).collect())
            }
        });
        names.unwrap_or(values)
    }

    /// The values that the file had for a field when it was last read, or that it had for this song.
    fn stored<'a>(&'a self, field: Field, custom: &'a Custom) -> Vec<Cow<'a, str>> {
        if let Some(song) = self.listed() {
            let own = song.own(field).iter();
            return own.map(|value| value.as_str().into()).collect();
        }
        let info = self.content.info();
        info.map_or_else(Vec::new, |info| info.in_file(custom).values(field))
    }

    /// The names of the tags whose values only the library has.
    fn kept_names(&self, custom: &Custom) -> String {
        self.kept.names(|field| self.stored(field, custom), custom)
    }

    /// What to know about the value of a field, or about one part of its date, that only the library
    /// has. `None` if the file has it or could not be read.
    #[must_use]
    pub fn remark(&self, column: (Field, Option<DatePart>), custom: &Custom) -> Option<String> {
        let info = self.content.info().filter(|_| self.within.is_none())?;
        self.kept.remark(column, info.in_file(custom))
    }
}

/// A change to an indexed file.
pub enum Update<'a> {
    /// Replace the file's metadata and mark it found.
    Read {
        /// File that was read.
        id: FileId,
        /// Stamp sampled before the read.
        stamp: Stamp,
        /// Outcome of the read.
        content: &'a Content,
    },
    /// Say whether the file is there, preserving its last read.
    Presence(FileId, Presence),
    /// Forget the file.
    Remove(FileId),
}

#[cfg(test)]
mod tests;
