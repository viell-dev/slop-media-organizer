use std::{fs, path::Path};

use gtk::gdk;
use slop_media_organizer::{
    folder::{COLUMNS, Column},
    grid::{CellId, FieldId, Position, RecordId},
    library::Store,
    tags::{self, Field, Fields},
};

use super::*;
use crate::ui::{
    View,
    canvas::{DEFAULT_WIDTH, input},
    editor::tests::respond,
    wait_for,
};

/// Index a folder, select files with the pointer and keyboard, sort and rearrange columns, edit
/// the selection in the editor and return, undo after closing it, find missing files, restart
/// on a new folder, start again, add a folder under an open editor, remove the music folder and
/// undo a save of a file it held.
pub(in crate::ui) fn round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    for folder in ["Album", "Other"] {
        fs::create_dir_all(music.join(folder)).unwrap();
    }
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    for (name, title) in [
        ("Album/a.flac", "Charlie"),
        ("Album/b.flac", "Alpha"),
        ("Album/c.flac", "Bravo"),
        ("Other/d.flac", "Delta"),
    ] {
        let path = music.join(name);
        fs::copy(&fixture, &path).unwrap();
        tags::write(
            &path,
            &Fields::from([(Field::Title, vec![title.to_owned()])]),
        )
        .unwrap();
    }
    fs::write(music.join("broken.mp3"), b"not audio").unwrap();
    let paths = Paths {
        database: dir.path().join("data/library.sqlite3"),
        columns: dir.path().join("config/library-columns.ini"),
        editor_columns: dir.path().join("config/columns.ini"),
    };
    let app = gtk::Application::builder()
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(None::<&gio::Cancellable>).unwrap();
    assert_eq!(
        app.accels_for_action("win.edit-tags"),
        Vec::<glib::GString>::new()
    );

    let (window, library) = build(&app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.status.text() == "Library: 5 files · 1 could not be read");
    wait_for(|| library.summary.text() == "Music · 5 files");
    assert_eq!(app.accels_for_action("win.edit-tags"), ["<Control>e"]);
    assert!(!enabled(&library, "edit-tags"), "nothing is selected yet");

    select_with_input(&library);
    sort_and_move_columns(&library);
    edit_round_trip(&library, &music, &paths.database);
    undo_after_closing(&library);
    context_menu(&library);
    navigation(&library);
    row_limit(&library);
    missing_files(&library, &music);
    window.close();
    wait_for(|| !window.is_visible());

    // The reopened library shows a folder created since, once its refresh finds it.
    let new = music.join("New/e.flac");
    fs::create_dir(music.join("New")).unwrap();
    fs::copy(&fixture, &new).unwrap();
    let original = tags::read(&new).unwrap().fields.get(&Field::Title).cloned();
    let instance = Instance::default();
    instance.present(&app, &paths, Some(music.join("New")));
    let library = instance.0.borrow().upgrade().unwrap();
    wait_for(|| library.summary.text() == "New · 1 file");
    wait_for(|| library.status.text() == "Library: 6 files · 1 could not be read");
    // Starting again presents the same window, showing the folder asked for.
    instance.present(&app, &paths, Some(music.join("Album")));
    wait_for(|| library.summary.text() == "Album · 3 files");
    assert_eq!(title_of(&library, "a.flac"), "Charlie");
    let window = library.window.upgrade().unwrap();
    assert_eq!(app.windows(), [window.clone().upcast::<gtk::Window>()]);

    queued_addition(
        &library,
        &dir.path().join("Extra"),
        &music.join("New"),
        |folder| instance.present(&app, &paths, Some(folder)),
    );
    remove_folder(&library, &music, &paths.database);
    undo_after_removal(&library, &new, original.as_ref());
    window.close();
    wait_for(|| !window.is_visible());
}

/// Select a file with a click, move past a control row with Ctrl+Down and add another file
/// with Ctrl+Space.
fn select_with_input(library: &Library) {
    let canvas = &library.canvas;
    let first = row(library, "a.flac");
    assert_eq!(row(library, "b.flac"), first + 1);
    assert_eq!(row(library, "c.flac"), first + 2);
    input::click_row(canvas, first);
    assert_eq!(selected(library), ["a.flac"]);
    for _ in 0..2 {
        assert!(input::press(
            canvas,
            gdk::Key::Down,
            gdk::ModifierType::CONTROL_MASK
        ));
    }
    assert_eq!(
        selected(library),
        ["a.flac"],
        "Ctrl+Down only moves the focus"
    );
    assert!(input::press(
        canvas,
        gdk::Key::space,
        gdk::ModifierType::CONTROL_MASK
    ));
    assert_eq!(selected(library), ["a.flac", "c.flac"]);
    wait_for(|| library.summary.text() == "Music · 2 of 5 files selected");
    assert!(enabled(library, "edit-tags"));
    // Typing never starts an edit in the library.
    assert!(!input::press(
        canvas,
        gdk::Key::x,
        gdk::ModifierType::empty()
    ));
    assert!(canvas.editor().is_none());
}

fn sort_and_move_columns(library: &Library) {
    let canvas = &library.canvas;
    let title = column(library, Column::Tag(Field::Title));
    input::click_heading(canvas, title);
    assert_eq!(
        &names(library)[1..],
        ["b.flac", "c.flac", "a.flac", "d.flac"],
        "sorted by title, the file without one first"
    );
    assert_eq!(selected(library), ["c.flac", "a.flac"]);
    input::drag_column(canvas, title, -DEFAULT_WIDTH - 20);
    assert_eq!(column(library, Column::Tag(Field::Title)), title - 1);
    canvas.with_grid(|grid| assert!(grid.set_column_visible(field(Column::Folder), false)));
    assert_eq!(selected(library), ["c.flac", "a.flac"]);
    wait_for(|| library.summary.text() == "Music · 2 of 5 files selected");
}

/// Edit both selected files, save one and discard the other, and see the library take the
/// saved value only.
fn edit_round_trip(library: &Library, music: &Path, database: &Path) {
    let indexed = |name: &str| {
        Store::open(database)
            .unwrap()
            .entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.path.file_name() == Some(name.as_ref()))
            .unwrap()
    };
    let control = music.join("Album/b.flac");
    let control_bytes = fs::read(&control).unwrap();
    let control_entry = indexed("b.flac");
    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 2 Files");
    wait_for(|| view.status.text() == "2 files");
    assert!(!enabled(library, "edit-tags"), "one editor at a time");
    let file_name = FieldId(0);
    let title = field(Column::Tag(Field::Title));
    let edited = |row| CellId {
        record: RecordId(row),
        field: title,
    };
    view.canvas.with_grid(|grid| {
        assert_eq!(grid.value(edited(0)), "Bravo");
        assert_eq!(
            grid.value(CellId {
                record: RecordId(1),
                field: file_name
            }),
            "a.flac",
            "the editor lists the files in the library's order"
        );
        assert!(grid.edit(edited(1), "Zulu"));
    });
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| view.status.text() == "Saved 1 of 1 · 0 failed");
    view.canvas
        .with_grid(|grid| assert!(grid.edit(edited(0), "Discarded")));
    dialog.close();
    respond("Discard Edits");
    wait_for(|| !dialog.is_visible());

    wait_for(|| title_of(library, "a.flac") == "Zulu");
    wait_for(|| library.state.borrow().pending.is_empty());
    assert_eq!(
        fs::read(&control).unwrap(),
        control_bytes,
        "the control stays"
    );
    assert_eq!(indexed("b.flac"), control_entry);
    assert_eq!(title_of(library, "c.flac"), "Bravo");
    assert_eq!(title_of(library, "b.flac"), "Alpha");
    assert_eq!(selected(library), ["c.flac", "a.flac"]);
    assert!(
        row(library, "a.flac") > row(library, "d.flac"),
        "the saved title sorts into place"
    );
    let disk =
        |name| tags::read(&music.join("Album").join(name)).unwrap().fields[&Field::Title].clone();
    assert_eq!(
        (disk("a.flac"), disk("c.flac")),
        (vec!["Zulu".into()], vec!["Bravo".into()])
    );
    let titles: Vec<_> = Store::open(database)
        .unwrap()
        .entries()
        .unwrap()
        .into_iter()
        .filter_map(|entry| match entry.content {
            Content::Readable(info) => Some((
                entry.path.file_name()?.to_string_lossy().into_owned(),
                info.fields.get(&Field::Title)?.join("; "),
            )),
            _ => None,
        })
        .collect();
    assert!(titles.contains(&("a.flac".into(), "Zulu".into())));
    assert!(titles.contains(&("c.flac".into(), "Bravo".into())));
}

/// Undo Last Save reopens the editor on the saved file after the first editor has closed.
fn undo_after_closing(library: &Library) {
    assert!(enabled(library, "undo-last-save"));
    activate(library, "undo-last-save");
    let (dialog, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.status.text() == "1 file");
    dialog.activate_action("batch.undo", None).unwrap();
    wait_for(|| view.status.text() == "Restored 1 of 1 · 0 failed");
    dialog.close();
    wait_for(|| !dialog.is_visible());
    wait_for(|| title_of(library, "a.flac") == "Charlie");
    assert!(!enabled(library, "undo-last-save"));
}

fn context_menu(library: &Library) {
    let canvas = &library.canvas;
    let attribute = |menu: &gtk::PopoverMenu, item, name| {
        menu.menu_model()
            .unwrap()
            .item_attribute_value(item, name, None)
            .and_then(|value| value.get::<String>())
            .unwrap()
    };
    let label = |menu: &gtk::PopoverMenu, item| attribute(menu, item, "label");
    let menu = input::right_click_row(canvas, row(library, "b.flac"));
    assert_eq!(
        selected(library),
        ["b.flac"],
        "right-click selects an unselected row"
    );
    assert_eq!(label(&menu, 0), "Edit Tags of 1 File…");
    assert_eq!(attribute(&menu, 0, "action"), "win.edit-tags");
    assert_eq!(label(&menu, 1), "Select All");
    // The menu's own action names reach the window and the grid from where the menu sits.
    menu.activate_action(&attribute(&menu, 1, "action"), None)
        .unwrap();
    menu.popdown();
    let menu = input::right_click_row(canvas, row(library, "b.flac"));
    assert_eq!(
        selected(library).len(),
        5,
        "right-click inside the selection keeps it"
    );
    assert_eq!(label(&menu, 0), "Edit Tags of 5 Files…");
    menu.popdown();
    assert!(input::press(
        canvas,
        gdk::Key::Menu,
        gdk::ModifierType::empty()
    ));
    assert!(menu.is_visible(), "the Menu key opens the menu");
    menu.popdown();
}

/// Changing folders keeps the selected files that remain listed and drops the others, so no
/// selection hides outside the list.
fn navigation(library: &Library) {
    let Target::Folder { root, .. } = library.navigation.target() else {
        panic!("the added folder is shown");
    };
    let folder = |path: &str| Target::Folder {
        root,
        path: path.into(),
    };
    assert!(library.navigation.select(&folder("Album")));
    wait_for(|| library.summary.text() == "Album · 3 of 3 files selected");
    assert!(library.navigation.select(&folder("")));
    wait_for(|| library.summary.text() == "Music · 3 of 5 files selected");
    assert_eq!(
        selected(library),
        ["b.flac", "c.flac", "a.flac"],
        "the file outside Album was dropped"
    );
    library.navigation.subfolders.set_active(false);
    wait_for(|| library.summary.text() == "Music · 1 file");
    assert_eq!(selected(library), Vec::<String>::new());
    library.navigation.subfolders.set_active(true);
    wait_for(|| library.summary.text() == "Music · 5 files");
    assert!(library.navigation.select(&Target::All));
    wait_for(|| library.summary.text() == "All Music · 5 files");
    assert!(!library.navigation.subfolders.is_sensitive());
    assert!(
        !enabled(library, "remove-folder"),
        "All Music is not a library folder"
    );
}

/// A scope with more files than the list can show lists none of them and says why, so no command
/// acts on files out of sight.
fn row_limit(library: &Library) {
    library.state.borrow_mut().max_rows = 4;
    library.show_scope();
    assert_eq!(
        library.summary.text(),
        "All Music has 5 files, more than the 4 a list can show. Choose a folder with fewer."
    );
    assert_eq!(library.canvas.read_grid(Grid::rows), 0);
    assert!(!enabled(library, "edit-tags"));
    let root = library.state.borrow().roots[0].id;
    assert!(library.navigation.select(&Target::Folder {
        root,
        path: "Album".into(),
    }));
    wait_for(|| library.summary.text() == "Album · 3 files");
    library.state.borrow_mut().max_rows = usize::try_from(MAX_ROWS).unwrap();
    assert!(library.navigation.select(&Target::All));
    wait_for(|| library.summary.text() == "All Music · 5 files");
}

/// A folder added just before the editor opens joins All Music without moving the list, and a
/// folder asked for while the editor is open, as by starting the app again, is shown once the
/// editor closes.
fn queued_addition(library: &Rc<Library>, extra: &Path, new: &Path, present: impl Fn(PathBuf)) {
    assert!(library.navigation.select(&Target::All));
    wait_for(|| library.summary.text() == "All Music · 6 files");
    input::click_row(&library.canvas, row(library, "e.flac"));
    wait_for(|| library.summary.text() == "All Music · 1 of 6 files selected");
    fs::create_dir(extra).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    fs::copy(fixture, extra.join("f.flac")).unwrap();
    library.show_folder(extra.to_owned());
    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.status.text() == "1 file");
    present(new.to_owned());
    wait_for(|| library.state.borrow().pending.is_empty());
    assert_eq!(
        library.state.borrow().roots.len(),
        2,
        "the folder was added"
    );
    wait_for(|| library.summary.text() == "All Music · 1 of 7 files selected");

    // A save to undo once the folder has left the library.
    let title = CellId {
        record: RecordId(0),
        field: field(Column::Tag(Field::Title)),
    };
    view.canvas
        .with_grid(|grid| assert!(grid.edit(title, "Echo")));
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| view.status.text() == "Saved 1 of 1 · 0 failed");
    dialog.close();
    wait_for(|| !dialog.is_visible());
    wait_for(|| library.summary.text() == "New · 1 of 1 file selected");
    wait_for(|| title_of(library, "e.flac") == "Echo");
}

/// Undo Last Save still reaches a file whose library folder has been removed.
fn undo_after_removal(library: &Library, file: &Path, original: Option<&Vec<String>>) {
    activate(library, "undo-last-save");
    let (dialog, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.status.text() == "1 file");
    dialog.activate_action("batch.undo", None).unwrap();
    wait_for(|| view.status.text() == "Restored 1 of 1 · 0 failed");
    dialog.close();
    wait_for(|| !dialog.is_visible());
    assert_eq!(
        tags::read(file).unwrap().fields.get(&Field::Title),
        original
    );
}

/// A file that disappears stays listed as missing with its last values, and returns.
fn missing_files(library: &Library, music: &Path) {
    let path = music.join("Other/d.flac");
    let held = music.with_file_name("held.flac");
    fs::rename(&path, &held).unwrap();
    activate(library, "refresh");
    wait_for(|| library.status.text() == "Library: 5 files · 1 missing · 1 could not be read");
    assert_eq!(title_of(library, "d.flac"), "Delta");
    assert_eq!(text(library, "d.flac", Column::Status), "Missing");
    let unreadable = text(library, "broken.mp3", Column::Status);
    assert!(!unreadable.is_empty() && unreadable != "Missing");
    fs::rename(&held, &path).unwrap();
    activate(library, "refresh");
    wait_for(|| library.status.text() == "Library: 5 files · 1 could not be read");
    assert_eq!(text(library, "d.flac", Column::Status), "");
}

/// Removing a folder forgets its files in every scope, including one chosen meanwhile.
fn remove_folder(library: &Library, music: &Path, database: &Path) {
    let roots = Store::open(database).unwrap().roots().unwrap();
    let root = roots.iter().find(|root| root.path == music).unwrap().id;
    assert!(library.navigation.select(&Target::Folder {
        root,
        path: PathBuf::new(),
    }));
    assert!(enabled(library, "remove-folder"));
    activate(library, "remove-folder");
    respond("Remove from Library");
    assert!(library.navigation.select(&Target::All));
    wait_for(|| library.state.borrow().roots.len() == 1);
    assert_eq!(library.summary.text(), "All Music · 1 file");
    assert_eq!(names(library), ["f.flac"]);
    let left = Store::open(database).unwrap().roots().unwrap();
    assert_eq!(left.len(), roots.len() - 1);
    assert!(left.iter().all(|known| known.id != root));
    assert!(music.join("Album/a.flac").exists(), "files stay on disk");
}

fn editor_dialog(title: &str) -> (gtk::Window, View) {
    let find = || {
        gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|window| window.downcast::<gtk::Window>().ok())
            .find(|window| window.is_visible() && window.title().as_deref() == Some(title))
    };
    wait_for(|| find().is_some());
    let dialog = find().unwrap();
    let layout = dialog.child().and_downcast::<gtk::Box>().unwrap();
    let canvas = layout
        .first_child()
        .and_then(|workspace| workspace.first_child())
        .and_downcast::<gtk::ScrolledWindow>()
        .and_then(|body| body.child())
        .and_downcast::<Canvas>()
        .unwrap();
    let status = layout
        .last_child()
        .and_then(|controls| controls.last_child())
        .and_downcast::<gtk::Label>()
        .unwrap();
    (
        dialog,
        View {
            layout,
            canvas,
            status,
        },
    )
}

/// Run a window action, as its button, menu item or shortcut would.
fn activate(library: &Library, name: &str) {
    assert!(enabled(library, name), "{name} is enabled");
    library.action(name).unwrap().activate(None);
}

fn enabled(library: &Library, name: &str) -> bool {
    library.action(name).unwrap().is_enabled()
}

fn field(column: Column) -> FieldId {
    FieldId(COLUMNS.iter().position(|&known| known == column).unwrap())
}

/// The display column showing `column`.
fn column(library: &Library, column: Column) -> usize {
    library.canvas.read_grid(|grid| {
        (0..grid.columns())
            .find(|&index| grid.field(index) == field(column))
            .unwrap()
    })
}

/// The file names in display order.
fn names(library: &Library) -> Vec<String> {
    library.canvas.read_grid(|grid| {
        (0..grid.rows())
            .map(|row| {
                let record = grid.cell(Position { row, column: 0 }).record;
                grid.value(CellId {
                    record,
                    field: FieldId(0),
                })
                .into_owned()
            })
            .collect()
    })
}

fn row(library: &Library, name: &str) -> u32 {
    let row = names(library)
        .iter()
        .position(|known| known == name)
        .unwrap();
    u32::try_from(row).unwrap()
}

/// The selected file names in display order.
fn selected(library: &Library) -> Vec<String> {
    library.canvas.read_grid(|grid| {
        grid.selected_records()
            .into_iter()
            .map(|record| {
                grid.value(CellId {
                    record,
                    field: FieldId(0),
                })
                .into_owned()
            })
            .collect()
    })
}

fn text(library: &Library, name: &str, column: Column) -> String {
    let row = row(library, name);
    library.canvas.read_grid(|grid| {
        let record = grid.cell(Position { row, column: 0 }).record;
        grid.value(CellId {
            record,
            field: field(column),
        })
        .into_owned()
    })
}

fn title_of(library: &Library, name: &str) -> String {
    text(library, name, Column::Tag(Field::Title))
}
