//! The names of library folders in lists.

use std::{
    borrow::Cow,
    collections::HashMap,
    ffi::OsStr,
    path::{Path, PathBuf},
};

use super::Root;
use crate::folder::root_name;

/// The names of library folders. Where several have the same one, as much of the path above follows
/// in parentheses as tells them apart, such as `Music (old)` and `Music (new)`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Names {
    /// Those that need more than the last part of their path.
    longer: HashMap<PathBuf, String>,
}

impl Names {
    /// Compare the names of these folders, which are those of all libraries.
    #[must_use]
    pub fn new(roots: &[Root]) -> Self {
        let mut same = HashMap::<&OsStr, Vec<&Path>>::new();
        for Root { path, .. } in roots {
            same.entry(root_name(path)).or_default().push(path);
        }
        let mut longer = HashMap::new();
        for (name, paths) in same.into_iter().filter(|(_, paths)| paths.len() > 1) {
            for &path in &paths {
                let differs = |parts: &usize| {
                    let mut others = paths.iter().filter(|other| **other != path);
                    others.all(|other| above(other, *parts) != above(path, *parts))
                };
                let parts = (1..path.components().count()).find(differs);
                let above = above(path, parts.unwrap_or(usize::MAX));
                let name = format!("{} ({})", name.display(), above.display());
                longer.insert(path.to_owned(), name);
            }
        }
        Self { longer }
    }

    /// The name of the library folder at `path`: the last part of the path, or all of it for `/`,
    /// and what tells it apart if need be.
    #[must_use]
    pub fn of<'a>(&'a self, path: &'a Path) -> Cow<'a, str> {
        match self.longer.get(path) {
            Some(name) => name.into(),
            None => root_name(path).to_string_lossy(),
        }
    }

    /// The folder of a file: from the name of the library folder at `root` down. The file's `path`
    /// is relative to that folder.
    pub(super) fn folder_of<'a>(&'a self, root: &'a Path, path: &'a Path) -> Cow<'a, str> {
        let name = self.of(root);
        match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                let folder = Path::new(&*name).join(parent);
                folder.to_string_lossy().into_owned().into()
            }
            _ => name,
        }
    }
}

/// The last `parts` of the path of the folder above, or the whole path if it has no more.
fn above(path: &Path, parts: usize) -> &Path {
    let above = path.parent().unwrap_or(path);
    let start = above.ancestors().nth(parts);
    let last = start.and_then(|start| above.strip_prefix(start).ok());
    last.unwrap_or(above)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{LibraryId, RootId};

    /// The names of library folders at these paths, each in another library.
    fn names<const N: usize>(paths: [&str; N]) -> [String; N] {
        let roots: Vec<_> = (1..)
            .zip(paths)
            .map(|(id, path)| Root {
                id: RootId(id),
                library: LibraryId(id),
                path: path.into(),
            })
            .collect();
        let names = Names::new(&roots);
        paths.map(|path| names.of(Path::new(path)).into_owned())
    }

    /// Paths use the separator of the system.
    fn slashes(names: &[String]) -> Vec<String> {
        names.iter().map(|name| name.replace('\\', "/")).collect()
    }

    #[test]
    fn only_equal_names_get_the_folder_above() {
        assert_eq!(
            names(["/mnt/old/Music", "/mnt/Podcasts", "/"]),
            ["Music", "Podcasts", "/"]
        );
        assert_eq!(
            names(["/mnt/old/Music", "/mnt/Podcasts", "/mnt/new/Music"]),
            ["Music (old)", "Podcasts", "Music (new)"]
        );
        // Another case is another name.
        assert_eq!(
            names(["/mnt/old/Music", "/mnt/new/music"]),
            ["Music", "music"]
        );
    }

    #[test]
    fn equal_folders_above_take_more_of_the_path() {
        let found = names([
            "/mnt/a/Audio/Music",
            "/mnt/b/Audio/Music",
            "/mnt/b/Sound/Music",
        ]);
        let expected = ["Music (a/Audio)", "Music (b/Audio)", "Music (Sound)"];
        assert_eq!(slashes(&found), expected);
        let found = names(["/a/x/Audio/Music", "/b/x/Audio/Music"]);
        assert_eq!(slashes(&found), ["Music (a/x/Audio)", "Music (b/x/Audio)"]);
        // One path ends like the other.
        let found = names(["/Audio/Music", "/mnt/Audio/Music"]);
        assert_eq!(slashes(&found), ["Music (/Audio)", "Music (mnt/Audio)"]);
    }

    #[test]
    fn a_folder_at_the_top_shows_the_top() {
        let found = names(["/Music", "/mnt/Music"]);
        assert_eq!(found, ["Music (/)", "Music (mnt)"]);
    }

    #[cfg(windows)]
    #[test]
    fn drives_and_shares_are_told_apart() {
        assert_eq!(
            names([
                r"C:\Music",
                r"M:\Music",
                r"M:\Audio\Music",
                r"\\nas\media\Music"
            ]),
            [
                r"Music (C:\)",
                r"Music (M:\)",
                "Music (Audio)",
                r"Music (\\nas\media\)"
            ]
        );
        assert_eq!(
            names([r"C:\Audio\Music", r"M:\Audio\Music"]),
            [r"Music (C:\Audio)", r"Music (M:\Audio)"]
        );
        assert_eq!(names([r"C:\", r"M:\"]), [r"C:\", r"M:\"]);
    }

    #[test]
    fn a_name_is_short_again_without_the_other_folder() {
        let [old, new] = ["/mnt/old/Music", "/mnt/new/Music"];
        assert_eq!(names([old, new]), ["Music (old)", "Music (new)"]);
        assert_eq!(names([old]), ["Music"]);
        assert_eq!(names([new]), ["Music"]);
    }
}
