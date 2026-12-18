//! The search field above the file list.

use std::{fs, path::Path};

use gtk::{gdk, prelude::*};
use slop_media_organizer::tags::{self, Custom, Field, Fields};

use super::{
    Grid, Library, Paths, Target, activate, build, my_library, names, places, row, selected,
    title_of, wait_for,
};
use crate::ui::canvas::input;

/// Search a library and a folder under This PC, go on to the files found, follow tags that
/// change under a search, and end it by key and by showing particular files or folders.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    let home = dir.path().join("home");
    for folder in ["Music/Bjork", "Music/Other", "home/Stuff"] {
        fs::create_dir_all(dir.path().join(folder)).unwrap();
    }
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let retitle = |path: &Path, title: &str| {
        let title = Fields::from([(Field::Title, vec![title.to_owned()])]);
        tags::write(path, &title, &Custom::default()).unwrap();
    };
    for (name, title) in [
        ("Music/Bjork/a.flac", "Jóga"),
        ("Music/Bjork/b.flac", "Bachelorette"),
        ("Music/Other/c.flac", "Björk cover"),
        ("Music/Other/d.flac", "Delta"),
        ("home/Stuff/t.flac", "Tango"),
        ("home/Stuff/w.flac", "Waltz"),
    ] {
        let path = dir.path().join(name);
        fs::copy(&fixture, &path).unwrap();
        retitle(&path, title);
    }
    let paths = Paths {
        database: dir.path().join("data/library.sqlite3"),
        columns: dir.path().join("config/library-columns.ini"),
        editor_columns: dir.path().join("config/columns.ini"),
        places: places(dir.path()),
    };
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 4 files");
    wait_for(|| library.state.borrow().pending.is_empty());
    assert_eq!(app.accels_for_action("win.find"), ["<Control>f"]);

    narrow(&library);
    changed_tags(&library, &music, &retitle);
    shown_files_and_folders(&library, &music);
    this_pc(&library, &home);
    window.close();
    wait_for(|| !window.is_visible());
}

/// Whether the search field has the window's focus.
fn in_field(library: &Library) -> bool {
    let focus = gtk::prelude::GtkWindowExt::focus(&library.window.upgrade().unwrap());
    focus.is_some_and(|focus| focus.is_ancestor(&library.search))
}

/// Press a key in the search field, as its own key handling sees it.
fn press(library: &Library, key: gdk::Key) -> bool {
    let controllers = library.search.observe_controllers();
    let keys = (0..controllers.n_items())
        .filter_map(|index| controllers.item(index))
        .filter_map(|item| item.downcast::<gtk::EventControllerKey>().ok())
        .find(|keys| keys.name().as_deref() == Some(super::super::search::KEYS))
        .unwrap();
    keys.emit_by_name("key-pressed", &[&key, &0u32, &gdk::ModifierType::empty()])
}

/// The list follows the text, the search holds in other folders, and ending it keeps the files
/// selected under it.
fn narrow(library: &Library) {
    let root = library.state.borrow().roots[0].id;
    let folder = |path: &str| Target::Folder {
        root,
        path: path.into(),
    };
    input::click_row(&library.canvas, row(library, "d.flac"));
    activate(library, "find");
    assert!(in_field(library));
    library.search.set_text("bjork");
    wait_for(|| library.summary.text() == "Music · 3 of 4 files found");
    assert_eq!(names(library), ["a.flac", "b.flac", "c.flac"]);
    assert_eq!(
        selected(library),
        Vec::<String>::new(),
        "a file out of sight is not selected"
    );

    // Enter applies the text at once and selects the first file for the keys that follow.
    library.search.set_text("bjork cover");
    library.search.emit_activate();
    assert_eq!(names(library), ["c.flac"]);
    assert_eq!(selected(library), ["c.flac"]);
    assert!(library.canvas.is_focus());
    wait_for(|| library.summary.text() == "Music · 1 of 1 found file selected");

    // Other rows are searched too, and files found stay selected.
    assert!(library.navigation.select(&folder("Bjork")));
    wait_for(|| library.summary.text() == "Bjork · 0 of 2 files found");
    activate(library, "find");
    assert!(press(library, gdk::Key::Down), "Down goes to the list");
    assert!(in_field(library), "which has nothing to go to");
    library.search.set_text("JOGA");
    wait_for(|| library.summary.text() == "Bjork · 1 of 2 files found");
    assert!(press(library, gdk::Key::Down));
    assert!(library.canvas.is_focus());
    assert_eq!(selected(library), ["a.flac"]);
    assert!(library.navigation.select(&my_library(library)));
    wait_for(|| library.summary.text() == "My Library · 1 of 1 found file selected");

    activate(library, "find");
    library.search.emit_stop_search();
    assert_eq!(library.search.text(), "");
    assert!(library.canvas.is_focus());
    wait_for(|| library.summary.text() == "My Library · 1 of 4 files selected");
    assert_eq!(selected(library), ["a.flac"]);

    // Too many files found are not listed, as without a search.
    library.state.borrow_mut().max_rows = 2;
    library.search.set_text("bjork");
    let text = "My Library has 3 found files, more than the 2 a list can show. Search for more \
                words.";
    wait_for(|| library.summary.text() == text);
    assert_eq!(library.canvas.read_grid(Grid::rows), 0);
    library.state.borrow_mut().max_rows = 1_000_000;
    library.search.set_text("");
    wait_for(|| library.summary.text() == "My Library · 4 files");
}

/// Files whose new tags the search finds join the list. Those it no longer finds stay until the
/// list is made again, so that edited files keep their place and selection.
fn changed_tags(library: &std::rc::Rc<Library>, music: &Path, retitle: &impl Fn(&Path, &str)) {
    library.search.set_text("cover");
    wait_for(|| library.summary.text() == "My Library · 1 of 4 files found");
    input::click_row(&library.canvas, row(library, "c.flac"));
    retitle(&music.join("Other/c.flac"), "Original");
    retitle(&music.join("Other/d.flac"), "Another Cover");
    activate(library, "refresh");
    wait_for(|| library.state.borrow().pending.is_empty());
    let mut listed = names(library);
    listed.sort();
    assert_eq!(listed, ["c.flac", "d.flac"]);
    assert_eq!(title_of(library, "c.flac"), "Original");
    assert_eq!(selected(library), ["c.flac"]);
    library.search.set_text("covers");
    wait_for(|| library.summary.text() == "My Library · 0 of 4 files found");
    library.search.set_text("cover");
    wait_for(|| library.summary.text() == "My Library · 1 of 4 files found");
    assert_eq!(names(library), ["d.flac"]);

    // A new file counts among those searched, whether or not it is found.
    fs::copy(music.join("Bjork/b.flac"), music.join("Other/e.flac")).unwrap();
    activate(library, "refresh");
    wait_for(|| library.summary.text() == "My Library · 1 of 5 files found");
}

/// Showing particular files or a folder ends a search that would leave them out.
fn shown_files_and_folders(library: &std::rc::Rc<Library>, music: &Path) {
    let id = |name: &str| {
        let state = library.state.borrow();
        let mut entries = state.entries.iter();
        let entry = entries.find(|entry| entry.path.ends_with(name)).unwrap();
        entry.id
    };
    library.show_files(&[id("d.flac")]);
    assert_eq!(library.search.text(), "cover", "the list has the file");
    library.show_files(&[id("d.flac"), id("a.flac")]);
    assert_eq!(library.search.text(), "");
    wait_for(|| library.summary.text() == "My Library · 2 of 5 files selected");

    library.search.set_text("delta");
    wait_for(|| library.summary.text() == "My Library · 0 of 5 files found");
    library.show_folder(music.join("Other"));
    assert_eq!(library.search.text(), "");
    wait_for(|| library.summary.text().starts_with("Other · "));
    assert_eq!(library.canvas.read_grid(Grid::rows), 3);
}

/// A folder under This PC is searched as it is listed. A file joins once its tags are read.
fn this_pc(library: &Library, home: &Path) {
    let navigation = &library.navigation;
    library.search.set_text("tango");
    wait_for(|| library.summary.text() == "Other · 0 of 3 files found");
    navigation.expand(0, "This PC", true);
    navigation.expand(1, "Home", true);
    let has_row = |name: &str| navigation.rows().contains(&(2, name.to_owned()));
    wait_for(|| has_row("Stuff"));
    navigation.choose(2, "Stuff");
    wait_for(|| library.summary.text() == "Stuff · 1 of 2 files found");
    assert_eq!(names(library), ["t.flac"]);
    input::click_row(&library.canvas, 0);
    library.search.set_text("");
    wait_for(|| library.summary.text() == "Stuff · 1 of 2 files selected");
    assert_eq!(selected(library), ["t.flac"]);
    library.search.set_text("stuff w");
    wait_for(|| library.summary.text() == "Stuff · 1 of 2 files found");
    assert_eq!(names(library), ["w.flac"]);

    // Listing the folder again keeps the search.
    fs::copy(home.join("Stuff/w.flac"), home.join("Stuff/w2.flac")).unwrap();
    activate(library, "refresh");
    wait_for(|| library.summary.text() == "Stuff · 2 of 3 files found");
    library.end_search();
    assert_eq!(names(library), ["t.flac", "w2.flac", "w.flac"]);
}
