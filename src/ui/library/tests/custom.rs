//! Custom tags through the windows: define one in the library, edit its values and rename it
//! in the tag editor, and remove it.

use std::{fs, path::Path};

use gtk::{AccessibleRelation, AccessibleState, gdk, prelude::*};
use slop_media_organizer::{
    folder::COLUMNS,
    grid::{CellId, FieldId, Grid, RecordId},
    library::Store,
    tags::{self, Custom, CustomId, CustomTag, Field, Fields},
};

use super::{
    Canvas, Library, Paths, activate, build, editor_dialog, enabled, row, selected, wait_for,
};
use crate::ui::{
    canvas::{column_list, input, manage_columns_dialog},
    custom_tags::Refused,
    editor::tests::{button, respond},
};

/// The definition the files were written with, as by another program.
fn written() -> Custom {
    [CustomTag {
        id: CustomId(1),
        name: "Written".into(),
        locations: [
            Some("TXXX:Occasion".into()),
            Some("OCCASION".into()),
            None,
            None,
            None,
        ],
    }]
    .into_iter()
    .collect()
}

fn occasion(path: &Path) -> Vec<String> {
    let fields = tags::read(path, &written()).unwrap().fields;
    fields
        .get(&Field::Custom(CustomId(1)))
        .cloned()
        .unwrap_or_default()
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for (name, value) in [("a.flac", "Party"), ("b.mp3", "Dinner"), ("c.m4a", "")] {
        let path = music.join(name);
        let fixture = format!("tone.{}", name.rsplit('.').next().unwrap());
        fs::copy(fixtures.join(fixture), &path).unwrap();
        if !value.is_empty() {
            let edit = Fields::from([(Field::Custom(CustomId(1)), vec![value.to_owned()])]);
            tags::write(&path, &edit, &written()).unwrap();
        }
    }
    let paths = Paths {
        database: dir.path().join("data/library.sqlite3"),
        columns: dir.path().join("config/library-columns.ini"),
        editor_columns: dir.path().join("config/columns.ini"),
        places: super::places(dir.path()),
    };
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| library.status.text() == "My Library: 3 files");
    input::click_row(&library.canvas, row(&library, "a.flac"));
    assert!(input::press(
        &library.canvas,
        gdk::Key::Down,
        gdk::ModifierType::SHIFT_MASK
    ));
    assert_eq!(selected(&library), ["a.flac", "b.mp3"]);

    define(&library);
    assert_eq!(
        selected(&library),
        ["a.flac", "b.mp3"],
        "the rows stay selected"
    );
    library.canvas.flush_column_settings();
    let settings = fs::read_to_string(&paths.columns).unwrap();
    assert!(settings.contains("custom-1"), "{settings}");

    wait_for(|| enabled(&library, "edit-tags"));
    edit_and_rename(&library, &music);
    remove(&library);
    assert_eq!(selected(&library), ["a.flac", "b.mp3"]);
    assert_eq!(occasion(&music.join("a.flac")), ["Wedding"]);
    assert_eq!(occasion(&music.join("b.mp3")), ["Dinner"]);
    library.canvas.flush_column_settings();
    let settings = fs::read_to_string(&paths.columns).unwrap();
    assert!(!settings.contains("custom-1"), "{settings}");
    assert!(
        Store::open(&paths.database)
            .unwrap()
            .custom_tags()
            .unwrap()
            .is_empty()
    );
    window.close();
    wait_for(|| !window.is_visible());

    // Column settings that still name the removed tag load without it.
    fs::write(
        &paths.columns,
        "[Columns]\norder=custom-1,title\n[custom-1]\nvisible=true\nwidth=90\n\
         [title]\nvisible=true\nwidth=200\n",
    )
    .unwrap();
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.status.text() == "My Library: 3 files");
    library.canvas.read_grid(|grid| {
        assert_eq!(grid.title(grid.field(0)), "Title");
        assert_eq!(grid.fields(), COLUMNS.len());
    });
    window.close();
    wait_for(|| !window.is_visible());
}

/// The window titled `title`, once it shows.
fn window(title: &str) -> gtk::Window {
    let find = || {
        gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|window| window.downcast::<gtk::Window>().ok())
            .find(|window| window.is_visible() && window.title().as_deref() == Some(title))
    };
    wait_for(|| find().is_some());
    find().unwrap()
}

/// The name entry and the key entries of the custom tag dialog.
fn entries(dialog: &gtk::Window) -> (gtk::Entry, [gtk::Entry; 5]) {
    let content = dialog.child().and_downcast::<gtk::Grid>().unwrap();
    let entry = |row| {
        let entry = content
            .child_at(1, row)
            .and_downcast::<gtk::Entry>()
            .unwrap();
        let label = content
            .child_at(0, row)
            .and_downcast::<gtk::Label>()
            .unwrap();
        assert_eq!(
            label.mnemonic_widget().as_ref(),
            Some(entry.upcast_ref()),
            "the label's mnemonic moves to its entry"
        );
        assert_ne!(label.mnemonic_keyval(), gdk::Key::VoidSymbol);
        assert!(gtk::test_accessible_has_relation(
            &entry,
            AccessibleRelation::LabelledBy
        ));
        entry
    };
    (entry(0), [1, 2, 3, 4, 5].map(entry))
}

fn focused(dialog: &gtk::Window, entry: &gtk::Entry) -> bool {
    gtk::prelude::RootExt::focus(dialog).is_some_and(|focus| focus.is_ancestor(entry))
}

/// The error line of the custom tag dialog, if it shows.
fn error(dialog: &gtk::Window) -> Option<String> {
    let content = dialog.child().and_downcast::<gtk::Grid>().unwrap();
    let message = content.child_at(0, 7).and_downcast::<gtk::Label>().unwrap();
    message.is_visible().then(|| message.text().into())
}

fn press(dialog: &gtk::Window, key: gdk::Key) {
    let controller = dialog
        .observe_controllers()
        .into_iter()
        .filter_map(Result::ok)
        .find_map(|controller| controller.downcast::<gtk::EventControllerKey>().ok())
        .unwrap();
    let _: bool =
        controller.emit_by_name("key-pressed", &[&key, &0u32, &gdk::ModifierType::empty()]);
}

/// The field of the first custom tag, which follows the fixed columns.
const CUSTOM: FieldId = FieldId(COLUMNS.len());

fn value(canvas: &Canvas, record: u32) -> String {
    canvas.read_grid(|grid| {
        grid.value(CellId {
            record: RecordId(record),
            field: CUSTOM,
        })
        .into_owned()
    })
}

/// Define a tag in the library's **Manage Columns** dialog and see the indexed values appear.
fn define(library: &Library) {
    let columns = manage_columns_dialog(&library.canvas);
    let list = column_list(&columns);
    let find = |label| button(columns.upcast_ref(), label).unwrap();
    let (add, edit, remove) = (
        find("_Add Custom Tag…"),
        find("_Edit Custom Tag…"),
        find("_Remove Custom Tag…"),
    );
    assert!(add.is_sensitive() && add.uses_underline() && add.tooltip_text().is_some());
    assert!(!edit.is_sensitive() && !remove.is_sensitive());

    // Escape leaves without a tag.
    add.emit_clicked();
    let dialog = window("Add Custom Tag");
    press(&dialog, gdk::Key::Escape);
    wait_for(|| !dialog.is_visible());
    assert_eq!(library.canvas.read_grid(Grid::fields), COLUMNS.len());

    add.emit_clicked();
    let dialog = window("Add Custom Tag");
    let (name, keys) = entries(&dialog);
    wait_for(|| focused(&dialog, &name));
    let texts = || keys.each_ref().map(|key| key.text().to_string());
    name.set_text("Occasion");
    assert_eq!(
        texts(),
        [
            "TXXX:Occasion",
            "OCCASION",
            "Occasion",
            "----:com.apple.iTunes:Occasion",
            ""
        ]
    );
    // A key the user wrote stays when the name changes. The others still follow.
    keys[1].set_text("ARTIST");
    name.set_text("Title");
    assert_eq!(texts()[..2], ["TXXX:Title", "ARTIST"]);

    // Enter saves, a moment later as the button shows the press. A refused definition stays,
    // with the reason and the focus on its part.
    WidgetExt::activate_default(&name);
    wait_for(|| error(&dialog).is_some());
    assert_eq!(
        error(&dialog).as_deref(),
        Some("Name: Another tag is already named Title.")
    );
    assert!(name.has_css_class("error") && focused(&dialog, &name));
    assert!(gtk::test_accessible_has_state(
        &name,
        AccessibleState::Invalid
    ));
    name.set_text("Occasion");
    assert_eq!(error(&dialog), None, "a correction clears the reason");
    WidgetExt::activate_default(&name);
    wait_for(|| error(&dialog).is_some());
    assert_eq!(
        error(&dialog).as_deref(),
        Some("Vorbis comment (FLAC, Ogg, Opus): ARTIST already stores Artist.")
    );
    assert!(focused(&dialog, &keys[1]) && !name.has_css_class("error"));
    assert_eq!(library.canvas.read_grid(Grid::fields), COLUMNS.len());

    error_marks(&dialog, &name, &keys);

    keys[1].set_text("occasion");
    keys[3].set_text("");
    WidgetExt::activate_default(&name);
    wait_for(|| !dialog.is_visible());
    library.canvas.read_grid(|grid| {
        assert_eq!(grid.fields(), COLUMNS.len() + 1);
        assert_eq!(grid.title(CUSTOM), "Occasion");
        assert_eq!(grid.field(grid.columns() - 1), CUSTOM, "shown, at the end");
        assert!(grid.selects_rows());
    });
    // The index already held the values. No file is read for them.
    assert_eq!(
        [0, 1, 2].map(|record| value(&library.canvas, record)),
        ["Party", "Dinner", ""]
    );
    assert!(library.state.borrow().pending.is_empty());

    // The dialog lists the new column and selects it, which enables its commands.
    let selected = list.selected_row().expect("the new column is selected");
    assert_eq!(usize::try_from(selected.index()).unwrap(), COLUMNS.len());
    assert!(edit.is_sensitive() && remove.is_sensitive());
    list.select_row(list.row_at_index(0).as_ref());
    assert!(!edit.is_sensitive() && !remove.is_sensitive());
    columns.close();
}

/// How the custom tag dialog marks the entry an error is about. Starts with the Vorbis key
/// refused and ends with the keys of the name and no error.
fn error_marks(dialog: &gtk::Window, name: &gtk::Entry, keys: &[gtk::Entry; 5]) {
    // A new error takes the mark from the entry of the one before.
    let invalid = |entry: &gtk::Entry| {
        let marked = entry.has_css_class("error");
        let state = gtk::test_accessible_has_state(entry, AccessibleState::Invalid);
        assert_eq!(marked, state);
        marked
    };
    assert!(invalid(&keys[1]));
    name.set_text("Title");
    assert!(invalid(&keys[1]), "its own error stands until it changes");
    WidgetExt::activate_default(name);
    wait_for(|| invalid(name));
    assert!(!invalid(&keys[1]) && focused(dialog, name));
    name.set_text("Occasion");
    assert_eq!(error(dialog), None);

    // Without any key the first one is marked, and a key in any entry answers the error.
    let filled = keys.each_ref().map(EditableExt::text);
    for key in keys {
        key.set_text("");
    }
    WidgetExt::activate_default(name);
    wait_for(|| error(dialog).is_some());
    assert_eq!(
        error(dialog).as_deref(),
        Some("Enter at least one location to store the tag in.")
    );
    assert!(invalid(&keys[0]) && focused(dialog, &keys[0]));
    keys[1].set_text("occasion");
    assert_eq!(error(dialog), None);
    assert!(!invalid(&keys[0]));
    assert!(!gtk::test_accessible_has_relation(
        &keys[0],
        AccessibleRelation::ErrorMessage
    ));
    keys[0].set_text(&filled[0]);
    keys[2].set_text(&filled[2]);
}

/// Open **Edit Custom Tag** for the first custom tag from the **Manage Columns** dialog of a
/// canvas. Returns both dialogs.
fn edit_dialog(canvas: &Canvas) -> (gtk::Window, gtk::Window) {
    let columns = manage_columns_dialog(canvas);
    let list = column_list(&columns);
    list.select_row(
        list.row_at_index(i32::try_from(COLUMNS.len()).unwrap())
            .as_ref(),
    );
    button(columns.upcast_ref(), "_Edit Custom Tag…")
        .unwrap()
        .emit_clicked();
    (columns, window("Edit Custom Tag"))
}

/// Change a key of the tag in the tag editor while no edit is pending, and see that an
/// undone edit does not come back under it.
fn change_key(canvas: &Canvas) {
    let cell = CellId {
        record: RecordId(1),
        field: CUSTOM,
    };
    canvas.with_grid(|grid| {
        assert!(grid.edit(cell, "Undone"));
        assert_eq!(grid.undo(), 1);
        assert_eq!(grid.pending_edits(), 0);
    });
    let (columns, dialog) = edit_dialog(canvas);
    let (_, keys) = entries(&dialog);
    assert_eq!(keys[2].text(), "Occasion");
    keys[2].set_text("Event");
    button(dialog.upcast_ref(), "_Save").unwrap().emit_clicked();
    wait_for(|| !dialog.is_visible());
    columns.close();
    // The values under the new key are other values, so the tag's history is gone.
    canvas.with_grid(|grid| {
        assert_eq!(grid.redo(), 0, "the undone edit cannot be redone onto them");
        assert_eq!(grid.value(cell), "Dinner");
    });
}

/// Try to change or clear a key of the tag while the first file has the edit `Wedding`
/// pending in it. The edit was made for the keys the tag has, so each change is refused, also
/// a key of another kind of file and with a new name.
fn refused_key_changes(canvas: &Canvas, music: &Path) {
    for (key, text, new_name) in [
        (1, "OTHER", "Occasion"),
        (1, "", "Occasion"),
        (2, "Occasion", "Event"),
    ] {
        let (columns, dialog) = edit_dialog(canvas);
        let (name, keys) = entries(&dialog);
        keys[key].set_text(text);
        name.set_text(new_name);
        button(dialog.upcast_ref(), "_Save").unwrap().emit_clicked();
        wait_for(|| error(&dialog).is_some());
        assert_eq!(
            error(&dialog).as_deref(),
            Some(
                "Occasion has unsaved edits, which were made for its current keys. Save or \
                 discard them in the tag editor before changing a key."
            )
        );
        assert!(dialog.is_visible());
        assert!(!keys.iter().any(|key| key.has_css_class("error")));
        keys[key].set_text("again");
        assert_eq!(error(&dialog), None, "a change to a key hides the reason");
        press(&dialog, gdk::Key::Escape);
        wait_for(|| !dialog.is_visible());
        columns.close();
        assert_eq!(
            canvas.read_grid(|grid| grid.title(CUSTOM).into_owned()),
            "Occasion"
        );
        assert_eq!(value(canvas, 0), "Wedding");
        assert_eq!(canvas.pending_edits(), 1);
        assert_eq!(occasion(&music.join("a.flac")), ["Party"]);
    }
}

/// Change values in the tag editor, rename the tag there and save.
fn edit_and_rename(library: &Library, music: &Path) {
    activate(library, "edit-tags");
    let (editor, view) = editor_dialog("Edit Tags of 2 Files");
    wait_for(|| view.status.text() == "2 files");
    let canvas = &view.canvas;
    let cell = |record| CellId {
        record: RecordId(record),
        field: CUSTOM,
    };
    canvas.with_grid(|grid| {
        assert_eq!(grid.title(CUSTOM), "Occasion");
        assert_eq!(grid.value(cell(0)), "Party");
        assert!(grid.editable(cell(0)) && grid.editable(cell(1)));
    });
    change_key(canvas);

    // Type a value and leave it in the cell's editor.
    let cursor = canvas.with_grid(|grid| {
        let position = grid.position(cell(0)).unwrap();
        grid.select(position, slop_media_organizer::grid::Select::Replace);
        position
    });
    canvas.activate_action("grid.edit", None).unwrap();
    canvas.editor().expect("an open editor").set_text("Wedding");
    assert_eq!(canvas.pending_edits(), 0, "not committed yet");
    // The text counts as an edit of the tag, as new columns would commit it.
    let tags = &library.custom_tags;
    let mut draft = tags.current().get(CustomId(1)).unwrap().draft();
    draft.locations[1] = "OTHER".into();
    assert!(matches!(
        tags.update(CustomId(1), &draft),
        Err(Refused::PendingEdits(_))
    ));
    assert_eq!(canvas.pending_edits(), 1);

    refused_key_changes(canvas, music);

    let (columns, dialog) = edit_dialog(canvas);
    let list = column_list(&columns);
    let (name, keys) = entries(&dialog);
    assert_eq!(name.text(), "Occasion");
    assert_eq!(keys[1].text(), "OCCASION", "stored in upper case");
    assert_eq!(keys[2].text(), "Event", "the refused changes left the keys");
    assert_eq!(keys[3].text(), "");
    name.set_text("Event");
    assert_eq!(keys[0].text(), "TXXX:Occasion", "a rename leaves the keys");
    button(dialog.upcast_ref(), "_Save").unwrap().emit_clicked();
    wait_for(|| !dialog.is_visible());
    let row = list.selected_row().expect("the renamed column is selected");
    assert_eq!(usize::try_from(row.index()).unwrap(), COLUMNS.len());
    columns.close();

    // Both windows follow, and the editor keeps its edit and its cell selection.
    for canvas in [canvas, &library.canvas] {
        assert_eq!(
            canvas.read_grid(|grid| grid.title(CUSTOM).into_owned()),
            "Event"
        );
    }
    canvas.read_grid(|grid| {
        assert_eq!(grid.value(cell(0)), "Wedding");
        assert_eq!(grid.cursor(), Some(cursor));
        assert!(!grid.selects_rows());
    });
    assert_eq!(canvas.pending_edits(), 1);

    // An M4A file has no key for the tag, so its cell would be read-only. The MP3 file's
    // value goes through the writer that keeps the other frames.
    canvas.with_grid(|grid| assert!(grid.edit(cell(1), "Dinner")));
    editor.activate_action("batch.save", None).unwrap();
    wait_for(|| !editor.is_visible());
    assert_eq!(occasion(&music.join("a.flac")), ["Wedding"]);
    wait_for(|| value(&library.canvas, 0) == "Wedding");
}

/// Remove the tag in the library. Cancel keeps it.
fn remove(library: &Library) {
    let columns = manage_columns_dialog(&library.canvas);
    let list = column_list(&columns);
    let custom_row = i32::try_from(COLUMNS.len()).unwrap();
    let remove = button(columns.upcast_ref(), "_Remove Custom Tag…").unwrap();
    for (answer, fields) in [("Cancel", COLUMNS.len() + 1), ("Remove", COLUMNS.len())] {
        list.select_row(list.row_at_index(custom_row).as_ref());
        remove.emit_clicked();
        respond(answer);
        wait_for(|| library.canvas.read_grid(Grid::fields) == fields);
    }
    wait_for(|| list.row_at_index(custom_row).is_none());
    let selected = list.selected_row().expect("the row before is selected");
    assert_eq!(selected.index(), custom_row - 1);
    assert!(!remove.is_sensitive());
    columns.close();
}
