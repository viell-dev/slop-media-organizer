//! **Calculate `ReplayGain`** from the list of files, which asks, measures and saves at once.

use std::{fs, os::unix::fs::symlink, path::Path};

use gtk::{gdk, prelude::*};
use slop_media_organizer::{
    folder::Column,
    tags::{self, Custom, Field, Fields},
};

use super::{
    Library, build, button, enabled, input, menu_items, opened, paths, row, selected, settled,
    text, wait_for, widgets,
};
use crate::ui::{
    appearance::Panel,
    issues,
    testing::{assert_colored, press_key, write_tone},
};

const TITLE: &str = "Calculate ReplayGain";
const TRACK: Column = Column::Tag(Field::ReplayGainTrackPeak);
const ALBUM: Column = Column::Tag(Field::ReplayGainAlbumPeak);

/// An album with two files, a file without one, another one without any sound, and an album whose
/// second file is a link to the first one.
fn files(music: &Path) {
    fs::create_dir(music).unwrap();
    for (name, level, album) in [
        ("a.wav", 0.5, "One"),
        ("b.wav", 0.125, "One"),
        ("c.wav", 0.25, ""),
        ("d.wav", 0.0, ""),
        ("e.wav", 0.25, "Two"),
    ] {
        let path = music.join(name);
        write_tone(&path, level);
        if !album.is_empty() {
            let album = Fields::from([(Field::Album, vec![album.to_owned()])]);
            tags::write(&path, &album, &Custom::default()).unwrap();
        }
    }
    symlink(music.join("e.wav"), music.join("f.wav")).unwrap();
}

/// Choose a command for these files, and return its dialog.
fn choose(library: &Library, files: &[&str], command: &str) -> gtk::Window {
    let canvas = &library.canvas;
    let rows: Vec<_> = files.iter().map(|name| row(library, name)).collect();
    canvas.with_grid(|grid| {
        let records: Vec<_> = rows.iter().filter_map(|&row| grid.record_at(row)).collect();
        grid.select_records(records, None);
    });
    wait_for(|| enabled(library, "calculate-replaygain"));
    let menu = input::right_click_row(canvas, rows[0]);
    let rows = menu.menu_model().unwrap().item_link(0, "section").unwrap();
    let groups = rows.item_link(1, "submenu").unwrap();
    let items = menu_items(&groups.item_link(0, "section").unwrap());
    let labels = items.iter().map(|(label, ..)| label);
    assert!(
        labels.eq(["Tracks and Albums", "Tracks", "Albums"]),
        "{items:?}"
    );
    assert_eq!(groups.n_items(), 1);
    let (_, action, target) = items.iter().find(|(label, ..)| label == command).unwrap();
    menu.activate_action(action, Some(target)).unwrap();
    menu.popdown();
    let dialog = opened(TITLE);
    assert_colored(&dialog, Panel::Files);
    assert!(!enabled(library, "edit-tags"), "the files are taken");
    dialog
}

fn press(dialog: &gtk::Window, label: &str) {
    let button = button(dialog.upcast_ref(), label).unwrap();
    assert!(button.is_visible() && button.is_sensitive(), "{label}");
    button.emit_clicked();
}

fn says(dialog: &gtk::Window, start: &str) -> bool {
    let labels = widgets::<gtk::Label>(dialog).into_iter();
    let mut labels = labels.filter(gtk::Label::is_visible);
    labels.any(|label| label.text().starts_with(start))
}

/// The peaks that the library has of a file, as a track and of its album.
fn peaks(library: &Library, name: &str) -> [String; 2] {
    [TRACK, ALBUM].map(|column| text(library, name, column))
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    files(&music);
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| settled(&library, 6, 0));
    saves(&library, &music);
    ends_early(&library);
    fails(&library);
    window.close();
    wait_for(|| !window.is_visible());
}

/// Nothing happens before the user agrees. Then the values are in the files, and the dialog closes.
fn saves(library: &Library, music: &Path) {
    let files = ["a.wav", "b.wav", "c.wav"];
    let dialog = choose(library, &files, "Tracks and Albums");
    assert!(says(
        &dialog,
        "This measures 3 files, and saves the gain and the peak of each track and of 1 album"
    ));
    press(&dialog, "Cancel");
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));
    assert_eq!(peaks(library, "a.wav"), ["", ""]);

    let dialog = choose(library, &files, "Tracks and Albums");
    press(&dialog, "Calculate and Save");
    wait_for(|| !dialog.is_visible());
    wait_for(|| settled(library, 6, 0) && !peaks(library, "c.wav")[0].is_empty());
    assert_eq!(peaks(library, "a.wav"), ["0.500000", "0.500000"]);
    assert_eq!(peaks(library, "b.wav"), ["0.125000", "0.500000"]);
    assert_eq!(peaks(library, "c.wav"), ["0.250000", ""]);
    let saved = tags::read(&music.join("b.wav"), &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Field::ReplayGainAlbumPeak], ["0.500000"]);
    assert_eq!(selected(library), files);

    // Again, there is nothing to write.
    let dialog = choose(library, &files, "Tracks");
    press(&dialog, "Calculate and Save");
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));

    let dialog = choose(library, &["c.wav"], "Albums");
    assert!(says(&dialog, "None of the selected files has an album."));
    let commit = button(dialog.upcast_ref(), "Calculate and Save").unwrap();
    assert!(!commit.is_sensitive());
    assert!(press_key(
        &dialog,
        gdk::Key::Escape,
        gdk::ModifierType::empty()
    ));
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));
}

/// Stopped, the dialog says how far it got. Closed, it stops first.
fn ends_early(library: &Library) {
    let dialog = choose(library, &["e.wav"], "Tracks");
    press(&dialog, "Calculate and Save");
    wait_for(|| button(dialog.upcast_ref(), "Stop").is_some());
    // Pressing Enter once more does not stop it.
    assert!(gtk::prelude::GtkWindowExt::focus(&dialog).is_none());
    dialog.emit_activate_default();
    assert!(says(&dialog, "Reading 0 of 1 file"));
    press(&dialog, "Stop");
    wait_for(|| says(&dialog, "Stopped. 0 of 1 file has its new values."));
    press(&dialog, "Close");
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));

    let dialog = choose(library, &["e.wav"], "Tracks");
    press(&dialog, "Calculate and Save");
    wait_for(|| button(dialog.upcast_ref(), "Stop").is_some());
    dialog.close();
    assert!(dialog.is_visible());
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));
    assert_eq!(peaks(library, "e.wav"), ["", ""]);
}

/// The dialog stays for files without their new values, and lists why.
fn fails(library: &Library) {
    let dialog = choose(library, &["c.wav", "d.wav"], "Tracks");
    press(&dialog, "Calculate and Save");
    wait_for(|| says(&dialog, "1 of 2 files have their new values."));
    press(&dialog, "Close");
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));

    // Both rows are the same file.
    let dialog = choose(library, &["e.wav", "f.wav"], "Albums");
    press(&dialog, "Calculate and Save");
    wait_for(|| says(&dialog, "0 of 2 files have their new values."));
    let buttons = widgets::<gtk::Button>(&dialog).into_iter();
    let mut buttons = buttons.filter(|button| button.has_css_class("issues"));
    buttons.next().unwrap().emit_clicked();
    let list = issues::Opened::editor();
    let issues = list.issues();
    assert_eq!(issues.len(), 2);
    assert_eq!(issues[1][0], "Failed to save: f.wav");
    list.select(1);
    list.show.emit_clicked();
    wait_for(|| !list.window.is_visible() && !dialog.is_visible());
    assert_eq!(selected(library), ["f.wav"]);
    wait_for(|| enabled(library, "edit-tags"));
}
