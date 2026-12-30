//! The page about how files sound.

use std::{ops::RangeInclusive, rc::Rc};

use gtk::{accessible::Relation, glib, prelude::*};
use media_organizer::{player::ReplayGain, tr, tr_mark, translation};

use super::{
    Settings,
    dialog::{Category, Draft, Page, heading, note},
    flag,
};

/// Where the settings file has which stored gain is used, and the crossfade.
const REPLAY_GAIN: (&str, &str) = ("Playback", "replay-gain");
const LENGTH: (&str, &str) = ("Playback", "crossfade-seconds");
const ALBUMS: (&str, &str) = ("Playback", "crossfade-albums");

/// The seconds that a crossfade can take.
const SECONDS: RangeInclusive<u8> = 1..=15;

/// How songs go over into each other while the player has that turned on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::ui) struct Crossfade {
    /// For how many seconds both are heard.
    pub(in crate::ui) seconds: u8,
    /// Whether it is also between songs that follow each other on an album.
    pub(in crate::ui) albums: bool,
}

impl Default for Crossfade {
    fn default() -> Self {
        Self {
            seconds: 5,
            albums: false,
        }
    }
}

impl Crossfade {
    pub(super) fn load(file: &glib::KeyFile) -> Self {
        let default = Self::default();
        let seconds = file.integer(LENGTH.0, LENGTH.1).ok();
        let seconds = seconds.and_then(|seconds| u8::try_from(seconds).ok());
        Self {
            seconds: seconds
                .filter(|seconds| SECONDS.contains(seconds))
                .unwrap_or(default.seconds),
            albums: flag(file, ALBUMS).unwrap_or(default.albums),
        }
    }

    pub(super) fn store(self, file: &glib::KeyFile) {
        file.set_integer(LENGTH.0, LENGTH.1, self.seconds.into());
        file.set_boolean(ALBUMS.0, ALBUMS.1, self.albums);
    }
}

/// The choices, with their names in the settings file and on the page.
const CHOICES: [(ReplayGain, &str, &str); 3] = [
    (
        ReplayGain::Off,
        "off",
        tr_mark!("_Off: every file plays at its own level"),
    ),
    (
        ReplayGain::Track,
        "track",
        tr_mark!("By _track: all files are about equally loud"),
    ),
    (
        ReplayGain::Album,
        "album",
        tr_mark!("By a_lbum: the songs of an album keep their differences"),
    ),
];

pub(super) fn load(file: &glib::KeyFile) -> Option<ReplayGain> {
    let stored = file.string(REPLAY_GAIN.0, REPLAY_GAIN.1).ok()?;
    let mut choices = CHOICES.into_iter();
    choices.find_map(|(gain, key, _)| (key == stored).then_some(gain))
}

pub(super) fn store(gain: ReplayGain, file: &glib::KeyFile) {
    let mut choices = CHOICES.into_iter();
    let key = choices.find_map(|(choice, key, _)| (choice == gain).then_some(key));
    let key = key.expect("every gain is among the choices");
    file.set_string(REPLAY_GAIN.0, REPLAY_GAIN.1, key);
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 24);
    let shows = [replay_gain, crossfade].map(|part| {
        let section = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.append(&section);
        part(&section, draft)
    });
    Page {
        // Translators: A group of pages in the settings.
        category: Category::Playback,
        key: "audio",
        name: tr!("Audio"),
        content,
        show: Box::new(move || shows.iter().for_each(|show| show())),
        reset: Box::new(|settings| {
            let default = Settings::default();
            settings.replay_gain = default.replay_gain;
            settings.crossfade = default.crossfade;
        }),
    }
}

/// Add the choice of the stored gain, and return what shows it.
fn replay_gain(content: &gtk::Box, draft: &Rc<Draft>) -> Box<dyn Fn()> {
    let title = heading("ReplayGain");
    content.append(&title);
    let about = note(tr!(
        "Evens out how loud files are, by values in their tags. Files without them play at \
             their own level. To add them, right-click files in the library and choose Calculate \
             ReplayGain."
    ));
    content.append(&about);
    let group = gtk::Box::builder()
        .accessible_role(gtk::AccessibleRole::RadioGroup)
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .build();
    group.update_relation(&[
        Relation::LabelledBy(&[title.upcast_ref()]),
        Relation::DescribedBy(&[about.upcast_ref()]),
    ]);
    content.append(&group);
    let buttons = CHOICES.map(|(gain, _, label)| {
        let button = gtk::CheckButton::with_mnemonic(translation::find(label));
        button.connect_toggled(glib::clone!(
            #[strong]
            draft,
            move |button| {
                if button.is_active() {
                    draft.change(|settings| settings.replay_gain = gain);
                }
            }
        ));
        group.append(&button);
        (gain, button)
    });
    for (_, button) in &buttons[1..] {
        button.set_group(Some(&buttons[0].1));
    }
    Box::new(glib::clone!(
        #[weak]
        draft,
        move || {
            let chosen = draft.read(|settings| settings.replay_gain);
            for (gain, button) in &buttons {
                button.set_active(*gain == chosen);
            }
        }
    ))
}

/// Add the choices about the crossfade, and return what shows them.
fn crossfade(content: &gtk::Box, draft: &Rc<Draft>) -> Box<dyn Fn()> {
    let title = heading(tr!("Crossfade"));
    content.append(&title);
    let about = note(tr!(
        "Starts the next song before the end of the current one, which goes down in volume \
             meanwhile. The crossfade button in the player bar turns it on and off."
    ));
    content.append(&about);
    let group = gtk::Box::builder()
        .accessible_role(gtk::AccessibleRole::Group)
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .build();
    group.update_relation(&[
        Relation::LabelledBy(&[title.upcast_ref()]),
        Relation::DescribedBy(&[about.upcast_ref()]),
    ]);
    content.append(&group);
    let (least, most) = SECONDS.into_inner();
    let length = gtk::SpinButton::with_range(least.into(), most.into(), 1.0);
    length.connect_value_changed(glib::clone!(
        #[strong]
        draft,
        move |length| {
            let seconds = u8::try_from(length.value_as_int()).expect("it is in the range");
            draft.change(|settings| settings.crossfade.seconds = seconds);
        }
    ));
    let label = gtk::Label::with_mnemonic(tr!("_Length in seconds"));
    label.set_mnemonic_widget(Some(&length));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.append(&label);
    row.append(&length);
    group.append(&row);
    let albums = gtk::CheckButton::with_mnemonic(tr!(
        "Also between songs that follow each other on an _album"
    ));
    albums.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |albums| {
            let albums = albums.is_active();
            draft.change(|settings| settings.crossfade.albums = albums);
        }
    ));
    group.append(&albums);
    Box::new(glib::clone!(
        #[weak]
        draft,
        move || {
            let crossfade = draft.read(|settings| settings.crossfade);
            length.set_value(crossfade.seconds.into());
            albums.set_active(crossfade.albums);
        }
    ))
}
