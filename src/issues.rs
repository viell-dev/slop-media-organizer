//! What went wrong with files and folders, as a list for the user.

use std::{
    borrow::Cow,
    io,
    path::{Path, PathBuf},
};

use crate::{
    folder::{folder_text, printable, root_name},
    grid::{CellId, FieldId, RecordId, Source},
};

/// Something that went wrong, with the file or folder it is about.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Issue {
    path: PathBuf,
    folder: Option<String>,
    reason: String,
    detail: String,
}

impl Issue {
    /// An issue with the file or folder at `path`: a short reason in plain language, and the
    /// full message.
    #[must_use]
    pub fn new(
        path: impl Into<PathBuf>,
        reason: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            path: path.into(),
            folder: None,
            reason: reason.into(),
            detail: detail.into(),
        }
    }

    /// An issue with the file or folder at `path` within the folder at `root`, such as a library
    /// folder. The list calls the folder it is in by its path from there. An empty path stands
    /// for the folder at `root` itself.
    #[must_use]
    pub fn within(
        root: &Path,
        path: &Path,
        reason: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        if path.as_os_str().is_empty() {
            return Self::new(root, reason, detail);
        }
        Self {
            folder: Some(folder_text(root, path).into_owned()),
            ..Self::new(root.join(path), reason, detail)
        }
    }

    /// The full path of the file or folder.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn name(&self) -> Cow<'_, str> {
        root_name(&self.path).to_string_lossy()
    }

    fn folder_path(&self) -> Cow<'_, str> {
        let folder = self.path.parent();
        folder.map_or(Cow::Borrowed(""), |folder| folder.to_string_lossy())
    }
}

/// Issues as read-only grid records: what each is about, the folder that is in, and the short
/// reason. The reason's [detail](Source::detail) is the full message, and the folder's is its
/// full path.
pub struct Issues(Vec<Issue>);

impl Issues {
    /// The column with the name of the file or folder.
    pub const NAME: FieldId = FieldId(0);
    /// The column with the folder that is in.
    pub const FOLDER: FieldId = FieldId(1);
    /// The column with the short reason.
    pub const REASON: FieldId = FieldId(2);
    const TITLES: [&str; 3] = ["Name", "Folder", "Issue"];

    /// List `issues` in their order.
    #[must_use]
    pub fn new(issues: Vec<Issue>) -> Self {
        Self(issues)
    }
}

impl Source for Issues {
    fn records(&self) -> u32 {
        u32::try_from(self.0.len()).expect("issue count fits u32")
    }

    fn fields(&self) -> usize {
        Self::TITLES.len()
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        Self::TITLES[field.0].into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        let issue = &self.0[record.0 as usize];
        printable(match (field, &issue.folder) {
            (Self::NAME, _) => issue.name(),
            (Self::FOLDER, Some(folder)) => Cow::Borrowed(folder),
            (Self::FOLDER, None) => issue.folder_path(),
            _ => Cow::Borrowed(&issue.reason),
        })
    }

    fn detail(&self, record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        let issue = &self.0[record.0 as usize];
        match field {
            Self::NAME => None,
            Self::FOLDER => Some(printable(issue.folder_path())),
            _ => Some(printable(Cow::Borrowed(&issue.detail))),
        }
    }

    fn editable(&self, _cell: CellId) -> bool {
        false
    }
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
    fn issues_list_names_folders_and_reasons() {
        let issues = Issues::new(vec![
            Issue::within(
                Path::new("/music"),
                Path::new("Album/a.flac"),
                "Damaged",
                "Bad\0 frame",
            ),
            Issue::within(
                Path::new("/music"),
                Path::new(""),
                "Not found",
                "No such file (os error 2)",
            ),
            Issue::new("/", "Broken", "Everything"),
        ]);
        let cells = |record| {
            let record = RecordId(record);
            [Issues::NAME, Issues::FOLDER, Issues::REASON]
                .map(|field| issues.text(record, field).into_owned())
        };
        assert_eq!(issues.records(), 3);
        assert_eq!(cells(0), ["a.flac", "music/Album", "Damaged"]);
        assert_eq!(cells(1), ["music", "/", "Not found"]);
        assert_eq!(cells(2), ["/", "", "Broken"]);
        let detail = |field| issues.detail(RecordId(0), field);
        assert_eq!(detail(Issues::NAME), None);
        assert_eq!(detail(Issues::FOLDER).unwrap(), "/music/Album");
        assert_eq!(detail(Issues::REASON).unwrap(), "Bad\u{2400} frame");
        assert_eq!(issues.title(Issues::REASON), "Issue");
    }
}
