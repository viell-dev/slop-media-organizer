//! Persistent index of audio files and their last known metadata.
//!
//! Use a separate [Store] connection on each thread. [refresh] scans folders and
//! reads audio files in the background, committing changes before delivering events. [Files]
//! shows indexed files in a grid, and [folders] builds the folder tree for choosing a [Scope].

use std::{
    fs, io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use crate::{
    folder::format_name,
    tags::{Fields, Metadata},
};

mod refresh;
mod store;
mod view;

pub use refresh::{Event, Listing, refresh, reread};
pub use store::{Error, Store};
pub use view::{Files, Folder, Scope, folders, root_name};

type Result<T> = std::result::Result<T, Error>;

/// Stable SQLite rowid of an indexed file, never reused for another path.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FileId(pub i64);

/// Stable identity of an indexed folder.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RootId(pub i64);

/// A folder included in the library.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    /// The indexed folder's identity.
    pub id: RootId,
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
    /// Tag values from the same read.
    pub fields: Fields,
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
            fields: metadata.fields.clone(),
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
    /// The read failed, with a reason for display.
    Unreadable(Box<str>),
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
