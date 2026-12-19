//! The page about how files sound.

use std::rc::Rc;

use gtk::{accessible::Relation, glib, prelude::*};
use slop_media_organizer::player::ReplayGain;

use super::{
    Settings,
    dialog::{Draft, Page, heading, note},
};

/// Where the settings file has which stored gain is used.
const REPLAY_GAIN: (&str, &str) = ("Playback", "replay-gain");

/// The choices, with their names in the settings file and on the page.
const CHOICES: [(ReplayGain, &str, &str); 3] = [
    (
        ReplayGain::Off,
        "off",
        "_Off: every file plays at its own level",
    ),
    (
        ReplayGain::Track,
        "track",
        "By _track: all songs are about equally loud",
    ),
    (
        ReplayGain::Album,
        "album",
        "By a_lbum: the songs of an album keep their differences",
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
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = heading("ReplayGain");
    content.append(&title);
    let about = note(
        "Evens out how loud songs are, by the values that a scanner has stored in their tags. \
         Files without such values play at their own level. This program does not scan files for \
         them.",
    );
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
        let button = gtk::CheckButton::with_mnemonic(label);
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
    let show = glib::clone!(
        #[weak]
        draft,
        move || {
            let chosen = draft.read(|settings| settings.replay_gain);
            for (gain, button) in &buttons {
                button.set_active(*gain == chosen);
            }
        }
    );
    Page {
        category: "Playback",
        name: "Audio",
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.replay_gain = Settings::default().replay_gain),
    }
}
