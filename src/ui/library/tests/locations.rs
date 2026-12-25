//! **This device**: folders outside the library, listed without the index.

use std::{
    cell::{Cell, RefCell},
    ffi::OsStr,
    fs,
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{gdk, gio, glib, prelude::*};
use slop_media_organizer::{
    folder::Column,
    grid::{CellId, RecordId},
    library::{Content, Store},
    tags::{self, Custom, Field, Fields},
};

use super::{
    Grid, Library, Paths, Target, activate, build, editor_dialog, enabled, field, names, paths,
    refresh, row, selected, settled, title_of, wait_for,
};
use crate::ui::{canvas::input, custom_tags::Samples, issues};

const CHOOSE: &str = "Choose a folder under This device to list its files";

/// Browse the home folder, a drive and the file system of a made-up computer next to a library
/// of one folder: the tree, listings and their cancellation, the two Include Subfolders
/// settings, the commands, an edit of a file that is also indexed, Add to Library and Show in
/// Library, and folders and drives that go away.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let raw = OsStr::from_bytes(b"caf\xe9");
    for folder in [
        Path::new("home/.config"),
        Path::new("home/Music/Album"),
        Path::new("home/Music/.hidden"),
        &Path::new("home/Music").join(raw),
        Path::new("home/Other"),
        Path::new("home/Lib"),
        Path::new("home/Big"),
        Path::new("root"),
        Path::new("drive"),
    ] {
        fs::create_dir_all(dir.path().join(folder)).unwrap();
    }
    symlink(home.join("Other"), home.join("Music/link")).unwrap();
    for (name, title) in [
        ("home/Music/top.flac", "Tango"),
        ("home/Music/Album/a.flac", "Alpha"),
        ("home/Music/Album/b.flac", "Bravo"),
        ("home/Other/o.flac", "Oscar"),
        ("home/Lib/l.flac", "Lima"),
        ("drive/d.flac", "Delta"),
    ] {
        let path = dir.path().join(name);
        fs::copy(&fixture, &path).unwrap();
        let title = Fields::from([(Field::Title, vec![title.to_owned()])]);
        tags::write(&path, &title, &Custom::default()).unwrap();
    }
    fs::copy(&fixture, home.join("Music").join(raw).join("r.flac")).unwrap();
    for index in 0..600 {
        fs::write(home.join(format!("Big/{index}.mp3")), b"not audio").unwrap();
    }
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(home.join("Lib")));
    window.present();
    wait_for(|| library.summary.text() == "Lib · 1 file");
    wait_for(|| library.state.borrow().pending.is_empty());
    assert_eq!(library.navigation.below(&["My Library"]), ["Lib"]);
    assert_eq!(
        pc_rows(&library),
        rows(&[(0, "This device")]),
        "This device starts collapsed"
    );

    tree(&library, dir.path());
    listings(&library);
    settings(&library, dir.path());
    cancellation(&library);
    edit_indexed_file(&library, &paths.database);
    add_and_show(&library);
    unmounted_drive(&library, dir.path());
    gone(&library, &home);

    assert_eq!(
        Store::open(&paths.database)
            .unwrap()
            .entries()
            .unwrap()
            .len(),
        2,
        "only the two library folders' files are indexed"
    );
    window.close();
    wait_for(|| !window.is_visible());

    // A folder is no index.
    let database = dir.path().join("drive");
    without_index(app, &Paths { database, ..paths });
}

/// Folders under This device can be listed when the library index cannot be opened, even if the
/// user has hidden them.
fn without_index(app: &gtk::Application, paths: &Paths) {
    let hidden = "[Navigation]\norder=all-files,locations\nhidden=locations\n";
    fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
    fs::write(&paths.settings, hidden).unwrap();
    let (window, library) = build(app, paths, None);
    window.present();
    assert_eq!(library.summary.text(), "Opening the library…");
    wait_for(|| library.summary.text() == "The library could not be opened");
    assert_eq!(library.issues.count(), 1);
    library.issues.widget.emit_clicked();
    let opened = issues::Opened::library();
    let title = &opened.issues()[0][0];
    assert_eq!(title, "Failed to open the library index: drive");
    opened.window.close();
    wait_for(|| !opened.window.is_visible());
    library.navigation.expand(0, "This device", true);
    library.navigation.set_drives(&[("Stick", &paths.database)]);
    library.navigation.choose(1, "Stick");
    wait_for(|| library.summary.text() == "Stick · 1 file");
    wait_for(|| title_of(&library, "d.flac") == "Delta");
    assert!(enabled(&library, "refresh"));
    assert!(!enabled(&library, "add-to-library"));
    assert!(
        !enabled(&library, "settings"),
        "the places of the libraries would be lost"
    );
    assert_eq!(fs::read_to_string(&paths.settings).unwrap(), hidden);
    window.close();
    wait_for(|| !window.is_visible());
}

fn rows(names: &[(u32, &str)]) -> Vec<(u32, String)> {
    let rows = names.iter();
    rows.map(|(depth, name)| (*depth, (*name).to_owned()))
        .collect()
}

/// The row of This device and those below it.
fn pc_rows(library: &Library) -> Vec<(u32, String)> {
    let rows = library.navigation.rows().into_iter();
    rows.skip_while(|(_, name)| name != "This device")
        .take_while(|(depth, name)| *depth > 0 || name == "This device")
        .collect()
}

fn has_row(library: &Library, depth: u32, name: &str) -> bool {
    library
        .navigation
        .rows()
        .contains(&(depth, name.to_owned()))
}

/// Run the main loop for a while, so that anything late would arrive.
fn settle() {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        glib::MainContext::default().iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// This device lists nothing itself. Expanded, it has the home folder, the file system and the
/// drives, and folders show their subfolders once expanded.
fn tree(library: &Library, dir: &Path) {
    let navigation = &library.navigation;
    navigation.choose(0, "This device");
    wait_for(|| library.summary.text() == CHOOSE);
    assert_eq!(library.canvas.read_grid(Grid::rows), 0);
    assert_eq!(navigation.target(), Some(Target::Locations));
    assert!(!navigation.subfolders.is_sensitive());
    assert!(!enabled(library, "edit-tags"), "there is nothing to edit");
    assert!(enabled(library, "add-folder"));
    assert!(
        navigation
            .press(gdk::Key::Menu, gdk::ModifierType::empty())
            .is_none()
    );

    navigation.expand(0, "This device", true);
    assert_eq!(
        pc_rows(library),
        rows(&[(0, "This device"), (1, "Home"), (1, "File System")])
    );
    let drive = dir.join("drive");
    navigation.set_drives(&[
        ("Stick", &drive),
        ("Again", &drive),
        ("Root", &dir.join("root")),
    ]);
    assert_eq!(pc_rows(library)[3..], rows(&[(1, "Stick")]));

    navigation.expand(1, "Home", true);
    wait_for(|| has_row(library, 2, "Other"));
    assert_eq!(
        pc_rows(library)[2..6],
        rows(&[(2, "Big"), (2, "Lib"), (2, "Music"), (2, "Other")]),
        "the home folder leaves out names starting with a dot"
    );
    navigation.expand(2, "Music", true);
    wait_for(|| has_row(library, 3, "link"));
    assert_eq!(
        pc_rows(library)[5..9],
        rows(&[
            (3, ".hidden"),
            (3, "Album"),
            (3, "caf\u{fffd}"),
            (3, "link")
        ]),
        "elsewhere dot names show, as do links to folders and names that are not UTF-8"
    );
    // The tree follows the disk.
    fs::create_dir(dir.join("home/Music/New")).unwrap();
    wait_for(|| has_row(library, 3, "New"));
    fs::remove_dir(dir.join("home/Music/New")).unwrap();
    wait_for(|| !has_row(library, 3, "New"));
}

/// Choosing a folder lists its files at once and fills in their tags. The index stays as it is.
fn listings(library: &Library) {
    let navigation = &library.navigation;
    navigation.choose(2, "Music");
    assert!(library.summary.text().starts_with("Music · "));
    wait_for(|| library.summary.text() == "Music · 1 file");
    assert_eq!(names(library), ["top.flac"]);
    assert_eq!(title_of(library, "top.flac"), "Tango");
    assert!(navigation.subfolders.is_sensitive());
    assert!(!navigation.subfolders.is_active(), "off for This device");
    assert!(enabled(library, "refresh"));
    assert!(settled(library, 1, 0), "the index stays as it is");

    navigation.subfolders.set_active(true);
    wait_for(|| library.summary.text() == "Music · 4 files");
    assert_eq!(names(library), ["top.flac", "a.flac", "b.flac", "r.flac"]);
    wait_for(|| title_of(library, "b.flac") == "Bravo");

    // Leaving the subfolders out keeps the selected files that are still listed, also when the
    // folder is listed again before the first listing has found them.
    let select_all = library.canvas.activate_action("grid.select-all", None);
    select_all.unwrap();
    wait_for(|| library.summary.text() == "Music · 4 of 4 files selected");
    navigation.subfolders.set_active(false);
    activate(library, "refresh");
    assert_eq!(library.summary.text(), "Music · Looking for files…");
    wait_for(|| library.summary.text() == "Music · 1 of 1 file selected");
    assert_eq!(selected(library), ["top.flac"]);
    navigation.subfolders.set_active(true);
    wait_for(|| library.summary.text() == "Music · 1 of 4 files selected");
    assert_eq!(selected(library), ["top.flac"]);
    // It is also the example in the dialog that defines a tag, before any file of the library.
    let example = || library.sample(None, &|_, _| true).map(|file| file.path);
    wait_for(|| example().is_some_and(|path| path.ends_with("Music/top.flac")));

    // A link to a folder and a folder with a name that is not UTF-8 open like any other.
    navigation.choose(3, "link");
    wait_for(|| library.summary.text() == "link · 1 file");
    wait_for(|| title_of(library, "o.flac") == "Oscar");
    assert!(
        !navigation.subfolders.is_active(),
        "the files of Music do not include those behind the link"
    );
    navigation.subfolders.set_active(true);
    wait_for(|| library.summary.text() == "link · 1 file");
    assert!(navigation.subfolders.is_active());
    navigation.choose(3, "caf\u{fffd}");
    wait_for(|| library.summary.text() == "caf\u{fffd} · 1 file");
    assert_eq!(names(library), ["r.flac"]);

    // A folder with more files than a list shows lists none.
    library.state.borrow_mut().max_rows = 3;
    navigation.choose(2, "Music");
    navigation.subfolders.set_active(true);
    wait_for(|| {
        library.summary.text()
            == "Music has 4 files, more than the 3 a list can show. Choose a folder with fewer."
    });
    assert_eq!(library.canvas.read_grid(Grid::rows), 0);
    library.state.borrow_mut().max_rows = 1_000_000;
    activate(library, "refresh");
    wait_for(|| library.summary.text() == "Music · 4 files");
}

/// Include Subfolders keeps one setting for library folders. A folder under This device starts
/// without, unless it is below the one that is listed with its subfolders.
fn settings(library: &Library, dir: &Path) {
    let navigation = &library.navigation;
    let root = library.state.borrow().roots[0].id;
    let lib = Target::Folder {
        root,
        path: "".into(),
    };
    assert!(navigation.subfolders.is_active());
    navigation.choose(3, "Album");
    wait_for(|| library.summary.text() == "Album · 2 files");
    assert!(navigation.subfolders.is_active(), "it is inside Music");
    navigation.choose(2, "Music");
    wait_for(|| library.summary.text() == "Music · 1 file");
    assert!(
        !navigation.subfolders.is_active(),
        "a folder above can have many more files"
    );

    assert!(navigation.select(&lib));
    wait_for(|| library.summary.text() == "Lib · 1 file");
    assert!(navigation.subfolders.is_active(), "on for library folders");
    navigation.choose(2, "Music");
    assert!(!navigation.subfolders.is_active());
    navigation.subfolders.set_active(true);
    wait_for(|| library.summary.text() == "Music · 4 files");
    navigation.choose(2, "Other");
    wait_for(|| library.summary.text() == "Other · 1 file");
    assert!(!navigation.subfolders.is_active(), "it is not inside Music");

    // A drive that has the home folder does not reach to the row of its own that it has.
    let stick = ("Stick", &*dir.join("drive"));
    navigation.set_drives(&[stick, ("Disk", dir)]);
    navigation.choose(1, "Disk");
    navigation.subfolders.set_active(true);
    navigation.choose(1, "Home");
    assert!(!navigation.subfolders.is_active());
    navigation.set_drives(&[stick]);

    navigation.choose(2, "Music");
    navigation.subfolders.set_active(true);
    assert!(navigation.select(&lib));
    navigation.subfolders.set_active(false);
    navigation.choose(2, "Music");
    wait_for(|| library.summary.text() == "Music · 1 file");
    assert!(navigation.select(&lib));
    assert!(
        !navigation.subfolders.is_active(),
        "library folders keep theirs"
    );
    navigation.subfolders.set_active(true);
    navigation.choose(2, "Music");
    wait_for(|| library.summary.text() == "Music · 1 file");
}

/// Choosing another folder ends a listing, and nothing of it arrives later.
fn cancellation(library: &Library) {
    let navigation = &library.navigation;
    navigation.choose(2, "Big");
    navigation.choose(2, "Other");
    wait_for(|| library.summary.text() == "Other · 1 file");
    settle();
    assert_eq!(library.summary.text(), "Other · 1 file");
    assert_eq!(names(library), ["o.flac"]);

    // Left alone, the folder is read to the end. Its issues lead to its files.
    navigation.choose(2, "Big");
    wait_for(|| library.summary.text() == "Big · 600 files" && library.issues.count() == 600);
    library.issues.widget.emit_clicked();
    let opened = issues::Opened::library();
    let title = opened.issues()[0][0].clone();
    assert!(!opened.show.is_sensitive(), "nothing is selected at first");
    let menu = opened.press_menu_key();
    menu.activate_action("issues.show", None).unwrap();
    wait_for(|| !opened.window.is_visible());
    let files = selected(library);
    assert_eq!(files.len(), 1);
    assert_eq!(title, format!("Failed to read: {}", files[0]));
    assert!(matches!(navigation.target(), Some(Target::Place(_))));
    // They are gone with the folder.
    navigation.choose(2, "Other");
    wait_for(|| library.issues.count() == 0);
}

/// The title of a file as the index has it.
fn indexed_title(database: &Path, name: &str) -> String {
    let entries = Store::open(database).unwrap().entries().unwrap();
    let entry = entries
        .into_iter()
        .find(|entry| entry.path.file_name() == Some(name.as_ref()))
        .unwrap();
    match entry.content {
        Content::Readable(info) => info
            .in_file(&Custom::default())
            .values(Field::Title)
            .join("; "),
        _ => String::new(),
    }
}

/// A file edited from This device shows its new values and stays selected. As its folder is in a
/// library too, the index takes the values as well. A refresh of the library leaves This device as
/// it is, and Refresh there lists the folder again.
fn edit_indexed_file(library: &std::rc::Rc<Library>, database: &Path) {
    let navigation = &library.navigation;
    navigation.choose(2, "Lib");
    wait_for(|| library.summary.text() == "Lib · 1 file");
    wait_for(|| title_of(library, "l.flac") == "Lima");
    input::click_row(&library.canvas, row(library, "l.flac"));
    wait_for(|| library.summary.text() == "Lib · 1 of 1 file selected");
    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.status.text().is_empty());
    assert!(!enabled(library, "refresh"), "not under an open editor");
    let title = CellId {
        record: RecordId(0),
        field: field(Column::Tag(Field::Title)),
    };
    view.canvas
        .with_grid(|grid| assert!(grid.edit(title, "Edited")));
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| !dialog.is_visible());
    wait_for(|| title_of(library, "l.flac") == "Edited");
    assert_eq!(selected(library), ["l.flac"]);
    wait_for(|| library.state.borrow().pending.is_empty());
    assert_eq!(indexed_title(database, "l.flac"), "Edited");
    assert_eq!(library.summary.text(), "Lib · 1 of 1 file selected");

    refresh(library);
    wait_for(|| library.state.borrow().pending.is_empty());
    assert!(
        !library.show_folders(),
        "the selection stays on This device"
    );
    assert!(navigation.is_expanded(0, "This device") && navigation.is_expanded(1, "Home"));
    assert!(navigation.is_expanded(2, "Music"));
    assert!(matches!(navigation.target(), Some(Target::Place(_))));
    assert_eq!(library.summary.text(), "Lib · 1 of 1 file selected");
    assert_eq!(selected(library), ["l.flac"]);

    activate(library, "refresh");
    assert_eq!(library.summary.text(), "Lib · Looking for files…");
    wait_for(|| library.summary.text() == "Lib · 1 of 1 file selected");
    assert_eq!(title_of(library, "l.flac"), "Edited");
}

/// The context menu of a folder under This device adds it to the library selected last and goes
/// there, or goes to it when a library has it already.
fn add_and_show(library: &Library) {
    let navigation = &library.navigation;
    let attribute = |menu: &gtk::PopoverMenu, name| {
        let value = menu_value(menu, name);
        value.get::<String>().unwrap()
    };
    assert!(navigation.right_click(0, "This device").is_none());
    assert!(navigation.right_click(0, "My Library").is_none());
    let menu = navigation.right_click(2, "Other").expect("a menu opens");
    wait_for(|| library.summary.text() == "Other · 1 file");
    assert!(matches!(navigation.target(), Some(Target::Place(_))));
    assert_eq!(
        attribute(&menu, gio::MENU_ATTRIBUTE_LABEL),
        "Add to Library"
    );
    menu.popdown();
    assert!(
        navigation
            .press(gdk::Key::F10, gdk::ModifierType::empty())
            .is_none()
    );
    let menu = navigation
        .press(gdk::Key::F10, gdk::ModifierType::SHIFT_MASK)
        .expect("Shift+F10 opens the menu");
    menu.popdown();
    let menu = navigation
        .press(gdk::Key::Menu, gdk::ModifierType::empty())
        .expect("the Menu key opens the menu");
    let action = attribute(&menu, gio::MENU_ATTRIBUTE_ACTION);
    assert_eq!(action, "win.add-to-library");
    // The menu's own action name reaches the window from where the menu sits.
    let folder = menu_value(&menu, gio::MENU_ATTRIBUTE_TARGET);
    menu.activate_action(&action, Some(&folder)).unwrap();
    menu.popdown();
    wait_for(|| library.state.borrow().roots.len() == 2);
    wait_for(|| matches!(navigation.target(), Some(Target::Folder { .. })));
    wait_for(|| library.summary.text() == "Other · 1 file");
    wait_for(|| settled(library, 2, 0));
    assert!(navigation.subfolders.is_active(), "the library's setting");
    let folders = navigation.below(&["My Library"]);
    assert_eq!(folders, ["Lib", "Other"]);
    assert!(
        navigation.is_expanded(1, "Home"),
        "This device stays as it was"
    );

    navigation.choose(2, "Lib");
    wait_for(|| library.summary.text() == "Lib · 1 file");
    let menu = navigation.right_click(2, "Other").expect("a menu opens");
    assert_eq!(
        attribute(&menu, gio::MENU_ATTRIBUTE_LABEL),
        "Show in Library"
    );
    // The command is about the folder the menu was opened for, whatever is selected by then.
    let folder = menu_value(&menu, gio::MENU_ATTRIBUTE_TARGET);
    navigation.choose(2, "Lib");
    assert!(!menu.is_visible(), "another selection closes the menu");
    let action = library.action("add-to-library").unwrap();
    action.activate(Some(&folder));
    wait_for(|| matches!(navigation.target(), Some(Target::Folder { .. })));
    wait_for(|| library.summary.text() == "Other · 1 file");
    assert_eq!(library.state.borrow().roots.len(), 2);
}

/// An attribute of the first item in a context menu, which only **Include Subfolders** follows.
fn menu_value(menu: &gtk::PopoverMenu, name: &str) -> glib::Variant {
    let model = menu.menu_model().unwrap();
    assert_eq!(model.n_items(), 2);
    let last = model.item_attribute_value(1, gio::MENU_ATTRIBUTE_ACTION, None);
    assert_eq!(last.unwrap().str(), Some("win.include-subfolders"));
    model.item_attribute_value(0, name, None).unwrap()
}

/// A drive that is not mounted has a row. Choosing it opens the drive, as does F5 after that has
/// failed, and expanding it. The row stays chosen and expanded once the drive is mounted.
fn unmounted_drive(library: &Library, dir: &Path) {
    let navigation = &library.navigation;
    let folder = dir.join("share");
    fs::create_dir_all(folder.join("Sub")).unwrap();
    fs::copy(dir.join("drive/d.flac"), folder.join("s.flac")).unwrap();
    let (attempts, answer) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(None)));
    navigation.set_opener({
        let (attempts, answer) = (Rc::clone(&attempts), Rc::clone(&answer));
        async move |number| {
            assert_eq!(number, 0);
            attempts.set(attempts.get() + 1);
            loop {
                if let Some(answer) = answer.take() {
                    return answer;
                }
                // Seldom enough for the rows, which wait until nothing else happens.
                glib::timeout_future(Duration::from_millis(50)).await;
            }
        }
    });
    navigation.set_drive("Share", None);
    assert!(has_row(library, 1, "Share"));
    settle();
    assert_eq!(attempts.get(), 0, "nothing is opened unasked");

    // Passing by does not open it.
    navigation.choose(1, "Share");
    assert_eq!(library.summary.text(), "Share · Opening…");
    assert!(!navigation.subfolders.is_sensitive());
    assert_eq!(library.canvas.read_grid(Grid::rows), 0);
    navigation.choose(1, "Home");
    settle();
    assert_eq!(attempts.get(), 0);

    navigation.choose(1, "Share");
    wait_for(|| attempts.get() == 1);
    answer.replace(Some(Err("could not be opened: it is far away".to_owned())));
    let failed = "Share could not be opened: it is far away · Press F5 to try again";
    wait_for(|| library.summary.text() == failed);
    activate(library, "refresh");
    assert_eq!(library.summary.text(), "Share · Opening…");
    wait_for(|| attempts.get() == 2);
    answer.replace(Some(Ok(())));
    wait_for(|| answer.borrow().is_none());
    navigation.set_drive("Share", Some(&folder));
    assert_eq!(navigation.target(), Some(Target::Place(folder.clone())));
    wait_for(|| library.summary.text() == "Share · 1 file");
    assert!(navigation.subfolders.is_sensitive());

    // Unmounting it closes the list and does not mount it again.
    navigation.set_drive("Share", None);
    let text = format!("Share is no longer available · {CHOOSE}");
    wait_for(|| library.summary.text() == text);
    settle();
    assert_eq!(attempts.get(), 2);
    assert!(has_row(library, 1, "Share"));

    // Expanding chooses it, and its subfolders show once it is mounted.
    navigation.expand(1, "Share", true);
    wait_for(|| attempts.get() == 3);
    assert_eq!(library.summary.text(), "Share · Opening…");
    answer.replace(Some(Err("was not opened".to_owned())));
    wait_for(|| library.summary.text().starts_with("Share was not opened"));
    assert!(!navigation.is_expanded(1, "Share"), "to be expanded again");
    // One that is expanded just after it was chosen is opened once, also if that fails at once.
    navigation.choose(1, "Home");
    answer.replace(Some(Err("was not opened".to_owned())));
    navigation.choose(1, "Share");
    navigation.expand(1, "Share", true);
    wait_for(|| library.summary.text().starts_with("Share was not opened"));
    settle();
    assert_eq!(attempts.get(), 4);
    navigation.expand(1, "Share", true);
    wait_for(|| attempts.get() == 5);
    navigation.set_drive("Share", Some(&folder));
    wait_for(|| has_row(library, 2, "Sub"));
    wait_for(|| library.summary.text() == "Share · 1 file");
    answer.replace(Some(Ok(())));
    wait_for(|| answer.borrow().is_none());

    // Another row stays chosen while the drive is opened.
    navigation.set_drive("Share", None);
    navigation.choose(1, "Share");
    wait_for(|| attempts.get() == 6);
    navigation.choose(2, "Lib");
    navigation.set_drive("Share", Some(&folder));
    wait_for(|| library.summary.text() == "Lib · 1 file");
    answer.replace(Some(Ok(())));
    wait_for(|| answer.borrow().is_none());
    assert!(matches!(navigation.target(), Some(Target::Place(_))));
}

/// A folder without permission, a deleted folder and an unmounted drive each say what
/// happened. Collapsing a row above the chosen folder chooses that row.
fn gone(library: &Library, home: &Path) {
    let navigation = &library.navigation;
    let locked = home.join("Locked");
    fs::create_dir(&locked).unwrap();
    fs::create_dir(home.join("Gone")).unwrap();
    fs::write(home.join("Gone/g.mp3"), b"not audio").unwrap();
    wait_for(|| has_row(library, 2, "Locked") && has_row(library, 2, "Gone"));
    let permissions = fs::metadata(&locked).unwrap().permissions();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    // An administrator can read the folder anyway.
    let denied = fs::read_dir(&locked).is_err();
    navigation.choose(2, "Locked");
    wait_for(|| !library.summary.text().ends_with("Looking for files…"));
    fs::set_permissions(&locked, permissions).unwrap();
    if denied {
        let text = library.summary.text();
        let expected = "Locked could not be read: Permission denied";
        assert!(text.starts_with(expected), "{text}");
    }

    navigation.choose(2, "Gone");
    wait_for(|| library.summary.text() == "Gone · 1 file" && library.issues.count() == 1);
    let menu = navigation.right_click(2, "Gone").expect("a menu opens");
    fs::remove_dir_all(home.join("Gone")).unwrap();
    wait_for(|| library.summary.text() == "Gone is no longer available · Home · 0 files");
    assert!(!menu.is_visible(), "the menu goes with its folder");
    assert!(!has_row(library, 2, "Gone"));
    // The note lasts until the next choice.
    navigation.choose(2, "Other");
    wait_for(|| library.summary.text() == "Other · 1 file");

    navigation.choose(3, "Album");
    wait_for(|| library.summary.text() == "Album · 2 files");
    // Another row can lead to the folder in view. It goes by that row's name then.
    let drive = home.with_file_name("drive");
    navigation.set_drives(&[("Stick", &drive), ("Records", &home.join("Music/Album"))]);
    navigation.choose(1, "Records");
    assert_eq!(library.summary.text(), "Records · 2 files");
    navigation.choose(3, "Album");
    assert_eq!(library.summary.text(), "Album · 2 files");
    navigation.expand(1, "Home", false);
    wait_for(|| library.summary.text() == "Home · 0 files");

    navigation.expand(1, "Stick", true);
    navigation.choose(1, "Stick");
    wait_for(|| library.summary.text() == "Stick · 1 file");
    wait_for(|| title_of(library, "d.flac") == "Delta");
    navigation.set_drives(&[]);
    let text = format!("Stick is no longer available · {CHOOSE}");
    wait_for(|| library.summary.text() == text);
    assert_eq!(navigation.target(), Some(Target::Locations));
    assert_eq!(library.canvas.read_grid(Grid::rows), 0);
    assert!(!has_row(library, 1, "Stick"));
}
