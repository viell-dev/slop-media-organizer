//! What the user chooses in **Settings**, the file that keeps it, and the dialog.

mod about;
mod advanced;
mod artists;
mod audio;
mod converting;
pub(super) mod dialog;
mod files;
mod lists;
mod mapping;
mod menu_entry;
mod metadata;
mod names;
mod navigation;
mod search;
mod subtracks;
mod tags;
mod updates;
mod values;

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::glib;
use media_organizer::{
    folder::{names::Options, splitting::Rules, values::Rules as ValueRules},
    library::Library,
    menu_entry::{MenuEntry, Opens},
    player::ReplayGain,
    rename::Replacements,
    tags::Custom,
    update::Channel,
};

use self::search::Search;
pub(super) use self::{
    audio::Crossfade,
    converting::KEY as CONVERTING,
    dialog::{Pages, heading, note, open},
};
use super::{
    appearance::Appearance,
    key_file,
    library::{Layout, Updates},
};

/// Whether a chosen folder lists the files in its subfolders too.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Subfolders {
    pub(super) library: bool,
    pub(super) device: bool,
}

const LIBRARY: (&str, &str) = ("Navigation", "include-subfolders");
const DEVICE: (&str, &str) = ("Navigation", "include-device-subfolders");

/// What there is to choose about that depends on the library.
pub(super) struct Known {
    pub(super) libraries: Vec<Library>,
    pub(super) custom: Custom,
    /// What the app knows about newer versions of itself, if it can hear of any.
    pub(super) updates: Option<Rc<Updates>>,
    /// The entry in the application menu, if the app can make one.
    pub(super) menu_entry: Option<MenuEntry>,
    /// The folder for programs.
    pub(super) programs: PathBuf,
    /// Starts the app again, where the settings can do that.
    pub(super) restart: Option<Restart>,
}

/// Starts the app again. It gets the window that asks for that, and what keeps the settings before
/// and says whether it has.
pub(super) type Restart = Rc<dyn Fn(&gtk::Window, &dyn Fn() -> bool)>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Settings {
    /// The theme and colors.
    pub(super) appearance: Appearance,
    /// The groups of the Navigation panel.
    pub(super) navigation: Layout,
    pub(super) subfolders: Subfolders,
    /// What searches look at.
    pub(super) search: Search,
    /// Which stored gain evens out how loud files are.
    pub(super) replay_gain: ReplayGain,
    /// How songs go over into each other while that is turned on.
    pub(super) crossfade: Crossfade,
    /// How the tag editor starts to read tags from file names.
    pub(super) names: Options,
    /// What the names of files do not have when the app writes them.
    pub(super) replacements: Replacements,
    /// The FFmpeg that converts files, instead of the one that the app finds.
    pub(super) converter: Option<PathBuf>,
    /// How the tag editor splits texts with several artists.
    pub(super) splitting: Rules,
    /// How to divide the other tags into values.
    pub(super) values: ValueRules,
    /// Whether the Subtrack Editor saves new subtracks beside the audio file rather than in its tags.
    pub(super) subtracks_beside: bool,
    /// Whether to look for newer versions of the app, if it can update itself.
    pub(super) updates: bool,
    /// How finished a newer version has to be to be offered.
    pub(super) channel: Channel,
    /// Whether the application menu opens this copy of the app. Only the entry there knows that, not
    /// the settings file, so it is only right once [complete](Self::complete).
    pub(super) in_menu: bool,
    /// The definitions of tags, with what a save does to the metadata of files. The library keeps
    /// these, not the settings file, so they are only right once [complete](Self::complete).
    pub(super) tags: Custom,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            navigation: Layout::default(),
            subfolders: Subfolders {
                library: true,
                device: false,
            },
            search: Search::default(),
            replay_gain: ReplayGain::Off,
            crossfade: Crossfade::default(),
            names: Options::default(),
            replacements: Replacements::default(),
            converter: None,
            splitting: Rules::default(),
            values: ValueRules::default(),
            subtracks_beside: false,
            updates: true,
            channel: Channel::default(),
            in_menu: false,
            tags: Custom::default(),
        }
    }
}

impl Settings {
    /// Read the settings from the file at `path`. Those that it lacks have their defaults.
    pub(super) fn load(path: &Path) -> Self {
        let file = key_file::read(path);
        let default = Self::default();
        Self {
            appearance: Appearance::load(&file),
            navigation: Layout::load(&file),
            subfolders: Subfolders {
                library: flag(&file, LIBRARY).unwrap_or(default.subfolders.library),
                device: flag(&file, DEVICE).unwrap_or(default.subfolders.device),
            },
            search: Search::load(&file),
            replay_gain: audio::load(&file).unwrap_or(default.replay_gain),
            crossfade: Crossfade::load(&file),
            names: names::load(&file),
            replacements: files::load(&file),
            converter: converting::load(&file),
            splitting: artists::load(&file),
            values: values::load(&file),
            subtracks_beside: subtracks::load(&file).unwrap_or(default.subtracks_beside),
            updates: updates::load(&file).unwrap_or(default.updates),
            channel: updates::load_channel(&file).unwrap_or(default.channel),
            in_menu: default.in_menu,
            tags: default.tags,
        }
    }

    /// Keep the settings in the file at `path`, which has the `old` ones. Those that are the same
    /// are left alone, as a later version can have put something there that this one passed over.
    pub(super) fn store(&self, old: &Self, path: &Path) -> Result<(), String> {
        let [old, new] = [old, self].map(Self::file);
        key_file::change(path, |file| {
            for group in &new.groups() {
                for key in &new.keys(group).expect("the group is there") {
                    let value = new.value(group, key).expect("the key is there");
                    let kept = file.has_key(group, key).unwrap_or(false);
                    if !kept || old.value(group, key).ok().as_ref() != Some(&value) {
                        file.set_value(group, key, &value);
                    }
                }
            }
        })
    }

    /// A file with every setting.
    fn file(&self) -> glib::KeyFile {
        let file = glib::KeyFile::new();
        self.appearance.store(&file);
        self.navigation.store(&file);
        file.set_boolean(LIBRARY.0, LIBRARY.1, self.subfolders.library);
        file.set_boolean(DEVICE.0, DEVICE.1, self.subfolders.device);
        self.search.store(&file);
        audio::store(self.replay_gain, &file);
        self.crossfade.store(&file);
        names::store(&self.names, &file);
        files::store(&self.replacements, &file);
        converting::store(self.converter.as_deref(), &file);
        artists::store(&self.splitting, &file);
        values::store(&self.values, &file);
        subtracks::store(self.subtracks_beside, &file);
        updates::store(self.updates, self.channel, &file);
        file
    }

    /// The settings with each thing there is to choose about, such as every library.
    pub(super) fn complete(&self, known: &Known) -> Self {
        Self {
            appearance: self.appearance,
            navigation: self.navigation.complete(&known.libraries),
            subfolders: self.subfolders,
            search: self.search.complete(&known.custom),
            replay_gain: self.replay_gain,
            crossfade: self.crossfade,
            names: self.names.clone(),
            replacements: self.replacements.complete(),
            converter: self.converter.clone(),
            splitting: artists::tidy(&self.splitting),
            values: self.values.clone(),
            subtracks_beside: self.subtracks_beside,
            updates: self.updates,
            channel: self.channel,
            in_menu: (known.menu_entry.as_ref()).is_some_and(|entry| entry.opens() == Opens::This),
            tags: known.custom.clone(),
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
    use media_organizer::folder::{
        names::{Action, Rule},
        splitting::Joiner,
    };

    #[test]
    fn settings_are_kept_and_missing_ones_have_their_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config/settings.ini");
        assert_eq!(Settings::load(&path), Settings::default());
        let known = Known {
            libraries: Vec::new(),
            custom: Custom::default(),
            updates: None,
            menu_entry: None,
            programs: PathBuf::new(),
            restart: None,
        };
        let default = Settings::default().complete(&known);
        let mut settings = default.clone();
        settings.navigation.move_group(0, 2);
        settings.subfolders.library = false;
        settings.subfolders.device = true;
        settings.converter = Some(PathBuf::from("/opt/ffmpeg"));
        settings.replay_gain = ReplayGain::Album;
        settings.updates = false;
        settings.channel = Channel::Beta;
        settings.subtracks_beside = true;
        settings.crossfade = Crossfade {
            seconds: 12,
            albums: true,
        };
        let rule = |enabled, action, text: &str, replacement: &str| Rule {
            enabled,
            action,
            text: text.to_owned(),
            replacement: replacement.to_owned(),
        };
        settings.names.overwrite = true;
        settings.names.rules = vec![
            rule(false, Action::Replace, " ; ", "\t\\ "),
            rule(true, Action::Remove, "[é]", ""),
            rule(true, Action::StripStart, " ", ""),
            rule(true, Action::StripEnd, "", "x"),
        ];
        let joiner = |text: &str, replacement: &str, in_sort_orders| Joiner {
            text: text.into(),
            replacement: replacement.into(),
            in_sort_orders,
        };
        let joiners = &mut settings.splitting.joiners;
        joiners[0].in_sort_orders = true;
        let usual = joiners.len();
        joiners.remove(usual - 1);
        joiners.extend([joiner(" ; ", "\t", false), joiner(" y ", "", true)]);
        settings.splitting.replace = true;
        settings.splitting.whole.insert("Nora; Tom");
        settings.splitting.whole.remove("Simon & Garfunkel");
        settings.store(&default, &path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        let group = "Multiple Artists";
        let kept = key_file::read(&path);
        let length = |key| kept.string_list(group, key).unwrap().len();
        assert_eq!(length("joiners"), 9, "only what differs is kept");
        assert_eq!(length("removed-joiners"), 1);
        assert_eq!(length("never-split"), 1);
        assert_eq!(length("removed-never-split"), 1);

        // A joiner without a text and one that is there already are gone the next time.
        let mut untidy = settings.clone();
        let joiners = &mut untidy.splitting.joiners;
        joiners.extend([joiner("", "x", true), joiner(" Y ", "x", false)]);
        assert_eq!(untidy.complete(&known).splitting, settings.splitting);

        // What a later version keeps in the file stays there, also in a setting that is the same.
        let later = "[Navigation]\norder=new-group\ninclude-subfolders=maybe\n[Later]\nnew=1\n\
                     [Playback]\ncrossfade-seconds=300\ncrossfade-albums=perhaps\n";
        fs::write(&path, later).unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        settings.navigation = default.navigation.clone();
        settings.store(&default, &path).unwrap();
        let file = key_file::read(&path);
        assert_eq!(file.string("Navigation", "order").unwrap(), "new-group");
        assert_eq!(file.string("Later", "new").unwrap(), "1");
        let kept = Settings::load(&path);
        assert_eq!(kept.subfolders, settings.subfolders);
        assert_eq!(kept.replay_gain, ReplayGain::Album);

        // No rules are not the default ones. One with an action of a later version is passed over.
        settings.names.rules.clear();
        settings.store(&kept, &path).unwrap();
        assert_eq!(Settings::load(&path).names, settings.names);
        fs::write(
            &path,
            "[File Names]\nrules=on;split;_;;off;remove;_;;on\noverwrite=1\n",
        )
        .unwrap();
        let names = Settings::load(&path).names;
        assert_eq!(names.rules, [rule(false, Action::Remove, "_", "")]);
        assert!(names.cleanup && names.overwrite);

        // A file that went away gets every setting again, not only what is changed next.
        fs::remove_file(&path).unwrap();
        settings.store(&settings, &path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        assert!(settings.store(&default, directory.path()).is_err());
    }
}
