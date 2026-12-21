//! What went wrong with files and folders, for the user to read.

use std::{
    borrow::Cow,
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
};

use crate::folder::{printable, root_name};

/// Something that went wrong, with the file or folder it is about.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Issue {
    failure: &'static str,
    path: PathBuf,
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
            detail: (detail != reason).then_some(detail),
            reason,
        }
    }

    /// The full path of the file or folder.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// What failed, with the name of the file or folder.
    #[must_use]
    pub fn title(&self) -> String {
        file_title(self.failure, &self.path)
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

/// A list entry heading with the name of the file or folder.
#[must_use]
pub fn file_title(heading: &str, path: &Path) -> String {
    let name = printable(root_name(path).to_string_lossy());
    format!("{heading}: {name}")
}

/// The folder it is in by its name and the one of the folder above, such as
/// `…/Artist/Album/`, or nothing for `/`.
#[must_use]
pub fn place(path: &Path) -> Option<String> {
    let parent = path.parent()?;
    let names: Vec<_> = parent.iter().map(OsStr::to_string_lossy).collect();
    // The first one is the root folder.
    Some(match &names[..] {
        [_, .., above, name] if names.len() > 3 => {
            printable(format!("…/{above}/{name}/").into()).into_owned()
        }
        _ => folder(path)?,
    })
}

/// The full path of the folder it is in, or nothing for `/`.
#[must_use]
pub fn folder(path: &Path) -> Option<String> {
    // Joining nothing adds the slash at the end.
    let folder = path.parent()?.join("");
    Some(printable(folder.to_string_lossy()).into_owned())
}

/// Why the system refused access to a file or folder, to end a short reason with.
#[must_use]
pub fn access_reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "permission denied".to_owned(),
        io::ErrorKind::NotFound => "not found".to_owned(),
        _ => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            assert_eq!(super::place(issue.path()).as_deref(), place);
            assert_eq!(super::folder(issue.path()).as_deref(), folder);
        }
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
