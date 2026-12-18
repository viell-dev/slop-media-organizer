use super::{Custom, Field};
use lofty::error::{FileEncodingError, FileParseError, UnknownFormatError};
use std::{error::Error as StdError, fmt, io};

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

    /// The message, calling a custom tag by its name, which only its definition knows. The
    /// plain message calls a field by its column title, which a custom tag lacks.
    #[must_use]
    pub fn describe(&self, custom: &Custom) -> String {
        struct Named<'a>(&'a Error, Option<&'a str>);
        impl fmt::Display for Named<'_> {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.write(f, self.1)
            }
        }
        let name = match self {
            Self::UnsupportedField(Field::Custom(id))
            | Self::InvalidValue {
                field: Field::Custom(id),
                ..
            } => custom.get(*id).map(|tag| tag.name.as_str()),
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
                    io::ErrorKind::PermissionDenied => {
                        "Cannot access the file: permission denied".to_owned()
                    }
                    io::ErrorKind::NotFound => "Cannot access the file: not found".to_owned(),
                    _ => format!("Cannot access the file: {error}"),
                }
            }
            Self::Unreadable(_) if causes.any(<dyn StdError>::is::<UnknownFormatError>) => {
                "Not a recognized audio file".to_owned()
            }
            Self::Unreadable(_) => DAMAGED.to_owned(),
            Self::UnsupportedFormat(_) => "Unsupported audio format".to_owned(),
            // The other failures come from editing and saving, and are short already.
            _ => self.to_string(),
        }
    }

    /// Write the message, calling the field it is about `name`, or else by its title.
    fn write(&self, f: &mut fmt::Formatter<'_>, name: Option<&str>) -> fmt::Result {
        let name = |field: &Field| name.unwrap_or(field.title());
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
            Self::UnsupportedField(field) => {
                write!(f, "The selected tag cannot store {}", name(field))?;
            }
            Self::InvalidValue { field, reason } => {
                write!(f, "Cannot edit {}: {reason}", name(field))?;
            }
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
