//! **Calculate `ReplayGain`**: its commands and the threads that measure files. In the tag editor, the
//! values are edits like any other. From the list of files, a [dialog] saves them at once.

pub(super) mod dialog;

use super::measuring::Measuring;

use gtk::{gio, glib, prelude::*};
use media_organizer::folder::Calculation;

/// The name of the commands in the menus.
const TITLE: &str = "Calculate ReplayGain";

/// How a calculation is called in a menu, and as the target of an action.
const fn names(calculation: Calculation) -> (&'static str, &'static str) {
    match calculation {
        Calculation::TracksAndAlbums => ("Tracks and Albums", "tracks-and-albums"),
        Calculation::Tracks => ("Tracks", "tracks"),
        Calculation::Albums => ("Albums", "albums"),
        Calculation::OneTrack => ("Selection as One Track", "one-track"),
        Calculation::OneAlbum => ("Selection as One Album", "one-album"),
    }
}

/// Append a submenu with these groups of calculations to `menu`. They are targets of the action of
/// this name.
pub(super) fn append_menu(menu: &gio::Menu, action: &str, groups: &[&[Calculation]]) {
    let calculations = gio::Menu::new();
    for group in groups {
        let section = gio::Menu::new();
        for (label, target) in group.iter().copied().map(names) {
            section.append(Some(label), Some(&format!("{action}::{target}")));
        }
        calculations.append_section(None, &section);
    }
    menu.append_submenu(Some(TITLE), &calculations);
}

/// An action that runs one of these calculations.
pub(super) fn action(
    groups: &'static [&'static [Calculation]],
    run: impl Fn(Calculation) + 'static,
) -> gio::SimpleAction {
    let name = "calculate-replaygain";
    let action = gio::SimpleAction::new(name, Some(&String::static_variant_type()));
    action.connect_activate(move |_, target| {
        let target = target.and_then(glib::Variant::str);
        let mut calculations = groups.iter().copied().flatten();
        if let Some(calculation) =
            calculations.find(|&&calculation| Some(names(calculation).1) == target)
        {
            run(*calculation);
        }
    });
    action
}

/// In the progress and results a track can be a file or one song of a recording.
pub(super) fn count_rows(total: usize, with_songs: bool) -> String {
    if with_songs {
        super::editor::count(total, "track", "tracks")
    } else {
        super::editor::count(total, "file", "files")
    }
}
