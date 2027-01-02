//! Navigation commands and the library of a folder, including after a restart.

use super::*;

pub(super) fn command(library: &Library, depth: u32, row: &str, label: &str) {
    let menu = library.navigation.right_click(depth, row).unwrap();
    let model = menu.menu_model().unwrap();
    let value = |i, key| model.item_attribute_value(i, key, None);
    let text = |i, key| value(i, key).unwrap().get::<String>().unwrap();
    let i = (0..model.n_items())
        .find(|&i| text(i, "label") == label)
        .unwrap();
    menu.activate_action(&text(i, "action"), value(i, "target").as_ref())
        .unwrap();
    menu.popdown();
}

fn marked(nav: &navigation::Navigation) -> usize {
    widgets::<gtk::Label>(&nav.widget)
        .iter()
        .filter(|label| label.is_visible() && label.text() == "First")
        .count()
}

fn check_first(library: &Library) {
    let nav = &library.navigation;
    wait_for(|| marked(nav) == 1);
    let menu = nav.right_click(0, "My Library").unwrap();
    let model = menu.menu_model().unwrap();
    assert!(!(0..model.n_items()).any(|i| {
        model.item_attribute_value(i, "label", None).unwrap().str() == Some("Remove Library")
    }));
    menu.popdown();
    assert!(!library.welcome.is_visible());
}

/// Only the first library can have no name of its own, and its dialog says what it is called then.
fn go_without_a_name(library: &Library) {
    for (name, typed, placeholder, result) in [
        ("My Library", "Music", Some("My Library"), Some("Music")),
        ("Music", "", Some("My Library"), Some("My Library")),
        ("Spoken", "", None, None),
    ] {
        command(library, 0, name, "Rename Library");
        let dialog = opened("Rename Library");
        let entry = &widgets::<gtk::Entry>(&dialog)[0];
        assert_eq!(entry.placeholder_text().as_deref(), placeholder);
        entry.set_text(typed);
        let save = button(dialog.upcast_ref(), "Rename").unwrap();
        assert_eq!(save.is_sensitive(), result.is_some());
        respond(if result.is_some() { "Rename" } else { "Cancel" });
        wait_for(|| library.navigation.name() == result.unwrap_or(name));
    }
}

/// Removes the library with all four songs, which leaves the first one alone.
fn remove(library: &Library) {
    command(library, 0, "Spoken", "Remove Library");
    respond("Cancel");
    assert_eq!(names(library).len(), 4);
    command(library, 0, "Spoken", "Remove Library");
    respond("Remove Library");
    wait_for_library(library, 0, 0);
    assert_eq!(library.navigation.target(), Some(Target::All));
    wait_for(|| marked(&library.navigation) == 0);
    assert!(!enabled(library, "remove-library"));
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let folder = |name: &str| {
        let path = dir.path().join(name);
        fs::create_dir(&path).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
        fs::copy(fixture, path.join(format!("{name}.flac"))).unwrap();
        path
    };
    let music = folder("Music");
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 1, 0);
    let nav = &library.navigation;
    let original = library.state.borrow().entries[0].id;
    assert!(!enabled(&library, "remove-library"));
    command(&library, 0, "Entire collection", "New Library");
    let dialog = opened("New Library");
    let save = button(dialog.upcast_ref(), "Create").unwrap();
    let entry = &widgets::<gtk::Entry>(&dialog)[0];
    for invalid in [" ", " my LIBRARY "] {
        entry.set_text(invalid);
        assert!(!save.is_sensitive());
    }
    entry.set_text(" Books ");
    respond("Create");
    // It says how to add a folder, as the first one did.
    let invites = |name: &str| library.welcome.is_visible() && library.summary.text() == name;
    wait_for(|| invites("Books"));
    check_first(&library);
    nav.choose(0, "Books");
    assert!(invites("Books"));
    let books = nav.library().unwrap();
    command(&library, 0, "Books", "Rename Library");
    let dialog = opened("Rename Library");
    let entry = &widgets::<gtk::Entry>(&dialog)[0];
    assert_eq!(entry.text(), "Books");
    entry.set_text("Spoken");
    respond("Rename");
    wait_for(|| invites("Spoken"));
    assert_eq!(nav.library(), Some(books));

    go_without_a_name(&library);
    nav.choose(0, "Spoken");

    // The chosen library, then its chosen folder, decide where both folders go without asking.
    let first = folder("Books");
    library.show_folder(first.clone());
    wait_for_library(&library, 2, 0);
    assert_eq!(nav.name(), "Books");
    assert!(!library.welcome.is_visible());
    library.show_folder(folder("Talks"));
    wait_for_library(&library, 3, 0);
    assert_eq!(nav.below(&["Spoken"]), ["Books", "Talks"]);
    assert!(nav.select(&Target::All));
    assert_eq!(nav.library(), None, "the last library does not decide");
    let more = folder("More");
    library.show_folder(more.clone());
    respond("Cancel");
    assert_eq!(nav.target(), Some(Target::All));
    library.show_folder(more);
    let dialog = opened("Add to Library");
    widgets::<gtk::DropDown>(&dialog)[0].set_selected(1);
    respond("Add");
    wait_for_library(&library, 4, 0);
    assert_eq!(nav.library(), Some(books));

    // The file cannot be scanned again. Its row and identity must follow the folder as they are.
    let file = music.join("Music.flac");
    let hidden = dir.path().join("away");
    fs::rename(&file, &hidden).unwrap();
    command(&library, 1, "Music", "Move to Library");
    respond("Move");
    wait_for(|| nav.library() == Some(books) && settled(&library, 4, 0));
    assert_eq!(nav.name(), "Music");
    assert_eq!(names(&library), ["Music.flac"]);
    assert_eq!(nav.below(&["My Library"]), Vec::<String>::new());
    let mut folders = nav.below(&["Spoken"]);
    folders.sort_unstable();
    assert_eq!(folders, ["Books", "More", "Music", "Talks"]);
    assert!(library.state.borrow().positions.contains_key(&original));
    fs::rename(hidden, &file).unwrap();
    nav.choose(0, "My Library");
    assert!(invites("My Library"), "its last folder is gone");
    assert!(nav.select(&Target::All));
    assert!(!library.welcome.is_visible());
    assert!(nav.select(&Target::Library(books)));
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, 4, 0);
    assert_eq!(library.navigation.library(), Some(books));
    remove(&library);
    assert!(file.is_file() && first.join("Books.flac").is_file());
    let store = Store::open(&paths.database).unwrap();
    assert_eq!(store.libraries().unwrap().len(), 1);
    assert_eq!(store.roots().unwrap(), []);
    window.close();
    wait_for(|| !window.is_visible());
}
