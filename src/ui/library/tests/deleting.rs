//! Deleting files and folders for good. The trash belongs to the user, so nothing goes there.

use std::{
    fs,
    path::{Path, PathBuf},
};

use gtk::{gdk, prelude::*};
use media_organizer::{
    grid::RecordId,
    library::{Playlist, RootId},
};

use super::{
    Library, Target, activate, build, enabled, input, menu_items, names, paths, play::tag,
    playlist, selected, settled, wait_for,
};
use crate::{
    testing::Locked,
    ui::{opened, press_key, testing::button, widgets},
};

const TEXT: &str = "Album/1.flac, which plays, and others";

/// Delete files from the list and from the playlist, while one of them plays, and folders of the
/// library and of **This device**. Then see that a start finds nothing missing.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    let home = dir.path().join("home");
    for name in [
        "Album/1", "Album/2", "Album/3", "Album/4", "Other/5", "Other/6",
    ] {
        write_song(&music.join(name).with_extension("flac"));
    }
    write_song(&home.join("Loose/Inner/7.flac"));
    write_song(&home.join("8.flac"));
    fs::create_dir(home.join("Share")).unwrap();
    fs::write(music.join("Album/1.lrc"), TEXT).unwrap();
    fs::write(music.join("Other/cover.jpg"), TEXT).unwrap();
    let paths = paths(dir.path());

    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| settled(&library, 6, 0));
    wait_for(|| library.summary.text() == "Music · 6 files");
    assert!(!enabled(&library, "delete-files"), "nothing is selected");
    cancel(&library, &music);
    while_it_plays(&library, &music);
    from_the_playlist(&library, &music);
    what_was_replaced(&library, &music);
    what_cannot_go(&library, &music);
    folder(&library, &music);
    under_this_device(&library, &home);
    library_folder(&library, &music);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 0, 0));
    assert_eq!(songs(&library), Vec::<PathBuf>::new());
    window.close();
    wait_for(|| !window.is_visible());
}

/// Silence that is long enough to be deleted while it plays.
fn write_song(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    fs::copy(tests.join("playback/silence.flac"), path).unwrap();
    tag(path, &path.file_stem().unwrap().to_string_lossy());
}

fn select(library: &Library, files: &[&str]) {
    let known = names(library);
    let rows = (0..).zip(known);
    let rows: Vec<_> = rows
        .filter(|(_, name)| files.contains(&&**name))
        .map(|(row, _)| row)
        .collect();
    library.canvas.with_grid(|grid| {
        let records = rows.iter().map(|&row| grid.record_at(row).unwrap());
        let records: Vec<_> = records.collect();
        grid.select_records(records, None);
    });
    wait_for(|| enabled(library, "delete-files"));
}

fn songs(library: &Library) -> Vec<PathBuf> {
    library.player.playlist.canvas.read_grid(|grid| {
        let playlist = grid.source::<Playlist>().unwrap();
        let songs = (0..grid.rows()).map(|row| playlist.song(RecordId(row)).path());
        songs.collect()
    })
}

fn says(window: &gtk::Window, text: &str) -> bool {
    let labels = widgets::<gtk::Label>(window).into_iter();
    let mut texts = labels
        .filter(gtk::Label::is_mapped)
        .map(|label| label.text());
    texts.any(|label| label.contains(text))
}

/// Click a button of the dialog once it can be clicked.
fn click(window: &gtk::Window, label: &str) {
    let find = || {
        let button = button(window.upcast_ref(), label)?;
        (button.is_mapped() && button.is_sensitive()).then_some(button)
    };
    wait_for(|| find().is_some());
    find().unwrap().emit_clicked();
}

fn delete(window: &gtk::Window) {
    click(window, "Delete _Permanently");
    wait_for(|| !window.is_visible());
}

fn cancel(library: &Library, music: &Path) {
    select(library, &["1.flac", "2.flac"]);
    let menu = input::right_click_row(&library.canvas, super::row(library, "1.flac"));
    let items = menu.menu_model().unwrap();
    let items = items.item_link(0, "section").unwrap_or(items);
    let last = |name| items.item_attribute_value(items.n_items() - 1, name, None);
    assert_eq!(last("label").unwrap().str(), Some("Delete 2 Files…"));
    assert_eq!(last("action").unwrap().str(), Some("win.delete-files"));
    menu.popdown();

    activate(library, "delete-files");
    let window = opened("Delete 2 Files");
    wait_for(|| says(&window, "Delete 2 files ("));
    for name in ["delete-files", "rename-files", "edit-tags", "delete-folder"] {
        assert!(!enabled(library, name), "{name} waits for the dialog");
    }
    // Neither Enter nor Escape deletes anything.
    let focus = GtkWindowExt::focus(&window).and_downcast::<gtk::Button>();
    assert_eq!(focus.unwrap().label().as_deref(), Some("Cancel"));
    assert_eq!(window.default_widget(), GtkWindowExt::focus(&window));
    press_key(&window, gdk::Key::Escape, gdk::ModifierType::empty());
    wait_for(|| !window.is_visible());
    wait_for(|| enabled(library, "delete-files"));
    assert!(music.join("Album/1.flac").exists());
    assert_eq!(selected(library), ["1.flac", "2.flac"]);
}

/// The one that plays goes, and the playlist goes on with the next one that is left.
fn while_it_plays(library: &Library, music: &Path) {
    let album = |name: &str| music.join("Album").join(name);
    playlist::add(library, &["1.flac", "2.flac", "3.flac", "4.flac"]);
    playlist::add(library, &["1.flac"]);
    wait_for(|| enabled(library, "play-pause"));
    activate(library, "play-pause");
    let plays = |path: PathBuf| library.player.playing().is_some_and(|now| now.path == path);
    wait_for(|| plays(album("1.flac")));
    // It is still the same file once this is saved in it.
    wait_for(|| enabled(library, "favorite"));
    activate(library, "favorite");
    assert!(library.player.marks.is_saving());
    select(library, &["1.flac", "2.flac"]);
    activate(library, "delete-files");
    delete(&opened("Delete 2 Files"));
    wait_for(|| plays(album("3.flac")));
    assert_eq!(songs(library), [album("3.flac"), album("4.flac")]);
    assert!(!album("1.flac").exists() && !album("2.flac").exists());
    assert!(album("1.lrc").exists(), "nobody was asked about it");
    wait_for(|| settled(library, 4, 0));
    assert_eq!(names(library), ["3.flac", "4.flac", "5.flac", "6.flac"]);
}

fn from_the_playlist(library: &Library, music: &Path) {
    let canvas = &library.player.playlist.canvas;
    assert!(
        !enabled(library, "delete-from-playlist"),
        "nothing is selected"
    );
    canvas.with_grid(|grid| grid.select_records([RecordId(1)], None));
    wait_for(|| enabled(library, "delete-from-playlist"));
    activate(library, "delete-from-playlist");
    let window = opened("Delete 1 File");
    wait_for(|| says(&window, "Delete “4.flac” ("));
    delete(&window);
    wait_for(|| songs(library) == [music.join("Album/3.flac")]);
    let plays = library.player.playing().unwrap().path;
    assert_eq!(plays, music.join("Album/3.flac"), "another one goes on");
    assert!(!music.join("Album/4.flac").exists());
    activate(library, "stop");
}

/// Another program has replaced a file, and the list still has the values of the former one.
fn what_was_replaced(library: &Library, music: &Path) {
    let (song, new) = (music.join("Other/6.flac"), music.join("new"));
    fs::write(&new, [&fs::read(&song).unwrap()[..], b"new"].concat()).unwrap();
    fs::rename(&new, &song).unwrap();
    select(library, &["6.flac"]);
    activate(library, "delete-files");
    let window = opened("Delete 1 File");
    wait_for(|| says(&window, "There is nothing to delete."));
    assert!(says(
        &window,
        "1 file was replaced by another program since the last refresh, and will be left out. \
         Refresh to see what is there now."
    ));
    click(&window, "Close");
    wait_for(|| !window.is_visible());
    assert!(song.exists());
}

/// One of two files is in a folder that nobody may change, and another one is gone already.
fn what_cannot_go(library: &Library, music: &Path) {
    let folder = music.join("Other");
    let locked = Locked::unchanged(&folder);
    if fs::write(folder.join("new"), "").is_ok() {
        // An administrator can do it.
        fs::remove_file(folder.join("new")).unwrap();
        return;
    }
    let gone = music.join("Album/3.flac");
    let song = fs::read(&gone).unwrap();
    fs::remove_file(&gone).unwrap();
    select(library, &["3.flac", "5.flac"]);
    activate(library, "delete-files");
    let window = opened("Delete 2 Files");
    wait_for(|| says(&window, "1 file is unavailable, and will be left out."));
    click(&window, "Delete _Permanently");
    wait_for(|| says(&window, "It could not be deleted."));
    let issues = widgets::<gtk::Button>(&window);
    let issues = issues.iter().find(|button| button.has_css_class("issues"));
    issues.unwrap().emit_clicked();
    let list = opened("Library issues");
    wait_for(|| says(&list, "Failed to delete: 5.flac"));
    assert!(says(&list, "Cannot delete it: permission denied"));
    list.close();
    click(&window, "Close");
    wait_for(|| !window.is_visible());
    drop(locked);
    fs::write(&gone, song).unwrap();
    // The library does not take a file for deleted that it did not delete itself.
    wait_for(|| settled(library, 4 - 1, 0));
}

fn delete_folder(library: &Library, folder: &Path) -> gtk::Window {
    wait_for(|| enabled(library, "delete-folder"));
    let action = library.action("delete-folder").unwrap();
    action.activate(Some(&folder.to_variant()));
    opened("Delete Folder")
}

fn library_target(path: &str) -> Target {
    Target::Folder {
        root: RootId(1),
        path: path.into(),
    }
}

/// The folder goes with a file that the app does not list, and its row as well.
fn folder(library: &Library, music: &Path) {
    let menu = library.state.borrow().menu(&library_target("Other"), true);
    let items = menu_items(&menu.unwrap().upcast());
    let (label, action, folder) = items.last().unwrap();
    assert_eq!(
        (&**label, &**action),
        ("Delete Folder…", "win.delete-folder")
    );
    assert_eq!(folder.get::<PathBuf>(), Some(music.join("Other")));

    assert!(library.navigation.select(&library_target("Other")));
    wait_for(|| names(library) == ["5.flac", "6.flac"]);
    let window = delete_folder(library, &music.join("Other"));
    wait_for(|| says(&window, "Delete this folder and everything in it?"));
    assert!(says(
        &window,
        "It has 2 songs and videos, and 1 other file, “cover.jpg”."
    ));
    delete(&window);
    assert!(!music.join("Other").exists());
    wait_for(|| settled(library, 1, 0));
    wait_for(|| library.navigation.target() == Some(library_target("")));
    wait_for(|| names(library) == ["3.flac"]);
}

fn under_this_device(library: &Library, home: &Path) {
    let navigation = &library.navigation;
    let place = |path: PathBuf| Target::Place(path);
    assert!(navigation.is_place(&place(home.to_owned())));
    navigation.expand(0, "This device", true);
    navigation.expand(1, "Home", true);
    wait_for(|| navigation.rows().contains(&(2, "Loose".to_owned())));
    navigation.choose(1, "Home");
    wait_for(|| library.summary.text() == "Home · 1 file");
    // The home folder itself has to stay.
    let window = delete_folder(library, home);
    wait_for(|| says(&window, "This folder cannot be deleted."));
    assert!(says(&window, "This is your home folder."));
    click(&window, "Close");
    wait_for(|| !window.is_visible());

    // The list follows, and when the chosen folder goes, the one above it is chosen.
    select(library, &["8.flac"]);
    activate(library, "delete-files");
    delete(&opened("Delete 1 File"));
    wait_for(|| library.summary.text() == "Home · 0 files");
    navigation.choose(2, "Loose");
    wait_for(|| navigation.target() == Some(place(home.join("Loose"))));
    let window = delete_folder(library, &home.join("Loose"));
    wait_for(|| says(&window, "It has 1 song or video."));
    delete(&window);
    assert!(home.exists() && !home.join("Loose").exists());
    wait_for(|| navigation.target() == Some(place(home.to_owned())));
    wait_for(|| settled(library, 1, 0));

    // On a network drive, the row goes only because the app takes it away.
    navigation.stop_following();
    delete(&delete_folder(library, &home.join("Share")));
    wait_for(|| !navigation.rows().contains(&(2, "Share".to_owned())));
    assert!(!home.join("Share").exists());
}

/// A folder that was added to the library also leaves it.
fn library_folder(library: &Library, music: &Path) {
    let window = delete_folder(library, music);
    wait_for(|| says(&window, "The folder also leaves the library."));
    delete(&window);
    assert!(!music.exists());
    wait_for(|| library.state.borrow().roots.is_empty());
    wait_for(|| settled(library, 0, 0));
    assert_eq!(songs(library), Vec::<PathBuf>::new());
}
