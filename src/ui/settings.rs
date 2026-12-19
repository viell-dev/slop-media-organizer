//! What the user chooses in **Settings**, the file that keeps it, and the dialog.

mod audio;
mod dialog;
mod navigation;
mod search;

use std::path::Path;

use gtk::glib;
use slop_media_organizer::{library::Library, player::ReplayGain, tags::Custom};

pub(super) use self::dialog::open;
use self::search::Search;
use super::{key_file, library::Layout};

/// Where the settings file has the default of **Include Subfolders**.
const SUBFOLDERS: (&str, &str) = ("Navigation", "include-subfolders");

/// What there is to choose about that depends on the library.
pub(super) struct Known {
    pub(super) libraries: Vec<Library>,
    pub(super) custom: Custom,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Settings {
    /// The groups of the navigation pane.
    pub(super) navigation: Layout,
    /// Whether library folders start with the files in their subfolders. It does not apply to
    /// **Locations**.
    pub(super) subfolders: bool,
    /// What searches look at.
    pub(super) search: Search,
    /// Which stored gain evens out how loud files are.
    pub(super) replay_gain: ReplayGain,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            navigation: Layout::default(),
            subfolders: true,
            search: Search::default(),
            replay_gain: ReplayGain::Off,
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
            search: Search::load(&file),
            replay_gain: audio::load(&file).unwrap_or(default.replay_gain),
        }
    }

    pub(super) fn store(&self, path: &Path) -> Result<(), String> {
        key_file::change(path, |file| {
            self.navigation.store(file);
            file.set_boolean(SUBFOLDERS.0, SUBFOLDERS.1, self.subfolders);
            self.search.store(file);
            audio::store(self.replay_gain, file);
        })
    }

    /// The settings with each thing there is to choose about, such as every library.
    fn complete(&self, known: &Known) -> Self {
        Self {
            navigation: self.navigation.complete(&known.libraries),
            subfolders: self.subfolders,
            search: self.search.complete(&known.custom),
            replay_gain: self.replay_gain,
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
        let mut settings = Settings::default().complete(&Known {
            libraries: Vec::new(),
            custom: Custom::default(),
        });
        settings.navigation.move_group(0, 2);
        settings.subfolders = false;
        settings.replay_gain = ReplayGain::Album;
        settings.store(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);

        fs::write(
            &path,
            "[Navigation]\ninclude-subfolders=maybe\n[Playback]\nreplay-gain=loud\n[Later]\nnew=1\n",
        )
        .unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        // What a later version keeps in the file stays there.
        settings.store(&path).unwrap();
        assert_eq!(key_file::read(&path).string("Later", "new").unwrap(), "1");
        assert!(settings.store(directory.path()).is_err());
    }
}
