//! What the user chooses in **Settings**, the file that keeps it, and the dialog.

mod dialog;
mod navigation;

use std::path::Path;

use gtk::glib;
use slop_media_organizer::library::Library;

pub(super) use self::dialog::open;
use super::{key_file, library::Layout};

/// Where the settings file has the default of **Include Subfolders**.
const SUBFOLDERS: (&str, &str) = ("Navigation", "include-subfolders");

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Settings {
    /// The groups of the navigation pane.
    pub(super) navigation: Layout,
    /// Whether library folders start with the files in their subfolders. It does not apply to
    /// **Locations**.
    pub(super) subfolders: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            navigation: Layout::default(),
            subfolders: true,
        }
    }
}

impl Settings {
    /// Read the settings from the file at `path`. Those that it lacks have their defaults.
    pub(super) fn load(path: &Path) -> Self {
        let file = key_file::read(path);
        let default = Self::default();
        Self {
            navigation: Layout::load(&file),
            subfolders: flag(&file, SUBFOLDERS).unwrap_or(default.subfolders),
        }
    }

    pub(super) fn store(&self, path: &Path) -> Result<(), String> {
        key_file::change(path, |file| {
            self.navigation.store(file);
            file.set_boolean(SUBFOLDERS.0, SUBFOLDERS.1, self.subfolders);
        })
    }

    /// The settings with each thing there is to choose about, such as every library.
    fn complete(&self, libraries: &[Library]) -> Self {
        Self {
            navigation: self.navigation.complete(libraries),
            ..self.clone()
        }
    }
}

fn flag(file: &glib::KeyFile, (section, key): (&str, &str)) -> Option<bool> {
    file.boolean(section, key).ok()
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn settings_are_kept_and_missing_ones_have_their_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config/settings.ini");
        assert_eq!(Settings::load(&path), Settings::default());
        let mut settings = Settings::default().complete(&[]);
        settings.navigation.move_group(0, 2);
        settings.subfolders = false;
        settings.store(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);

        fs::write(
            &path,
            "[Navigation]\ninclude-subfolders=maybe\n[Later]\nnew=1\n",
        )
        .unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        // What a later version keeps in the file stays there.
        settings.store(&path).unwrap();
        assert_eq!(key_file::read(&path).string("Later", "new").unwrap(), "1");
        assert!(settings.store(directory.path()).is_err());
    }
}
