//! **Calculate `ReplayGain`** from the list of files, which asks, measures and saves at once.

use std::{
    fs,
    path::{Path, PathBuf},
};

use gtk::{gdk, prelude::*};
use media_organizer::{
    folder::{Calculation, Column},
    tags::{self, Custom, Field, Fields, Format, Location, Use},
};

use super::{
    Library, build, button, enabled, input, menu_items, opened, paths, row, selected, settled,
    text, wait_for, wait_for_library, widgets,
};
use crate::testing::symlink;
use crate::ui::{
    appearance::Panel,
    issues,
    replaygain::dialog,
    session,
    testing::{assert_colored, press_key, write_tone, write_tones},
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

fn select(library: &Library, files: &[&str]) -> Vec<u32> {
    let rows: Vec<_> = files.iter().map(|name| row(library, name)).collect();
    library.canvas.with_grid(|grid| {
        let records: Vec<_> = rows.iter().filter_map(|&row| grid.record_at(row)).collect();
        grid.select_records(records, None);
    });
    wait_for(|| enabled(library, "calculate-replaygain"));
    rows
}

/// Choose a command for these files, and return its dialog.
fn choose(library: &Library, files: &[&str], command: &str) -> gtk::Window {
    let rows = select(library, files);
    choose_at(library, rows[0], command)
}

fn choose_at(library: &Library, row: u32, command: &str) -> gtk::Window {
    let menu = input::right_click_row(&library.canvas, row);
    let rows = menu.menu_model().unwrap().item_link(0, "section").unwrap();
    let mut submenus = (0..rows.n_items()).filter_map(|item| rows.item_link(item, "submenu"));
    let groups = submenus.next().unwrap();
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
    songs(app);
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    files(&music);
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 6, 0);
    saves(&library, &music);
    ends_early(&library);
    does_not_take_another_file(&library, dir.path());
    saves_one_after_another(&library, dir.path());
    fails(&library, &music);
    keeps_in_the_library(&library, &music);
    asks_about_what_it_read(&library, &music);
    #[cfg(not(windows))]
    reads_first(&library, dir.path());
    // The library closes while the dialog has not opened yet.
    select(&library, &["c.wav"]);
    library.calculate(Calculation::Tracks);
    assert!(!enabled(&library, "edit-tags"));
    window.close();
    wait_for(|| !window.is_visible());
    let titled = |window: &gtk::Widget| {
        let window = window.downcast_ref::<gtk::Window>();
        window.and_then(gtk::Window::title).as_deref() == Some(TITLE)
    };
    assert!(!gtk::Window::list_toplevels().iter().any(titled));
}

/// A selection can be one song, a recording, or both. The next file is still the second file,
/// even when it is on the fourth row.
fn songs(app: &gtk::Application) {
    use media_organizer::grid::CellId;
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let first = music.join("a.wav");
    let next = music.join("b.wav");
    let sheet = first.with_extension("cue");
    write_tones(&first, &[0.5, 0.5, 0.125, 0.125]);
    write_tone(&next, 0.25);
    for path in [&first, &next] {
        let album = Fields::from([(Field::Album, vec!["One".into()])]);
        tags::write(path, &album, &Custom::default()).unwrap();
    }
    let cue = "FILE \"a.wav\" WAVE\n\
        TRACK 01 AUDIO\n TITLE \"One\"\n INDEX 01 00:00:00\n\
        TRACK 02 AUDIO\n TITLE \"Two\"\n INDEX 01 00:01:00\n";
    fs::write(&sheet, cue).unwrap();
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    let canvas = &library.canvas;
    wait_for(|| canvas.read_grid(|grid| grid.rows() == 2 && grid.has_branches()));
    let file = row(&library, "a.wav");
    canvas.with_grid(|grid| {
        grid.set_expanded(grid.record_at(file).unwrap(), true);
    });
    let peak = |row, column| {
        canvas.read_grid(|grid| {
            let record = grid.record_at(row).unwrap();
            let field = super::field(column);
            grid.value(CellId { record, field }).into_owned()
        })
    };
    let run = |rows: &[u32], command, question| {
        canvas.with_grid(|grid| {
            let records: Vec<_> = rows
                .iter()
                .map(|&row| grid.record_at(row).unwrap())
                .collect();
            grid.select_records(records, None);
        });
        wait_for(|| enabled(&library, "calculate-replaygain"));
        let dialog = choose_at(&library, rows[0], command);
        assert!(says(&dialog, question));
        press(&dialog, "Calculate and Save");
        wait_for(|| !dialog.is_visible() && enabled(&library, "edit-tags"));
    };
    run(&[file], "Tracks", "This measures 1 file,");
    wait_for(|| peak(file, TRACK) == "0.500000");
    assert_eq!(fs::read_to_string(&sheet).unwrap(), cue);
    let (one, two) = (file + 1, file + 2);
    run(&[two], "Tracks", "This measures 1 subtrack,");
    wait_for(|| peak(two, TRACK) == "0.125000");
    assert_eq!(peak(one, TRACK), "");
    let other = row(&library, "b.wav");
    run(
        &[one, two, other],
        "Tracks and Albums",
        "This measures 1 file and 2 subtracks,",
    );
    wait_for(|| peak(one, TRACK) == "0.500000" && peak(other, ALBUM) == "0.500000");
    assert_eq!(peak(file, ALBUM), "");
    assert_eq!(peak(two, ALBUM), "0.500000");
    assert_eq!(peak(other, TRACK), "0.250000");
    let text = fs::read_to_string(&sheet).unwrap();
    assert_eq!(text.matches("REM REPLAYGAIN_TRACK_GAIN").count(), 2);
    run(
        &[file, one, two],
        "Albums",
        "This measures 1 file and 2 subtracks,",
    );
    wait_for(|| peak(file, ALBUM) == "0.500000");
    window.close();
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
    assert!(says(&dialog, "Measured 0 of 1 track"));
    assert_eq!(session::held(), ["ReplayGain is being calculated"]);
    press(&dialog, "Stop");
    wait_for(|| says(&dialog, "Stopped. 0 of 1 track has all its new values."));
    assert_eq!(session::held(), [""; 0]);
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
fn fails(library: &Library, music: &Path) {
    let dialog = choose(library, &["c.wav", "d.wav"], "Tracks");
    press(&dialog, "Calculate and Save");
    wait_for(|| says(&dialog, "1 of 2 tracks have all their new values."));
    press(&dialog, "Close");
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));

    // Both rows are the same file.
    let dialog = choose(library, &["e.wav", "f.wav"], "Albums");
    press(&dialog, "Calculate and Save");
    wait_for(|| says(&dialog, "0 of 2 tracks have all their new values."));
    let buttons = widgets::<gtk::Button>(&dialog).into_iter();
    let mut buttons = buttons.filter(|button| button.has_css_class("issues"));
    buttons.next().unwrap().emit_clicked();
    let list = issues::Opened::gain();
    let issues = list.issues();
    assert_eq!(issues.len(), 2);
    assert_eq!(issues[1][0], "Failed to save: f.wav");
    list.select(1);
    let text = list.copy();
    let path = music.join("f.wav");
    let start = format!("Failed to save: f.wav\nPath: {}\n", path.display());
    assert!(text.starts_with(&start), "{text}");
    assert!(text.contains(&issues[1][2]), "{text}");
    list.show.emit_clicked();
    wait_for(|| !list.window.is_visible() && !dialog.is_visible());
    assert_eq!(selected(library), ["f.wav"]);
    wait_for(|| enabled(library, "edit-tags"));
}

/// Values without a place in the file are announced, as the user expects them there.
fn keeps_in_the_library(library: &Library, music: &Path) {
    // RIFF INFO has no place for them.
    let mut custom = library.custom_tags.current();
    let mut rules = custom.rules().clone();
    rules.choose(Format::Wav, Location::Id3, Use::Read);
    custom.set_rules(rules);
    library.custom_tags.replace(&custom).unwrap();
    wait_for(|| settled(library, 6, 0) && enabled(library, "edit-tags"));
    let dialog = choose(library, &["e.wav"], "Tracks");
    assert!(says(
        &dialog,
        "1 track has no place for some of these values. Only the library will have them."
    ));
    press(&dialog, "Calculate and Save");
    wait_for(|| !dialog.is_visible());
    wait_for(|| settled(library, 6, 0) && peaks(library, "e.wav") == ["0.250000", ""]);
    let saved = tags::read(&music.join("e.wav"), &Custom::default()).unwrap();
    assert!(!saved.fields.contains_key(&Field::ReplayGainTrackPeak));
}

/// Files can have changed since the library read them. An album that lacks a file keeps its values.
fn asks_about_what_it_read(library: &Library, music: &Path) {
    let one = Fields::from([(Field::Album, vec!["One".to_owned()])]);
    tags::write(&music.join("c.wav"), &one, &Custom::default()).unwrap();
    let files = ["a.wav", "b.wav", "c.wav"];
    let dialog = choose(library, &files, "Albums");
    let one_album = "This measures 3 files, and saves the gain and the peak of 1 album";
    assert!(says(&dialog, one_album));
    press(&dialog, "Cancel");
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));

    let peak = Fields::from([(Field::ReplayGainTrackPeak, vec!["0.1".to_owned()])]);
    tags::write(&music.join("a.wav"), &peak, &Custom::default()).unwrap();
    fs::write(music.join("b.wav"), "not audio").unwrap();
    let dialog = choose(library, &files, "Albums");
    assert!(says(&dialog, "None of the selected files can be measured."));
    press(&dialog, "Cancel");
    wait_for(|| !dialog.is_visible() && enabled(library, "edit-tags"));

    let dialog = choose(library, &files, "Tracks and Albums");
    let tracks = "This measures 2 files, and saves the gain and the peak of each track in the";
    assert!(says(&dialog, tracks));
    let lost = "1 file could not be read, and will be left out. An album gets no new values if";
    let labels = widgets::<gtk::Label>(&dialog).into_iter();
    assert!(labels.into_iter().any(|label| label.text().contains(lost)));
    press(&dialog, "Calculate and Save");
    let partly = "0 of 3 tracks have all their new values. 2 tracks have only some of them.";
    wait_for(|| says(&dialog, partly));
    press(&dialog, "Close");
    wait_for(|| !dialog.is_visible());
    wait_for(|| settled(library, 6, 1) && enabled(library, "edit-tags"));
    assert_eq!(peaks(library, "a.wav"), ["0.500000", "0.500000"]);
    assert_eq!(peaks(library, "c.wav"), ["0.250000", ""]);
}

/// While the files take long to be read, the dialog says how far it is, and can be closed. Windows
/// has no files that surely take long.
#[cfg(not(windows))]
fn reads_first(library: &Library, dir: &Path) {
    use std::{cell::Cell, rc::Rc};

    use rustix::fs::{CWD, Mode, mkfifoat};

    // Opening a pipe that nothing writes to takes forever.
    let pipe = dir.join("pipe.wav");
    mkfifoat(CWD, &pipe, Mode::RUSR | Mode::WUSR).unwrap();
    let files = [dir.join("Music/a.wav"), pipe.clone()].map(Into::into);
    let window = library.window.upgrade().unwrap();
    let ended = Rc::new(Cell::new(None));
    let closed = Rc::clone(&ended);
    let dialog = dialog::open(
        window.upcast_ref(),
        Calculation::Tracks,
        (files.into(), false),
        &library.custom_tags,
        |_| {},
        move |versions| closed.set(Some(versions.len())),
    );
    assert!(!dialog.is_visible(), "most files do not take so long");
    wait_for(|| dialog.is_visible());
    assert!(says(&dialog, "Reading 1 of 2 files"));
    let commit = button(dialog.upcast_ref(), "Calculate and Save").unwrap();
    assert!(!commit.is_sensitive());
    press(&dialog, "Cancel");
    wait_for(|| !dialog.is_visible() && ended.get() == Some(0));
    drop(fs::OpenOptions::new().write(true).open(pipe).unwrap());
}

/// Open the dialog on files that the library does not have.
fn open(library: &Library, calculation: Calculation, files: &[PathBuf]) -> gtk::Window {
    let window = library.window.upgrade().unwrap();
    let files = files.iter().cloned().map(Into::into).collect();
    let custom_tags = &library.custom_tags;
    let dialog = dialog::open(
        window.upcast_ref(),
        calculation,
        (files, false),
        custom_tags,
        |_| {},
        |_| {},
    );
    wait_for(|| dialog.is_visible());
    dialog
}

/// A file that has replaced another one since the dialog asked does not count for its album.
fn does_not_take_another_file(library: &Library, dir: &Path) {
    let album = Fields::from([(Field::Album, vec!["Swap".to_owned()])]);
    let files = ["kept.wav", "swapped.wav"].map(|name| dir.join(name));
    for file in &files {
        write_tone(file, 0.25);
        tags::write(file, &album, &Custom::default()).unwrap();
    }
    let dialog = open(library, Calculation::Albums, &files);
    let one_album = "This measures 2 files, and saves the gain and the peak of 1 album";
    assert!(says(&dialog, one_album));
    write_tone(&files[1], 0.875);
    press(&dialog, "Calculate and Save");
    wait_for(|| says(&dialog, "0 of 2 tracks have all their new values."));
    let buttons = widgets::<gtk::Button>(&dialog).into_iter();
    let mut buttons = buttons.filter(|button| button.has_css_class("issues"));
    buttons.next().unwrap().emit_clicked();
    let list = issues::Opened::gain();
    let changed = "Not measured, so its album has no new values: The file has changed since";
    let issues = list.issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0][0], "Skipped: swapped.wav");
    assert!(
        issues[0].iter().any(|text| text.starts_with(changed)),
        "{issues:?}"
    );
    list.window.close();
    press(&dialog, "Close");
    wait_for(|| !dialog.is_visible());
    let saved = tags::read(&files[0], &Custom::default()).unwrap();
    assert!(!saved.fields.contains_key(&Field::ReplayGainAlbumPeak));
}

/// A stop leaves all files alone that are not saved yet.
fn saves_one_after_another(library: &Library, dir: &Path) {
    let files = [0, 1, 2, 3, 4, 5, 6, 7].map(|index| dir.join(format!("{index}.wav")));
    for file in &files {
        write_tone(file, 0.5);
    }
    let dialog = open(library, Calculation::Tracks, &files);
    press(&dialog, "Calculate and Save");
    let labels = || widgets::<gtk::Label>(&dialog).into_iter();
    wait_for(|| labels().any(|label| label.text().ends_with(" · 2 saved")));
    press(&dialog, "Stop");
    wait_for(|| says(&dialog, "Stopped. 2 of 8 tracks have all their new values."));
    press(&dialog, "Close");
    wait_for(|| !dialog.is_visible());
    let saved = files.iter().filter(|file| {
        let saved = tags::read(file, &Custom::default()).unwrap();
        saved.fields.contains_key(&Field::ReplayGainTrackPeak)
    });
    assert_eq!(saved.count(), 2);
}
