//! Custom tags through the windows: define one in the library, edit its values and rename it
//! in the tag editor, and remove it.

use std::{fs, path::Path};

use gtk::{gdk, prelude::*};
use slop_media_organizer::{
    folder::{COLUMNS, Column},
    grid::{CellId, FieldId, Grid, RecordId},
    library::Store,
    tags::{self, Custom, CustomId, CustomTag, Field, Fields, Location},
};

use super::{
    Canvas, Library, Paths, activate, build, button, column, editor_dialog, enabled, field, names,
    paths, respond, row, selected, settled, tag_dialog::TagDialog, text, wait_for,
};
use crate::ui::{
    canvas::{column_list, input, manage_columns_dialog},
    custom_tags::Refused,
};

/// The definition the files were written with, as by another program.
fn written() -> Custom {
    [CustomTag {
        id: CustomId(1),
        name: "Written".into(),
        keys: [
            vec!["TXXX:Occasion".into()],
            vec!["OCCASION".into()],
            Vec::new(),
            Vec::new(),
            Vec::new(),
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
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for(|| settled(&library, 3, 0));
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
    changed_elsewhere(&library, &paths);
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
    wait_for(|| settled(&library, 3, 0));
    library.canvas.read_grid(|grid| {
        assert_eq!(grid.title(grid.field(0)), "Title");
        assert_eq!(grid.fields(), COLUMNS.len());
    });
    window.close();
    wait_for(|| !window.is_visible());
}

/// Choose other keys for a standard tag and see every view show what files have there: the list,
/// the rows of the navigation tree, a search, the playlist, the player and the editor.
pub(super) fn chosen_keys(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let performer = Field::Custom(CustomId(1));
    let mut written = Custom::default();
    let mut tag = CustomTag::named(CustomId(1), "Performer");
    tag.keys[Location::Vorbis as usize] = vec!["PERFORMER".into()];
    written.insert(tag);
    for (name, artist, other) in [("a.flac", "Björk", "Zoë"), ("b.flac", "Björk", "")] {
        let path = music.join(name);
        fs::copy(&fixture, &path).unwrap();
        let mut edit = Fields::from([(Field::Artist, vec![artist.to_owned()])]);
        if !other.is_empty() {
            edit.insert(performer, vec![other.to_owned()]);
        }
        tags::write(&path, &edit, &written).unwrap();
    }
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for(|| settled(&library, 2, 0));
    let artist = Column::Tag(Field::Artist);
    let artists = || ["a.flac", "b.flac"].map(|name| text(&library, name, artist));
    assert_eq!(artists(), ["Björk", "Björk"]);

    input::click_row(&library.canvas, row(&library, "a.flac"));
    library.add_to_playlist(false);
    input::double_click_row(&library.canvas, row(&library, "a.flac"));
    let playing = || library.player.text.text().contains("Zoë");
    let listed = || {
        library.player.playlist.canvas.read_grid(|grid| {
            let value = grid.value(CellId {
                record: RecordId(0),
                field: field(artist),
            });
            value.into_owned()
        })
    };
    assert!(!playing() && listed() == "Björk");
    let navigation = &library.navigation;
    navigation.expand_below(&["Artist"], true);
    wait_for(|| !navigation.below(&["Artist"]).is_empty());
    let others = |group| navigation.is_expandable(&["Artist", group]);
    wait_for(|| others("B"));
    assert!(!others("Z"));
    navigation.choose_below(&["Artist", "B"]);
    wait_for(|| library.summary.text() == "B · 1 of 2 files selected");

    let mut chosen = Custom::default();
    let keys = vec!["PERFORMER".to_owned(), "ARTIST".to_owned()];
    chosen.choose(Field::Artist, Location::Vorbis, Some(keys));
    library.custom_tags.replace(&chosen).unwrap();
    assert_eq!(library.summary.text(), "B · 1 file");
    assert_eq!(names(&library), ["b.flac"]);
    assert!(others("B") && others("Z"));
    assert!(playing() && listed() == "Zoë");
    navigation.choose_below(&["Artist", "Z"]);
    wait_for(|| library.summary.text() == "Z · 1 file");
    navigation.choose_below(&["My Library"]);
    wait_for(|| library.summary.text() == "My Library · 2 files");
    assert_eq!(artists(), ["Zoë", "Björk"]);
    library.search.set_text("zoe");
    wait_for(|| library.summary.text() == "My Library · 1 of 2 files found");

    input::click_row(&library.canvas, row(&library, "a.flac"));
    wait_for(|| enabled(&library, "edit-tags"));
    assert_eq!(value_in_editor(&library, artist), "Zoë");

    // A search finds what the built-in keys have once those are back.
    library.custom_tags.replace(&Custom::default()).unwrap();
    assert_eq!(library.summary.text(), "My Library · 0 of 2 files found");
    library.search.set_text("");
    wait_for(|| library.summary.text() == "My Library · 2 files");
    assert_eq!(artists(), ["Björk", "Björk"]);
    assert!(!playing() && listed() == "Björk" && !others("Z"));
    activate(&library, "stop");
    window.close();
    wait_for(|| !window.is_visible());
}

/// What the tag editor shows of the selected file.
fn value_in_editor(library: &Library, column: Column) -> String {
    activate(library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 1 File");
    wait_for(|| view.status.text().is_empty());
    let cell = CellId {
        record: RecordId(0),
        field: field(column),
    };
    let value = view.canvas.read_grid(|grid| grid.value(cell).into_owned());
    dialog.close();
    wait_for(|| !dialog.is_visible());
    value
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
        find("_Edit Tag…"),
        find("_Remove Custom Tag…"),
    );
    assert!(add.is_sensitive() && add.uses_underline() && add.tooltip_text().is_some());
    assert!(!edit.is_sensitive() && !remove.is_sensitive());

    // Escape leaves without a tag.
    add.emit_clicked();
    TagDialog::opened("Add Custom Tag").escape();
    assert_eq!(library.canvas.read_grid(Grid::fields), COLUMNS.len());

    add.emit_clicked();
    let dialog = TagDialog::opened("Add Custom Tag");
    let name = dialog.name.as_ref().unwrap();
    wait_for(|| dialog.has_focus(name));
    assert_eq!(dialog.format(), Location::Vorbis, "as the selected file");
    let keys = || Location::ALL.map(|location| dialog.keys(location));
    name.set_text("Occasion");
    assert_eq!(
        keys().each_ref().map(|keys| keys.join(", ")),
        [
            "TXXX:Occasion",
            "OCCASION",
            "Occasion",
            "----:com.apple.iTunes:Occasion",
            ""
        ]
    );
    // Fields that the user changed stay when the name changes. The others still follow.
    dialog.set_keys(Location::Vorbis, &["occasion"]);
    name.set_text("Title");
    assert_eq!(dialog.keys(Location::Vorbis), ["OCCASION"]);
    assert_eq!(dialog.keys(Location::Id3), ["TXXX:Title"]);

    // Enter saves, a moment later as the button shows the press. A refused definition stays,
    // with the reason and the focus on its part.
    WidgetExt::activate_default(name);
    wait_for(|| dialog.error().is_some());
    let taken = "Another tag is already named Title.";
    assert_eq!(dialog.error().as_deref(), Some(taken));
    assert!(TagDialog::is_wrong(name) && dialog.has_focus(name));
    name.set_text("Occasion");
    assert_eq!(dialog.error(), None, "a correction clears the reason");
    refused_keys(&dialog);
    assert_eq!(library.canvas.read_grid(Grid::fields), COLUMNS.len());

    dialog.set_keys(Location::Mp4, &[]);
    WidgetExt::activate_default(name);
    wait_for(|| !dialog.window.is_visible());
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
    let title = i32::try_from(column(library, Column::Tag(Field::Title))).unwrap();
    list.select_row(list.row_at_index(title).as_ref());
    assert!(edit.is_sensitive() && !remove.is_sensitive());
    columns.close();
}

/// Fields that are refused as they are added, and a tag without any. Starts and ends with the
/// usual fields of **Occasion**.
fn refused_keys(dialog: &TagDialog) {
    dialog.choose_format(Location::Vorbis);
    for (key, reason) in [
        ("artist", "ARTIST already stores Artist."),
        ("Occasion", "OCCASION is in the list already."),
    ] {
        dialog.add(key);
        assert_eq!(dialog.error().as_deref(), Some(reason));
        assert_eq!(dialog.rows().len(), 1);
    }
    dialog.add("Occasion");
    assert!(TagDialog::is_wrong(&dialog.key) && dialog.has_focus(&dialog.key));
    // What was typed is meant to be added, so it is not passed over.
    assert_eq!(dialog.refused(), "OCCASION is in the list already.");
    dialog.key.set_text("");
    assert_eq!(dialog.error(), None);
    assert!(!TagDialog::is_wrong(&dialog.key));

    let usual = Location::ALL.map(|location| dialog.keys(location));
    for location in Location::ALL {
        dialog.set_keys(location, &[]);
    }
    let empty = "Add at least one field to store the tag in.";
    assert_eq!(dialog.refused(), empty);
    assert_eq!(dialog.format(), Location::Id3);
    assert!(TagDialog::is_wrong(&dialog.key));
    for (location, keys) in Location::ALL.into_iter().zip(&usual) {
        let keys: Vec<_> = keys.iter().map(String::as_str).collect();
        dialog.set_keys(location, &keys);
    }
    assert_eq!(dialog.error(), None);
}

/// Open **Edit Custom Tag** for the first custom tag from the **Manage Columns** dialog of a
/// canvas. Returns both dialogs.
fn edit_dialog(canvas: &Canvas) -> (gtk::Window, TagDialog) {
    let columns = manage_columns_dialog(canvas);
    let list = column_list(&columns);
    list.select_row(
        list.row_at_index(i32::try_from(COLUMNS.len()).unwrap())
            .as_ref(),
    );
    button(columns.upcast_ref(), "_Edit Tag…")
        .unwrap()
        .emit_clicked();
    (columns, TagDialog::opened("Edit Custom Tag"))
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
    assert_eq!(dialog.keys(Location::Ape), ["Occasion"]);
    dialog.set_keys(Location::Ape, &["Event"]);
    dialog.set_keys(Location::Vorbis, &["OCCASION", "Event"]);
    dialog.save();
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
    for (location, keys, new_name) in [
        (Location::Vorbis, &["OTHER"][..], "Occasion"),
        (Location::Vorbis, &[], "Occasion"),
        (Location::Vorbis, &["EVENT", "OCCASION"], "Occasion"),
        (Location::Ape, &["Occasion"], "Event"),
    ] {
        let (columns, dialog) = edit_dialog(canvas);
        dialog.set_keys(location, keys);
        dialog.name.as_ref().unwrap().set_text(new_name);
        assert_eq!(
            dialog.refused(),
            "Occasion has unsaved edits, which were made for its current fields. Save or discard \
             them in the tag editor before changing the fields."
        );
        assert!(!TagDialog::is_wrong(&dialog.key));
        dialog.key.set_text("again");
        assert_eq!(dialog.error(), None, "a change hides the reason");
        dialog.escape();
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
    wait_for(|| view.status.text().is_empty());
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
    let tags = &library.custom_tags;
    let tag = Field::Custom(CustomId(1));

    // Type a value and leave it in the cell's editor.
    let cursor = canvas.with_grid(|grid| {
        let position = grid.position(cell(0)).unwrap();
        grid.select(position, slop_media_organizer::grid::Select::Replace);
        position
    });
    canvas.activate_action("grid.edit", None).unwrap();
    canvas.editor().expect("an open editor").set_text("Wedding");
    let mut taken = tags.current();
    let key = vec!["ARTIST".to_owned()];
    taken.choose(tag, Location::Vorbis, Some(key));
    assert!(matches!(tags.replace(&taken), Err(Refused::Library(_))));
    assert_eq!(canvas.pending_edits(), 0, "not committed yet");
    // The text counts as an edit of the tag, as new columns would commit it.
    let mut other = tags.current();
    let key = vec!["OTHER".to_owned()];
    other.choose(tag, Location::Vorbis, Some(key));
    assert!(matches!(
        tags.replace(&other),
        Err(Refused::PendingEdits(_))
    ));
    assert_eq!(canvas.pending_edits(), 1);

    refused_key_changes(canvas, music);

    let (columns, dialog) = edit_dialog(canvas);
    let list = column_list(&columns);
    let name = dialog.name.as_ref().unwrap();
    assert_eq!(name.text(), "Occasion");
    let keys = ["TXXX:Occasion", "OCCASION, EVENT", "Event", "", ""];
    assert_eq!(
        Location::ALL.map(|location| dialog.keys(location).join(", ")),
        keys,
        "stored in upper case, and the refused changes left them"
    );
    name.set_text("Event");
    assert_eq!(
        Location::ALL.map(|location| dialog.keys(location).join(", ")),
        keys,
        "a rename leaves them"
    );
    dialog.save();
    let row = list.selected_row().expect("the renamed column is selected");
    assert_eq!(usize::try_from(row.index()).unwrap(), COLUMNS.len());
    columns.close();
    assert_eq!(
        tags.current().chosen(tag, Location::Vorbis).unwrap(),
        ["OCCASION", "EVENT"],
        "in their order"
    );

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

/// Edit the tag while another program instance adds one. Saving is refused, also when it is tried
/// again, and leaves what the other instance did. A dialog opened after that can change the tag.
fn changed_elsewhere(library: &Library, paths: &Paths) {
    let (columns, dialog) = edit_dialog(&library.canvas);
    let mut other = Store::open(&paths.database).unwrap();
    let from = other.custom_tags().unwrap();
    let mut to = from.clone();
    let id = other.next_custom_id().unwrap();
    to.insert(CustomTag::named(id, "Elsewhere"));
    other.set_custom_tags(&from, &to).unwrap();
    dialog.name.as_ref().unwrap().set_text("Stale");
    for _ in 0..2 {
        assert_eq!(
            dialog.refused(),
            "The tags have been changed elsewhere meanwhile. Open this window again before \
             changing them."
        );
        assert_eq!(other.custom_tags().unwrap(), to);
    }
    dialog.escape();
    columns.close();
    assert_eq!(library.custom_tags.current(), to);

    let (columns, dialog) = edit_dialog(&library.canvas);
    dialog.name.as_ref().unwrap().set_text("Again");
    dialog.save();
    columns.close();
    let stored = other.custom_tags().unwrap();
    let names: Vec<_> = stored.iter().map(|tag| tag.name.as_str()).collect();
    assert_eq!(names, ["Again", "Elsewhere"]);
    library.custom_tags.remove(id);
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
