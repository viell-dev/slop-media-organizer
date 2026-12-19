//! Persistent index of audio files and their last known metadata.
//!
//! Use a separate [Store] connection on each thread. [refresh] scans folders and
//! reads audio files in the background, committing changes before delivering events. [Files]
//! shows indexed files in a grid, and [folders] and [values] list the folders and the artists,
//! albums and other field values for choosing a [Scope].
//! [`list_folder`] lists a folder that is not in the index, without a store. A [Query] searches
//! the files of either.
//!
//! Files belong to a library folder, a [Root], and each library folder to one [Library]. The
//! custom tags are shared by all libraries.
//!
//! The index keeps each file's text items under their native keys rather than field values.
//! Fields derive from the items through the tag mappings, so the custom tags the [Store] also
//! holds can change without reading any file again.

use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use crate::{
    folder::format_name,
    tags::{self, Custom, Field, Fields, Items, Metadata, TagKind},
};

mod browse;
mod live;
mod refresh;
mod search;
mod store;
mod view;

pub use browse::values;
pub use live::{LiveEvent, SYSTEM_FOLDERS, list_folder, read_listed};
pub use refresh::{Event, Listing, refresh, reread};
pub use search::{Query, Texts};
pub use store::{Error, Store};
pub use view::{Files, Folder, Scope, folders};

type Result<T> = std::result::Result<T, Error>;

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
        let stat = fs::metadata(path)?;
        let modified_ns = i128::from(stat.mtime()) * 1_000_000_000 + i128::from(stat.mtime_nsec());
        Ok(Self {
            size: stat.len(),
            modified_ns: i64::try_from(modified_ns).map_err(io::Error::other)?,
            device: stat.dev(),
            inode: stat.ino(),
        })
    }
}

/// Display metadata for a readable file.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    /// Short display name of the audio format.
    pub format: String,
    /// Playback duration in milliseconds.
    pub duration_ms: u64,
    /// Audio or overall bitrate in kilobits per second.
    pub bitrate_kbps: Option<u32>,
    /// Samples per second, when known.
    pub sample_rate: Option<u32>,
    /// Audio channel count, when known.
    pub channels: Option<u8>,
    /// File size in bytes when the metadata was read.
    pub size: u64,
    /// The kind of tag the items come from, which decides how fields derive from them.
    pub tag: TagKind,
    /// Every text item of the tag, from the same read. Field values derive from them, so a
    /// custom tag defined later shows its values without another read.
    pub items: Items,
}

impl Info {
    /// The values of a field. A custom tag takes its definition from `custom`.
    #[must_use]
    pub fn field(&self, field: Field, custom: &Custom) -> Vec<String> {
        tags::field_values(self.tag, &self.items, field, custom)
    }

    /// The values of every standard field and of the custom tags in `custom`.
    #[must_use]
    pub fn fields(&self, custom: &Custom) -> Fields {
        tags::fields(self.tag, &self.items, custom)
    }
}

impl From<&Metadata> for Info {
    fn from(metadata: &Metadata) -> Self {
        let properties = &metadata.properties;
        Self {
            format: format_name(metadata.format).into_owned(),
            duration_ms: u64::try_from(properties.duration().as_millis()).unwrap_or(u64::MAX),
            bitrate_kbps: properties.audio_bitrate().or(properties.overall_bitrate()),
            sample_rate: properties.sample_rate(),
            channels: properties.channels(),
            size: metadata.size,
            tag: metadata.tag,
            items: metadata.items.clone(),
        }
    }
}

/// The file's last metadata read result.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// The file is waiting to be read.
    Unread,
    /// The read succeeded.
    Readable(Box<Info>),
    /// The read failed.
    Unreadable {
        /// A short reason in plain language, from [`tags::Error::reason`].
        reason: Box<str>,
        /// The full technical message.
        error: Box<str>,
    },
}

impl From<&tags::Error> for Content {
    fn from(error: &tags::Error) -> Self {
        Self::Unreadable {
            reason: error.reason().into(),
            error: error.to_string().into(),
        }
    }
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
    /// Whether a scan found that the file is absent.
    pub missing: bool,
}

const MISSING: &str = "Missing: the last refresh did not find this file in its folder. It may \
                       have been moved, renamed or deleted. Its last known values are kept.";

impl Entry {
    /// Why the file could not be read, as a short reason and the full message. A missing file
    /// has no such reason, whatever its last read gave.
    #[must_use]
    pub fn problem(&self) -> Option<(&str, &str)> {
        match &self.content {
            Content::Unreadable { reason, error } if !self.missing => Some((reason, error)),
            _ => None,
        }
    }

    /// What to know about the file beside its values: that it is missing, or why it could not
    /// be read.
    #[must_use]
    pub fn note(&self) -> Option<&str> {
        if self.missing {
            return Some(MISSING);
        }
        self.problem().map(|(reason, _)| reason)
    }
}

/// A change to an indexed file.
pub enum Update {
    /// Replace the file's metadata and mark it present.
    Read {
        /// File that was read.
        id: FileId,
        /// Stamp sampled before the read.
        stamp: Stamp,
        /// Outcome of the read.
        content: Content,
    },
    /// Mark a file absent, preserving its last read.
    Missing(FileId),
    /// Mark a file present, preserving its last read.
    Present(FileId),
}

#[cfg(test)]
mod tests;
