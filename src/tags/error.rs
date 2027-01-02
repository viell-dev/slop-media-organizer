use super::{Custom, Field, TagKind};
use crate::{
    issues::{display_access_reason, english_access_reason},
    player, tr, tr_mark, translation,
};
use lofty::error::{FileEncodingError, FileParseError, UnknownFormatError};
use std::{borrow::Cow, error::Error as StdError, fmt, io};

type Cause = Box<dyn StdError + Send + Sync>;

const ACCESS: &str = tr_mark!("Cannot access the file");
const SHEET: &str = tr_mark!("The CUE sheet beside it could not be read");

// After a failed replacement on a share, the old name may already be taken.
// Keep the recovery path separate from the system error until the editor shows it.
#[cfg(windows)]
#[derive(Debug)]
pub(super) struct Displaced {
    pub(super) error: io::Error,
    pub(super) path: std::path::PathBuf,
}

#[cfg(windows)]
impl fmt::Display for Displaced {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}. The file is now {}", self.error, self.path.display())
    }
}

#[cfg(windows)]
impl StdError for Displaced {}

/// A failure inspecting or editing one audio file.
#[derive(Debug)]
pub enum Error {
    /// File access failed, possibly inside the decoder or writer.
    Io(Cause),
    /// File access failed while the new file took the place of the old one, and nothing says which
    /// of them is there. If it is neither, the new one gets its name as soon as the drive can be
    /// read.
    Unsettled(io::Error),
    /// The CUE sheet beside the file is there, but cannot be read.
    Sheet(io::Error),
    /// The decoder could not identify or parse the stream or tag.
    Unreadable(Cause),
    /// The player cannot open the video, with the reason.
    NotPlayable(String),
    /// A recognized format that cannot be read, with the full English message.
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
    /// The chapters in an MP4 file cannot safely be moved.
    Mp4Layout,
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
        let message = self.message(Some(custom));
        let Some(first) = self.source() else {
            return message;
        };
        #[cfg(windows)]
        if let Some(error) = first.downcast_ref::<io::Error>()
            && let Some(moved) = error.get_ref().and_then(|e| e.downcast_ref::<Displaced>())
        {
            return tr!(
                // Translators: A save failed. {path} is where to find the original file.
                "Cannot access the file: {error}. The file is now {path}",
                error = moved.error,
                path = moved.path.display()
            );
        }
        tr!("{message}: {cause}", message, cause = Causes(first))
    }

    // Only the editor supplies names. The index and diagnostics use the English text.
    fn message(&self, custom: Option<&Custom>) -> String {
        let text = match self {
            Self::Replaced => {
                tr_mark!("Another file has taken its place. Open it again to edit it")
            }
            Self::FileKind => {
                tr_mark!(
                    // Translators: A hard link is a second name of a file. Both have the same content.
                    "The file has a hard link or special permissions, so a save cannot replace it. \
                     Edit a copy of it instead"
                )
            }
            Self::NotWritable => tr_mark!("File is read-only or not writable"),
            Self::FolderNotWritable => {
                tr_mark!("Cannot save the file because its folder cannot be changed")
            }
            Self::Ownership => tr_mark!("Replacement would change file owner or group"),
            Self::Access => tr_mark!("Replacement would change who can access the file"),
            Self::SizeChanged => tr_mark!("File size changed during copy"),
            Self::TagsChanged => {
                tr_mark!("Tags changed on disk. Refused to overwrite newer values")
            }
            Self::PicturesChanged => tr_mark!(
                "Another program has changed the pictures in this file. Save again, or edit them \
                 again if you had done that"
            ),
            Self::ChangedDuringSave => tr_mark!("File changed during save"),
            Self::Stopped => tr_mark!("The save was stopped"),
            Self::Verification => {
                tr_mark!("Verification failed. The saved fields differ from the requested values")
            }
            Self::Io(_) | Self::Unsettled(_) => ACCESS,
            Self::Sheet(_) => SHEET,
            Self::Unreadable(_) => tr_mark!("Cannot read audio metadata"),
            Self::Write(_) => tr_mark!("Cannot save audio metadata"),
            Self::Id3Layout => tr_mark!(
                "The ID3 tag is damaged or uses an unsupported feature. Saving could lose part of it"
            ),
            Self::Mp4Layout => tr_mark!(
                "Cannot save audio metadata: The app cannot safely move the chapters in this MP4 file"
            ),
            Self::UnsupportedFormat(message) => message,
            Self::InvalidValue { field, reason } => return invalid_value(*field, reason, custom),
            Self::NotPlayable(reason) => {
                return match custom {
                    None => format!("The file cannot be played: {reason}"),
                    Some(_) => not_playable(reason),
                };
            }
            Self::MatroskaLayout(reason) => {
                return match custom {
                    None => format!("The Matroska file cannot take the tags: {reason}"),
                    Some(_) => tr!(
                        "The Matroska file cannot take the tags: {reason}",
                        reason = translation::find(reason)
                    ),
                };
            }
            Self::DsdLayout(reason) => {
                return match custom {
                    None => format!("The DSD file cannot take the tags: {reason}"),
                    Some(_) => tr!(
                        "The DSD file cannot take the tags: {reason}",
                        reason = translation::find(reason)
                    ),
                };
            }
            Self::NotRemoved(tag, reason) => {
                return match custom {
                    None => format!("The {} tag cannot be removed: {reason}", tag.english_name()),
                    Some(_) => tr!(
                        "The {tag} tag cannot be removed: {reason}",
                        tag = tag.name(),
                        reason = translation::find(reason)
                    ),
                };
            }
            Self::ReadOnly(tag) => {
                return match custom {
                    None => format!(
                        "The {} tag marks something as read-only that this would change",
                        tag.english_name()
                    ),
                    Some(_) => tr!(
                        "The {tag} tag marks something as read-only that this would change",
                        tag = tag.name()
                    ),
                };
            }
        };
        if custom.is_some() {
            translation::find(text).to_owned()
        } else {
            text.to_owned()
        }
    }

    /// A short reason in plain language for a file that could not be read, for a list of
    /// files. The full message names the technical cause.
    ///
    /// It tells apart a file that could not be accessed, with the system's reason, one whose
    /// content is no known audio format, a format that is not supported, and damaged tags or
    /// audio data. A truncated file counts as damaged, although reading it fails like an access.
    #[must_use]
    pub fn reason(&self) -> String {
        match self {
            Self::Io(_) | Self::Unsettled(_) | Self::Unreadable(_) | Self::Sheet(_) => {
                display_reason(&self.english_reason()).into_owned()
            }
            _ => self.describe(&Custom::default()),
        }
    }

    /// The stable text that the library stores, including the original cause.
    pub(crate) fn english_reason(&self) -> String {
        const DAMAGED: &str = tr_mark!("Damaged tags or audio data");
        let mut causes = std::iter::successors(self.source(), |&error| error.source());
        match self {
            Self::Io(_) | Self::Unsettled(_) => {
                let Some(error) = causes.find_map(|error| error.downcast_ref::<io::Error>()) else {
                    return ACCESS.to_owned();
                };
                match error.kind() {
                    io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => DAMAGED.to_owned(),
                    _ => format!("{ACCESS}: {}", english_access_reason(error)),
                }
            }
            Self::Unreadable(_) if causes.any(<dyn StdError>::is::<UnknownFormatError>) => {
                tr_mark!("Not a recognized audio file").to_owned()
            }
            Self::Unreadable(_) => DAMAGED.to_owned(),
            Self::Sheet(error) => format!("{SHEET}: {}", english_access_reason(error)),
            // The other messages are short already.
            _ => self.to_string(),
        }
    }
}

fn invalid_value(field: Field, reason: &str, custom: Option<&Custom>) -> String {
    let Some(custom) = custom else {
        return format!("{}: {reason}", field.english_name());
    };
    let name = custom.display_name(field);
    let tag = if name.is_empty() {
        field.display_name()
    } else {
        name
    };
    tr!("{tag}: {reason}", tag, reason = translation::find(reason))
}

fn not_playable(reason: &str) -> String {
    tr!(
        "The file cannot be played: {reason}",
        reason = player::display_reason(reason)
    )
}

/// The index has always stored the short English message. For messages with a cause,
/// the part before the first separator is the key. The cause can have separators of its own.
pub(crate) fn display_reason(reason: &str) -> Cow<'_, str> {
    match reason.split_once(": ") {
        Some((ACCESS, cause)) => tr!(
            "Cannot access the file: {reason}",
            reason = display_access_reason(cause)
        )
        .into(),
        Some((SHEET, cause)) => tr!(
            // Translators: “It” is the audio file beside the CUE sheet.
            "The CUE sheet beside it could not be read: {reason}",
            reason = display_access_reason(cause)
        )
        .into(),
        Some(("The file cannot be played", cause)) => not_playable(cause).into(),
        _ => translation::find(reason).into(),
    }
}

/// Keep technical details in English. When the two messages were the same, they still
/// have to match so the issues window does not offer a second copy as a detail.
pub(crate) fn read_problem<'a>(reason: &'a str, error: &'a str) -> (Cow<'a, str>, Cow<'a, str>) {
    let shown = display_reason(reason);
    let detail = if reason == error {
        shown.clone()
    } else {
        Cow::Borrowed(error)
    };
    (shown, detail)
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(None))?;
        if let Some(first) = self.source() {
            write!(f, ": {}", Causes(first))?;
        }
        Ok(())
    }
}

/// Keep the details from the system or decoder intact in both messages.
struct Causes<'a>(&'a dyn StdError);

impl fmt::Display for Causes<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)?;
        let mut next = self.0.source();
        while let Some(error) = next {
            write!(f, ": {error}")?;
            next = error.source();
        }
        Ok(())
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Io(e) | Self::Unreadable(e) | Self::Write(e) => Some(e.as_ref()),
            Self::Sheet(e) | Self::Unsettled(e) => Some(e),
            _ => None,
        }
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
