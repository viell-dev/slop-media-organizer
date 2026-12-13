use super::Field;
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
    /// Frame identifiers the ID3v2.3 encoder would discard.
    Id3v23Incompatible(Vec<String>),
    /// The encoder could not save the tag.
    Write(Cause),
}

impl Error {
    pub(super) fn invalid(field: Field, reason: &'static str) -> Self {
        Self::InvalidValue { field, reason }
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
            Self::Io(_) => write!(f, "Cannot access audio file")?,
            Self::Unreadable(_) => write!(f, "Cannot read audio metadata")?,
            Self::Write(_) => write!(f, "Cannot save audio metadata")?,
            Self::UnsupportedFormat(format) => {
                write!(f, "Editing {format:?} files is unsupported")?;
            }
            Self::UnsupportedField(field) => write!(f, "The selected tag cannot store {field:?}")?,
            Self::InvalidValue { field, reason } => write!(f, "Cannot edit {field:?}: {reason}")?,
            Self::Id3v23Incompatible(ids) => write!(
                f,
                "Saving as ID3v2.3 would discard {}. Convert the tag to ID3v2.4 first",
                ids.join(", ")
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
