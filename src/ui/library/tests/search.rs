//! The search field above the file list.

use std::{fs, path::Path};

use gtk::{gdk, prelude::*};
use media_organizer::{
    folder::Column,
    library::Query,
    tags::{self, Custom, Field, Fields},
};

use super::{
    Grid, Library, Target, activate, build, field, my_library, names, paths, refresh, row,
    selected, settings::Dialog, title_of, wait_for,
};
use crate::ui::{
    canvas::input,
    library::search::{KEYS, LEAVE},
    widgets,
};

/// Search a library and a folder under This device, go on to the files found, follow tags that
/// change under a search, end it by key and by showing particular files or folders, and choose
/// what searches look at.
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
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 4 files");
    wait_for(|| library.state.borrow().is_idle());
    assert_eq!(app.accels_for_action("win.find"), ["<Control>f"]);

    narrow(&library);
    changed_tags(&library, &music, &retitle);
    shown_files_and_folders(&library, &music);
    locations(&library, &home);
    targets(&library, &music, &home);
    window.close();
    wait_for(|| !window.is_visible());
}

/// A click on the icon before the field leads to the field.
fn magnifier(library: &Library) {
    library.canvas.grab_focus();
    assert!(!in_field(library));
    let icon = library.search.prev_sibling().unwrap();
    let controllers = icon.observe_controllers().snapshot().into_iter();
    let click = controllers.filter_map(|item| item.downcast::<gtk::GestureClick>().ok());
    for click in click {
        click.emit_by_name::<()>("pressed", &[&1i32, &0.0f64, &0.0f64]);
    }
    assert!(in_field(library));
    library.canvas.grab_focus();
}

/// Whether the search field has the window's focus.
fn in_field(library: &Library) -> bool {
    let focus = gtk::prelude::GtkWindowExt::focus(&library.window.upgrade().unwrap());
    focus.is_some_and(|focus| focus.is_ancestor(&library.search))
}

/// Press a key in the search field, as its own key handling sees it.
fn press(library: &Library, key: gdk::Key) -> bool {
    press_in(&library.search, KEYS, key)
}

/// Press Escape in the file list, and return whether anything had a use for it.
pub(super) fn escape(library: &Library) -> bool {
    let canvas = &library.canvas;
    let around = canvas.ancestor(gtk::Overlay::static_type()).unwrap();
    input::press(canvas, gdk::Key::Escape, gdk::ModifierType::empty())
        || press_in(&around, LEAVE, gdk::Key::Escape)
}

/// Have the key controller of a widget that is called `name` handle a key.
fn press_in(widget: &impl IsA<gtk::Widget>, name: &str, key: gdk::Key) -> bool {
    let controllers = widget.observe_controllers();
    let keys = (0..controllers.n_items())
        .filter_map(|index| controllers.item(index))
        .filter_map(|item| item.downcast::<gtk::EventControllerKey>().ok())
        .find(|keys| keys.name().as_deref() == Some(name))
        .unwrap();
    keys.emit_by_name("key-pressed", &[&key, &0u32, &gdk::ModifierType::empty()])
}

/// The list follows the text, the search holds in other folders, and ending it keeps the files
/// selected under it.
fn narrow(library: &Library) {
    magnifier(library);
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

    // Escape does the same in the list, unless several files are selected.
    library.search.set_text("bjork");
    wait_for(|| library.summary.text() == "My Library · 1 of 3 found files selected");
    let select_all = |grid: &mut Grid| grid.select_all();
    library.canvas.with_grid(select_all);
    assert!(!escape(library));
    assert_eq!(library.search.text(), "bjork");
    input::click_row(&library.canvas, row(library, "b.flac"));
    assert!(escape(library));
    assert_eq!(library.search.text(), "");
    wait_for(|| library.summary.text() == "My Library · 1 of 4 files selected");
    assert_eq!(selected(library), ["b.flac"]);
    assert!(!escape(library), "the key is free without a search");
    library.canvas.with_grid(Grid::select_none);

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
    refresh(library);
    wait_for(|| library.state.borrow().is_idle());
    let mut listed = names(library);
    listed.sort();
    assert_eq!(listed, ["c.flac", "d.flac"]);
    assert_eq!(title_of(library, "c.flac"), "Original");
    assert_eq!(selected(library), ["c.flac"]);

    // Nor does anything else that leaves the search alone make it again.
    let tag = library.custom_tags.define("Occasion");
    let dialog = Dialog::open(library);
    dialog.choose("Audio");
    let by_track = "By track: all files are about equally loud";
    dialog.check(by_track).set_active(true);
    dialog.choose("Search");
    let later = "Also search custom tags that are added later";
    dialog.check(later).set_active(true);
    dialog.apply();
    dialog.check(later).set_active(false);
    dialog.finish();
    library.custom_tags.remove(tag);
    assert_eq!(selected(library), ["c.flac"]);

    library.search.set_text("covers");
    wait_for(|| library.summary.text() == "My Library · 0 of 4 files found");
    library.search.set_text("cover");
    wait_for(|| library.summary.text() == "My Library · 1 of 4 files found");
    assert_eq!(names(library), ["d.flac"]);

    // A new file counts among those searched, whether or not it is found.
    fs::copy(music.join("Bjork/b.flac"), music.join("Other/e.flac")).unwrap();
    refresh(library);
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

/// A folder under This device is searched as it is listed. A file joins once its tags are read.
fn locations(library: &Library, home: &Path) {
    let navigation = &library.navigation;
    library.search.set_text("tango");
    wait_for(|| library.summary.text() == "Other · 0 of 3 files found");
    navigation.expand(0, "This device", true);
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

/// A genre is searched once that is chosen in Settings, which the search in view follows, in the
/// library and under This device. Its column does not matter.
fn targets(library: &Library, music: &Path, home: &Path) {
    let navigation = &library.navigation;
    let jazz = Fields::from([(Field::Genre, vec!["Jazz".to_owned()])]);
    for path in [music.join("Bjork/a.flac"), home.join("Stuff/t.flac")] {
        tags::write(&path, &jazz, &Custom::default()).unwrap();
    }
    refresh(library);
    wait_for(|| library.state.borrow().is_idle());
    activate(library, "refresh");
    wait_for(|| library.summary.text() == "Stuff · 3 files");
    library.search.set_text("jazz");
    wait_for(|| library.summary.text() == "Stuff · 0 of 3 files found");
    let genre = field(Column::Tag(Field::Genre));
    library
        .canvas
        .with_grid(|grid| assert!(grid.set_column_visible(genre, false)));
    let tip = || library.search.tooltip_text().unwrap();
    let searched = "Searched: File name, Folder, Title, Artist, Album, Album artist.";
    assert!(tip().contains(searched), "{}", tip());

    let dialog = Dialog::open(library);
    dialog.choose("Search");
    dialog.check("Genre").set_active(true);
    assert_eq!(library.summary.text(), "Stuff · 0 of 3 files found");
    dialog.apply();
    assert_eq!(library.summary.text(), "Stuff · 1 of 3 files found");
    assert_eq!(names(library), ["t.flac"]);
    assert!(tip().contains(", Genre."), "{}", tip());
    assert!(navigation.select(&my_library(library)));
    wait_for(|| library.summary.text() == "My Library · 1 of 5 files found");
    input::click_row(&library.canvas, 0);

    // Without anything to look at, a search finds nothing, and the page says so.
    let nothing = || {
        let labels = widgets::<gtk::Label>(&dialog.window).into_iter();
        let mut labels = labels.filter(|label| label.text().starts_with("Nothing is checked"));
        labels.next().unwrap().is_visible()
    };
    assert!(!nothing());
    dialog.button("Select _None").emit_clicked();
    assert!(nothing());
    dialog.apply();
    assert_eq!(library.summary.text(), "My Library · 0 of 5 files found");
    assert!(tip().contains("Searched: nothing."), "{}", tip());
    dialog.button("_Select All").emit_clicked();
    assert!(!nothing());
    assert!(dialog.check("Encoded by").is_active());
    dialog.finish();
    assert_eq!(library.summary.text(), "My Library · 1 of 5 files found");
    assert_eq!(names(library), ["a.flac"]);
    // The tooltip names ten of the searched columns, including File name and Folder.
    let more = Custom::default().text_columns().count() + 2 - 10;
    assert!(tip().contains(&format!(" and {more} more.")), "{}", tip());

    // A custom tag that is defined later is searched only if that was asked for.
    let define = |name: &str| {
        library.custom_tags.define(name);
        library.search.set_text("");
        wait_for(|| library.summary.text() == "My Library · 5 files");
        library.search.set_text("jazz");
        wait_for(|| library.summary.text().ends_with("found"));
        tip().contains(&format!(" and {} more.", more + 1))
    };
    assert!(!define("Occasion"));
    let dialog = Dialog::open(library);
    dialog.choose("Search");
    assert!(!dialog.check("Occasion").is_active());
    dialog
        .check("Also search custom tags that are added later")
        .set_active(true);
    dialog.finish();
    assert!(define("Season"));

    // The search in view follows when a searched tag is removed or defined.
    let custom = library.custom_tags.current();
    let season = custom.iter().find(|tag| tag.name == "Season").unwrap().id;
    let winter = Fields::from([(Field::Custom(season), vec!["Winter".to_owned()])]);
    tags::write(&music.join("Bjork/a.flac"), &winter, &custom).unwrap();
    library.search.set_text("winter");
    refresh(library);
    wait_for(|| library.summary.text() == "My Library · 1 of 5 files found");
    library.custom_tags.remove(season);
    assert_eq!(library.summary.text(), "My Library · 0 of 5 files found");
    library.custom_tags.define("Season");
    assert_eq!(library.summary.text(), "My Library · 1 of 5 files found");
    library.search.set_text("jazz");
    wait_for(|| library.state.borrow().query == Query::new("jazz"));

    let dialog = Dialog::open(library);
    dialog.choose("Search");
    assert!(!dialog.check("Occasion").is_active());
    assert!(dialog.check("Season").is_active());
    dialog.button("_Reset Page").emit_clicked();
    assert!(!dialog.check("Season").is_active() && !dialog.check("Genre").is_active());
    assert!(dialog.check("Album artist").is_active());
    dialog.finish();
    assert_eq!(library.summary.text(), "My Library · 0 of 5 files found");
    library.end_search();
}
