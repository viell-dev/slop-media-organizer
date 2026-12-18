use super::{Custom, Field};
use lofty::error::{FileEncodingError, FileParseError};
use std::{error::Error as StdError, fmt};

type Cause = Box<dyn StdError + Send + Sync>;

/// A failure inspecting or editing one audio file.
#[derive(Debug)]
pub enum Error {
    /// File access failed, possibly inside the decoder or writer.
    Io(Cause),
    /// The decoder could not identify or parse the stream or tag.
    Unreadable(Cause),
    /// Recognized container without an editor.
    UnsupportedFormat(lofty::file::FileType),
    /// The selected tag has no mapping for this field.
    UnsupportedField(Field),
    /// The field cannot accept the requested edit.
    InvalidValue {
        /// Field to correct.
        field: Field,
        /// Constraint violated by the edit.
        reason: &'static str,
    },
    /// The ID3 tag holds data that an edit cannot preserve.
    Id3Layout,
    /// The ID3 tag marks a frame the edit would replace as read-only.
    Id3ReadOnly,
    /// The path now refers to another file.
    Replaced,
    /// The original cannot safely be replaced.
    FileKind,
    /// The original cannot be opened for writing.
    NotWritable,
    /// The temporary file has different ownership.
    Ownership,
    /// The source length changed while copying.
    SizeChanged,
    /// The selected tag no longer matches the loaded fields.
    TagsChanged,
    /// The source changed after it was opened.
    ChangedDuringSave,
    /// The written copy did not match the requested fields.
    Verification,
    /// The encoder could not save the tag.
    Write(Cause),
}

impl Error {
    pub(super) fn invalid(field: Field, reason: &'static str) -> Self {
        Self::InvalidValue { field, reason }
    }

    /// The message with a custom tag called by its name, which only its definition knows.
    #[must_use]
    pub fn describe(&self, custom: &Custom) -> String {
        let text = self.to_string();
        let (Self::InvalidValue { field, .. } | Self::UnsupportedField(field)) = self else {
            return text;
        };
        match field {
            Field::Custom(id) => custom.get(*id).map_or(text.clone(), |tag| {
                text.replacen(&format!("{field:?}"), &tag.name, 1)
            }),
            _ => text,
        }
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Io(e) | Self::Unreadable(e) | Self::Write(e) => Some(e.as_ref()),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Replaced => write!(f, "File replaced or link retargeted. Reopen the folder")?,
            Self::FileKind => write!(
                f,
                "Expected a regular file without hard links or special mode bits"
            )?,
            Self::NotWritable => write!(f, "File is read-only or not writable")?,
            Self::Ownership => write!(f, "Replacement would change file owner or group")?,
            Self::SizeChanged => write!(f, "File size changed during copy")?,
            Self::TagsChanged => {
                write!(f, "Tags changed on disk. Refused to overwrite newer values")?;
            }
            Self::ChangedDuringSave => write!(f, "File changed during save")?,
            Self::Verification => write!(
                f,
                "Verification failed. The saved fields differ from the requested values"
            )?,
            Self::Io(_) => write!(f, "Cannot access audio file")?,
            Self::Unreadable(_) => write!(f, "Cannot read audio metadata")?,
            Self::Write(_) => write!(f, "Cannot save audio metadata")?,
            Self::UnsupportedFormat(format) => {
                write!(f, "Editing {format:?} files is unsupported")?;
            }
            Self::UnsupportedField(field) => write!(f, "The selected tag cannot store {field:?}")?,
            Self::InvalidValue { field, reason } => write!(f, "Cannot edit {field:?}: {reason}")?,
            Self::Id3Layout => write!(
                f,
                "The ID3 tag is damaged or uses an unsupported feature. Saving could lose part of it"
            )?,
            Self::Id3ReadOnly => write!(f, "The ID3 tag marks this field as read-only")?,
        }
        let mut cause = self.source();
        while let Some(error) = cause {
            write!(f, ": {error}")?;
            cause = error.source();
        }
        Ok(())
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
