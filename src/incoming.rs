//! The folder for new files at the top of a library folder, where they wait until the user has
//! checked their tags and sorts them into the collection with **Rename Files**.

use std::{
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
};

use crate::paths;

/// Its name. That is the same in every language, as several computers can use a collection.
pub const NAME: &str = "incoming";

/// The folder in which earlier versions put converted files.
const FORMER: &str = "converted";

/// What it is called in a library folder. One that is there can have other capitals.
pub(crate) fn name_in(library: &Path) -> OsString {
    let items = fs::read_dir(library).into_iter().flatten().flatten();
    let folders = items.filter(|item| item.file_type().is_ok_and(|kind| kind.is_dir()));
    let names = folders.map(|folder| folder.file_name());
    let alike = names.filter(|name| name.eq_ignore_ascii_case(NAME));
    let name = alike.min_by_key(|name| name != NAME);
    name.unwrap_or_else(|| NAME.into())
}

/// The one that a file of this library folder is in, if it is in there.
pub(crate) fn around(file: &Path, library: &Path) -> Option<PathBuf> {
    let folder = paths::within(file, library)?.parent()?;
    let first = folder.iter().next()?;
    first
        .eq_ignore_ascii_case(NAME)
        .then(|| library.join(first))
}

/// A folder, given by its path in a library folder, without the one for new files around it.
pub(crate) fn without(folder: &Path) -> &Path {
    let mut parts = folder.components();
    let is_new = |name: &OsStr| {
        [NAME, FORMER]
            .iter()
            .any(|new| name.eq_ignore_ascii_case(new))
    };
    match parts.next() {
        Some(first) if is_new(first.as_os_str()) => parts.as_path(),
        _ => folder,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_is_there_is_used_whatever_its_capitals() {
        let library = tempfile::tempdir().unwrap();
        let library = library.path();
        assert_eq!(name_in(&library.join("Gone")), NAME);
        assert_eq!(name_in(library), NAME);
        // This is no folder.
        fs::write(library.join("INCOMING"), "").unwrap();
        assert_eq!(name_in(library), NAME);
        fs::remove_file(library.join("INCOMING")).unwrap();
        fs::create_dir(library.join("Incoming")).unwrap();
        assert_eq!(name_in(library), "Incoming");
        if cfg!(target_os = "linux") {
            fs::create_dir(library.join(NAME)).unwrap();
            assert_eq!(name_in(library), NAME);
        }
    }

    #[test]
    fn only_the_folder_at_the_top_is_the_one_for_new_files() {
        let library = Path::new("Music");
        let around = |file: &str| around(&library.join(file), library);
        assert_eq!(around("incoming/a.flac"), Some(library.join("incoming")));
        assert_eq!(around("Incoming/B/a.flac"), Some(library.join("Incoming")));
        for other in [
            "incoming",
            "a.flac",
            "B/incoming/a.flac",
            "converted/a.flac",
        ] {
            assert_eq!(around(other), None, "{other}");
        }
        for (folder, rest) in [
            ("incoming/Low Tide/CD 1", "Low Tide/CD 1"),
            ("Converted/Low Tide", "Low Tide"),
            ("incoming", ""),
            ("Low Tide/incoming", "Low Tide/incoming"),
            ("", ""),
        ] {
            assert_eq!(without(Path::new(folder)), Path::new(rest), "{folder}");
        }
    }
}
