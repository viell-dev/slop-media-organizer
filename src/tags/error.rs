use super::{Custom, Field, TagKind};
use crate::issues::access_reason;
use lofty::error::{FileEncodingError, FileParseError, UnknownFormatError};
use std::{error::Error as StdError, fmt, io};

type Cause = Box<dyn StdError + Send + Sync>;

const SHEET: &str = "The CUE sheet beside it could not be read";

/// A failure inspecting or editing one audio file.
#[derive(Debug)]
pub enum Error {
    /// File access failed, possibly inside the decoder or writer.
    Io(Cause),
    /// The CUE sheet beside the file is there, but cannot be read.
    Sheet(io::Error),
    /// The decoder could not identify or parse the stream or tag.
    Unreadable(Cause),
    /// The player cannot open the video, with the reason.
    NotPlayable(String),
    /// A recognized format that cannot be read, by the name the message calls it.
    UnsupportedFormat(&'static str),
    /// The field cannot accept the requested edit.
    InvalidValue {
        /// Field to correct.
        field: Field,
        /// Constraint violated by the edit.
        reason: &'static str,
    },
    /// The ID3 tag holds data that an edit cannot preserve.
    Id3Layout,
    /// The Matroska file is built in a way that the app cannot store tags in, with the reason.
    MatroskaLayout(&'static str),
    /// The DSD file is built in a way that the app cannot store tags in, with the reason.
    DsdLayout(&'static str),
    /// The metadata marks something as read-only that a save would change.
    ReadOnly(TagKind),
    /// Metadata of this kind cannot be removed, with the reason.
    NotRemoved(TagKind, &'static str),
    /// The path now refers to another file.
    Replaced,
    /// The original cannot safely be replaced.
    FileKind,
    /// The original cannot be opened for writing.
    NotWritable,
    /// The folder cannot take a copy of this file.
    FolderNotWritable,
    /// The temporary file has different ownership.
    Ownership,
    /// The temporary file cannot get the access list or the encryption of the original.
    Access,
    /// The source length changed while copying.
    SizeChanged,
    /// The tags in the file are no longer those that were loaded.
    TagsChanged,
    /// The pictures in the file are no longer those that were edited, although it looks the same.
    PicturesChanged,
    /// The source changed after it was opened.
    ChangedDuringSave,
    /// The user has stopped the save before the file was replaced.
    Stopped,
    /// The written copy does not have what was planned.
    Verification,
    /// The encoder could not save the tag.
    Write(Cause),
}

impl Error {
    /// Whether another program has changed the file since it was read.
    pub(crate) const fn is_outdated(&self) -> bool {
        matches!(
            self,
            Self::Replaced
                | Self::TagsChanged
                | Self::PicturesChanged
                | Self::SizeChanged
                | Self::ChangedDuringSave
        )
    }

    pub(crate) fn invalid(field: Field, reason: &'static str) -> Self {
        Self::InvalidValue { field, reason }
    }

    /// The message to show with the tag's display name, including the user's own tags.
    /// The plain message for logs uses English names and a placeholder for custom tags.
    #[must_use]
    pub fn describe(&self, custom: &Custom) -> String {
        struct Named<'a>(&'a Error, Option<&'a str>);
        impl fmt::Display for Named<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.write(f, self.1)
            }
        }
        let name = match self {
            Self::InvalidValue {
                field: Field::Custom(id),
                ..
            } => custom.get(*id).map(|tag| tag.name.as_str()),
            Self::InvalidValue { field, .. } => Some(field.display_name()),
            _ => None,
        };
        Named(self, name).to_string()
    }

    /// A short reason in plain language for a file that could not be read, for a list of
    /// files. The full message names the technical cause.
    ///
    /// It tells apart a file that could not be accessed, with the system's reason, one whose
    /// content is no known audio format, a format that is not supported, and damaged tags or
    /// audio data. A truncated file counts as damaged, although reading it fails like an access.
    #[must_use]
    pub fn reason(&self) -> String {
        const DAMAGED: &str = "Damaged tags or audio data";
        let mut causes = std::iter::successors(self.source(), |&error| error.source());
        match self {
            Self::Io(_) => {
                let Some(error) = causes.find_map(|error| error.downcast_ref::<io::Error>()) else {
                    return "Cannot access the file".to_owned();
                };
                match error.kind() {
                    io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => DAMAGED.to_owned(),
                    _ => format!("Cannot access the file: {}", access_reason(error)),
                }
            }
            Self::Unreadable(_) if causes.any(<dyn StdError>::is::<UnknownFormatError>) => {
                "Not a recognized audio file".to_owned()
            }
            Self::Unreadable(_) => DAMAGED.to_owned(),
            Self::Sheet(error) => format!("{SHEET}: {}", access_reason(error)),
            // The other messages are short already.
            _ => self.to_string(),
        }
    }

    /// Write the message, calling the field it is about `name`, or else by its title.
    fn write(&self, f: &mut fmt::Formatter<'_>, name: Option<&str>) -> fmt::Result {
        let name = |field: &Field| name.unwrap_or(field.english_name());
        match self {
            Self::Replaced => write!(
                f,
                "Another file has taken its place. Open it again to edit it"
            )?,
            Self::FileKind => write!(
                f,
                "Expected a regular file without hard links or special mode bits"
            )?,
            Self::NotWritable => write!(f, "File is read-only or not writable")?,
            Self::FolderNotWritable => {
                write!(
                    f,
                    "Cannot save the file because its folder cannot be changed"
                )?;
            }
            Self::Ownership => write!(f, "Replacement would change file owner or group")?,
            Self::Access => write!(f, "Replacement would change who can access the file")?,
            Self::SizeChanged => write!(f, "File size changed during copy")?,
            Self::TagsChanged => {
                write!(f, "Tags changed on disk. Refused to overwrite newer values")?;
            }
            Self::PicturesChanged => write!(
                f,
                "Another program has changed the pictures in this file. Save again, or edit them \
                 again if you had done that"
            )?,
            Self::ChangedDuringSave => write!(f, "File changed during save")?,
            Self::Stopped => write!(f, "The save was stopped")?,
            Self::Verification => write!(
                f,
                "Verification failed. The saved fields differ from the requested values"
            )?,
            Self::Io(_) => write!(f, "Cannot access the file")?,
            Self::Sheet(_) => write!(f, "{SHEET}")?,
            Self::Unreadable(_) => write!(f, "Cannot read audio metadata")?,
            Self::Write(_) => write!(f, "Cannot save audio metadata")?,
            Self::NotPlayable(reason) => write!(f, "The file cannot be played: {reason}")?,
            Self::UnsupportedFormat(format) => write!(f, "{format} is not supported")?,
            Self::InvalidValue { field, reason } => {
                write!(f, "{}: {reason}", name(field))?;
            }
            Self::Id3Layout => write!(
                f,
                "The ID3 tag is damaged or uses an unsupported feature. Saving could lose part of it"
            )?,
            Self::MatroskaLayout(reason) => {
                write!(f, "The Matroska file cannot take the tags: {reason}")?;
            }
            Self::DsdLayout(reason) => {
                write!(f, "The DSD file cannot take the tags: {reason}")?;
            }
            Self::NotRemoved(tag, reason) => {
                write!(
                    f,
                    "The {} tag cannot be removed: {reason}",
                    tag.english_name()
                )?;
            }
            Self::ReadOnly(tag) => write!(
                f,
                "The {} tag marks something as read-only that this would change",
                tag.english_name()
            )?,
        }
        let mut cause = self.source();
        while let Some(error) = cause {
            write!(f, ": {error}")?;
            cause = error.source();
        }
        Ok(())
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Io(e) | Self::Unreadable(e) | Self::Write(e) => Some(e.as_ref()),
            Self::Sheet(e) => Some(e),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write(f, None)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.into())
    }
}

fn contains_io(error: &(dyn StdError + 'static)) -> bool {
    std::iter::successors(Some(error), |&e| e.source()).any(<dyn StdError>::is::<std::io::Error>)
}

impl From<FileParseError> for Error {
    fn from(error: FileParseError) -> Self {
        if contains_io(&error) {
            Self::Io(error.into())
        } else {
            Self::Unreadable(error.into())
        }
    }
}
impl From<FileEncodingError> for Error {
    fn from(error: FileEncodingError) -> Self {
        if contains_io(&error) {
            Self::Io(error.into())
        } else {
            Self::Write(error.into())
        }
    }
}
