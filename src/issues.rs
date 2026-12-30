//! What went wrong with files and folders, for the user to read.

use std::{
    borrow::Cow,
    io,
    path::{Component, MAIN_SEPARATOR as SLASH, Path, PathBuf},
};

use crate::{
    folder::{printable, root_name},
    tr, tr_mark, translation,
};

/// Something that went wrong, with the file or folder it is about.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Issue {
    failure: &'static str,
    path: PathBuf,
    /// The song within the file, if it is about that.
    song: Option<u32>,
    reason: String,
    detail: Option<String>,
}

impl Issue {
    /// An issue with the file or folder at `path`: what failed, such as `Failed to save`, why in
    /// plain language, and the full message if that says more.
    #[must_use]
    pub fn new(
        failure: &'static str,
        path: impl Into<PathBuf>,
        reason: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        let (reason, detail) = (reason.into(), detail.into());
        Self {
            failure,
            path: path.into(),
            song: None,
            detail: (detail != reason).then_some(detail),
            reason,
        }
    }

    /// The same for a song within the file, by its number.
    #[must_use]
    pub fn of_song(self, song: Option<u32>) -> Self {
        Self { song, ..self }
    }

    /// The full path of the file or folder.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What failed, with the name of the file or folder.
    #[must_use]
    pub fn title(&self) -> String {
        file_title(self.failure, &self.path, self.song)
    }

    /// Why it failed, in plain language.
    #[must_use]
    pub fn reason(&self) -> Cow<'_, str> {
        printable(Cow::Borrowed(&self.reason))
    }

    /// The full message, if it says more than the reason.
    #[must_use]
    pub fn detail(&self) -> Option<Cow<'_, str>> {
        let detail = self.detail.as_deref()?;
        Some(printable(Cow::Borrowed(detail)))
    }
}

/// A list entry heading with the name of the file or folder, and with the number of the song within
/// the file if it is about that.
#[must_use]
pub fn file_title(heading: &str, path: &Path, song: Option<u32>) -> String {
    let name = printable(root_name(path).to_string_lossy());
    match song {
        Some(song) => tr!(
            // Translators: {heading} is the issue or change, {song} the subtrack number and
            // {name} the name of the file that contains it.
            "{heading}: Subtrack {song} of {name}",
            heading,
            song,
            name
        ),
        None => tr!(
            // Translators: {heading} is the issue or change, {name} a file or folder name.
            "{heading}: {name}",
            heading,
            name
        ),
    }
}

/// The folder it is in by its name and the one of the folder above, such as
/// `…/Artist/Album/`, or nothing for `/`.
#[must_use]
pub fn place(path: &Path) -> Option<String> {
    // Without the top of the file system and the drive.
    let names = path.parent()?.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    });
    let names: Vec<_> = names.collect();
    Some(match &names[..] {
        [_, .., above, name] => {
            let place = format!("…{SLASH}{above}{SLASH}{name}{SLASH}");
            printable(place.into()).into_owned()
        }
        _ => folder(path)?,
    })
}

/// The full path of the folder it is in, or nothing for `/`.
#[must_use]
pub fn folder(path: &Path) -> Option<String> {
    // Joining nothing adds the slash at the end.
    Some(full(&path.parent()?.join("")))
}

/// The full path of the file or folder itself.
#[must_use]
pub fn full(path: &Path) -> String {
    printable(path.to_string_lossy()).into_owned()
}

const DENIED: &str = tr_mark!(
    // Translators: A reason in “Cannot access the file: {reason}”.
    "permission denied"
);
const NOT_FOUND: &str = tr_mark!(
    // Translators: A reason in “Cannot access the file: {reason}”.
    "not found"
);
const IN_USE: &str = tr_mark!(
    // Translators: A reason in “Cannot access the file: {reason}”. “It” is the file.
    "another program is using it"
);

pub(crate) const NOT_UNICODE: &str = tr_mark!(
    // Translators: In “Cannot access it: {reason}”, about a file or folder.
    "its name is not valid Unicode"
);
pub(crate) const OTHER_NAME: &str = tr_mark!(
    // Translators: In “Cannot access it: {reason}”. Windows would open a different file or folder.
    "Windows takes its name for another one"
);

/// Why the system refused access to a file or folder, to end a short reason with.
#[must_use]
pub fn access_reason(error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::InvalidFilename {
        return display_access_reason(&error.to_string()).to_owned();
    }
    access_message(error).map_or_else(
        || error.to_string(),
        |key| translation::find(key).to_owned(),
    )
}

pub(crate) fn english_access_reason(error: &io::Error) -> String {
    access_message(error).map_or_else(|| error.to_string(), str::to_owned)
}

fn access_message(error: &io::Error) -> Option<&'static str> {
    match error.kind() {
        io::ErrorKind::PermissionDenied => Some(DENIED),
        io::ErrorKind::NotFound => Some(NOT_FOUND),
        _ if is_in_use(error) => Some(IN_USE),
        _ => None,
    }
}

/// A reason from the index or a filename check. Leave any other system error as it was.
pub(crate) fn display_access_reason(reason: &str) -> &str {
    match reason {
        DENIED | NOT_FOUND | IN_USE | NOT_UNICODE | OTHER_NAME => translation::find(reason),
        _ => reason,
    }
}

/// Whether Windows keeps a file from this program because another one has it open or has locked a
/// part of it. Other systems do not.
pub(crate) fn is_in_use(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::slashes;

    #[test]
    fn an_issue_names_what_failed_and_where() {
        let issue = |path: &str| Issue::new("Failed to read", path, "Damaged", "Bad\0 frame");
        for (path, title, place, folder) in [
            (
                "/music/Artist/Album/a.flac",
                "Failed to read: a.flac",
                Some("…/Artist/Album/"),
                Some("/music/Artist/Album/"),
            ),
            // Nothing is left out of a short path.
            (
                "/music/Album/a\0.flac",
                "Failed to read: a\u{2400}.flac",
                Some("/music/Album/"),
                Some("/music/Album/"),
            ),
            ("/music", "Failed to read: music", Some("/"), Some("/")),
            ("/", "Failed to read: /", None, None),
        ] {
            let issue = issue(path);
            assert_eq!(issue.title(), title);
            let found = super::place(issue.path()).map(slashes);
            assert_eq!(found.as_deref(), place);
            let found = super::folder(issue.path()).map(slashes);
            assert_eq!(found.as_deref(), folder);
        }
    }

    #[cfg(windows)]
    #[test]
    fn places_on_windows_have_a_drive_or_a_share() {
        for (path, place, folder) in [
            (
                r"C:\Music\Artist\Album\a.flac",
                r"…\Artist\Album\",
                r"C:\Music\Artist\Album\",
            ),
            (
                r"C:\Music\Album\a.flac",
                r"C:\Music\Album\",
                r"C:\Music\Album\",
            ),
            (
                r"\\server\Music\A\B\C\a.flac",
                r"…\B\C\",
                r"\\server\Music\A\B\C\",
            ),
        ] {
            let path = Path::new(path);
            assert_eq!(super::place(path).as_deref(), Some(place));
            assert_eq!(super::folder(path).as_deref(), Some(folder));
        }
        assert_eq!(super::place(Path::new(r"C:\")), None);
        let used = io::Error::from_raw_os_error(32);
        assert_eq!(access_reason(&used), "another program is using it");
    }

    #[test]
    fn the_full_message_is_given_where_it_says_more() {
        let issue = Issue::new("Failed to read", "/a", "Damaged", "Bad\0 frame");
        assert_eq!(issue.reason(), "Damaged");
        assert_eq!(issue.detail().as_deref(), Some("Bad\u{2400} frame"));
        let issue = Issue::new("Skipped", "/a", "No match", "No match");
        assert_eq!(
            (issue.reason().as_ref(), issue.detail()),
            ("No match", None)
        );
    }
}
