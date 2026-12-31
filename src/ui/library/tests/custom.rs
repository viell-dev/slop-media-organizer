//! Custom tags through the windows: define one in the settings, edit its values in the tag editor,
//! rename it and remove it.

use std::{fs, path::Path};

use gtk::{gdk, prelude::*};
use media_organizer::{
    folder::{COLUMNS, Column},
    grid::{CellId, FieldId, Grid, RecordId},
    library::Store,
    tags::{self, Custom, CustomId, CustomTag, Field, Fields, Location, NativeKey},
};

use super::{
    At, Canvas, Library, activate, build, editor_dialog, enabled, field, names, paths, row,
    selected, tag_dialog::TagDialog, tag_settings::Tags, text, wait_for, wait_for_library,
};
use crate::ui::{
    canvas::{column_list, input, manage_columns_dialog},
    custom_tags::{CustomTags, Refused},
    press_key, widgets,
};

/// The definition the files were written with, as by another program.
fn written() -> Custom {
    [CustomTag {
        id: CustomId(1),
        name: "Written".into(),
        keys: vec![
            NativeKey::new(Location::Id3, "TXXX:Occasion"),
            NativeKey::new(Location::Vorbis, "OCCASION"),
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
    wait_for_library(&library, 3, 0);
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
    rename_with_its_column(&library);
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
        "[Layout]\norder=custom-1,title\nshown=custom-1,title\n\
         [Widths]\ncustom-1=90\ntitle=200\n",
    )
    .unwrap();
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 3, 0);
    library.canvas.read_grid(|grid| {
        assert_eq!(grid.title(grid.field(0)), "Title");
        assert_eq!(grid.fields(), list_fields(0));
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
    tag.keys = vec![NativeKey::new(Location::Vorbis, "SINGER")];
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
    wait_for_library(&library, 2, 0);
    let artist = Column::Tag(Field::Artist);
    let artists = || ["a.flac", "b.flac"].map(|name| text(&library, name, artist));
    assert_eq!(artists(), ["Björk", "Björk"]);

    input::click_row(&library.canvas, row(&library, "a.flac"));
    library.add_to_playlist(library.selected_songs(false), At::End);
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
    let keys = ["SINGER", "ARTIST"].map(|key| NativeKey::new(Location::Vorbis, key));
    chosen.choose(Field::Artist, Some(keys.into()));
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

    // A search finds what the default keys have once those are back.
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
    wait_for(|| view.frame.status.text().is_empty());
    let cell = CellId {
        record: RecordId(0),
        field: field(column),
    };
    let value = view.canvas.read_grid(|grid| grid.value(cell).into_owned());
    dialog.close();
    wait_for(|| !dialog.is_visible());
    value
}

/// The number of columns that a list with this many custom tags has. It has one computed column.
pub(super) fn list_fields(custom: usize) -> usize {
    COLUMNS.len() + custom + 1
}

/// The field of the first custom tag, which follows the fixed columns.
fn custom_field() -> FieldId {
    FieldId(COLUMNS.len())
}
const OCCASION: Field = Field::Custom(CustomId(1));

fn value(canvas: &Canvas, record: u32) -> String {
    canvas.read_grid(|grid| {
        grid.value(CellId {
            record: RecordId(record),
            field: custom_field(),
        })
        .into_owned()
    })
}

/// The library and the playlist, which have columns for the tags as long as they are open.
fn lists(library: &Library) -> [&Canvas; 2] {
    [&library.canvas, &library.player.playlist.canvas]
}

/// Define a tag in the settings and see its column with the indexed values appear.
fn define(library: &Library) {
    let tags = Tags::open(library);
    let add = tags.dialog.button("Add C_ustom Tag");
    assert!(add.is_sensitive() && add.uses_underline() && add.tooltip_text().is_some());

    // Escape leaves without a tag.
    add.emit_clicked();
    TagDialog::opened("Add Custom Tag").escape();
    assert_eq!(tags.changed(), [""; 0]);

    add.emit_clicked();
    let dialog = TagDialog::opened("Add Custom Tag");
    let name = dialog.name.as_ref().unwrap();
    wait_for(|| dialog.has_focus(name));
    assert_eq!(dialog.format(), None, "it shows all of the fields");
    assert_eq!(dialog.rows(), [""; 0], "they need a name");
    assert!(dialog.says("Type a name, and the tag gets its usual fields."));
    name.set_text("Occasion");
    // The sample is the selected file, and has no other kind of metadata.
    let usual = [
        "ID3v2 | TXXX:Occasion",
        "Vorbis comment | OCCASION | Party",
        "MP4 | ----:com.apple.iTunes:Occasion",
        "Windows Media | Occasion",
        "Matroska audio | OCCASION",
        "Matroska video | OCCASION",
        "APEv2 | Occasion",
    ];
    assert_eq!(dialog.rows(), usual);
    // The fields that the user changed stay when the name changes. The others still follow.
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

    dialog.set_keys(Location::Mp4, &[]);
    WidgetExt::activate_default(name);
    wait_for(|| !dialog.window.is_visible());
    // GTK 4.14 still looks for the parent when the last reference to a closed window goes.
    drop(dialog);
    assert_eq!(tags.changed(), ["Occasion | Custom tag"]);
    for canvas in lists(library) {
        let fields = canvas.read_grid(Grid::fields);
        assert_eq!(fields, list_fields(0), "it waits for Apply");
    }
    tags.dialog.finish();
    for canvas in lists(library) {
        canvas.read_grid(|grid| {
            assert_eq!(grid.fields(), list_fields(1));
            assert_eq!(grid.title(custom_field()), "Occasion");
            assert_eq!(
                grid.field(grid.columns() - 1),
                custom_field(),
                "shown, at the end"
            );
        });
    }
    // The index already held the values. No file is read for them.
    assert_eq!(
        [0, 1, 2].map(|record| value(&library.canvas, record)),
        ["Party", "Dinner", ""]
    );
    assert!(library.state.borrow().is_idle());
}

/// Fields that are refused as they are added, and a tag without any. Starts and ends with the
/// usual fields of **Occasion**.
fn refused_keys(dialog: &TagDialog) {
    for (key, reason) in [
        (
            "artist",
            "ARTIST already stores Artist. Choose Ignore for it in that tag first.",
        ),
        ("Occasion", "OCCASION is in the list already."),
    ] {
        dialog.add(Location::Vorbis, key);
        assert_eq!(dialog.error().as_deref(), Some(reason));
        assert_eq!(dialog.keys(Location::Vorbis).len(), 1);
    }
    dialog.add(Location::Vorbis, "Occasion");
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
    assert_eq!(dialog.rows().len(), 0);
    assert!(dialog.says("No field. Only the library keeps the values of this tag."));
    for (location, keys) in Location::ALL.into_iter().zip(&usual) {
        let keys: Vec<_> = keys.iter().map(String::as_str).collect();
        dialog.set_keys(location, &keys);
    }
    assert_eq!(dialog.error(), None);
}

/// The definitions with other keys for the first custom tag in a kind of metadata.
fn with_keys(tags: &CustomTags, location: Location, keys: &[&str]) -> Custom {
    let mut custom = tags.current();
    let others = custom.keys(OCCASION);
    let others = others.filter(|key| key.location != location).cloned();
    let keys = keys.iter().map(|key| NativeKey::new(location, *key));
    let mut keys: Vec<_> = others.chain(keys).collect();
    keys.sort_by_key(|key| key.location);
    custom.choose(OCCASION, Some(keys));
    custom
}

/// The same with another name for it.
fn renamed(custom: &Custom, name: &str) -> Custom {
    let mut custom = custom.clone();
    let tag = custom.get(CustomId(1)).unwrap();
    custom.insert(CustomTag {
        name: name.into(),
        ..tag.clone()
    });
    custom
}

/// Change a key of the tag while no edit is pending, and see that an undone edit does not come back
/// under it.
fn change_key(tags: &CustomTags, canvas: &Canvas) {
    let cell = CellId {
        record: RecordId(1),
        field: custom_field(),
    };
    canvas.with_grid(|grid| {
        assert!(grid.edit(cell, "Undone"));
        assert_eq!(grid.undo(), 1);
        assert_eq!(grid.pending_edits(), 0);
    });
    for (location, keys) in [
        (Location::Ape, &["Event"][..]),
        (Location::Vorbis, &["OCCASION", "Event"]),
    ] {
        tags.replace(&with_keys(tags, location, keys)).unwrap();
    }
    // The values under the new key are other values, so the tag's history is gone.
    canvas.with_grid(|grid| {
        assert_eq!(grid.redo(), 0, "the undone edit cannot be redone onto them");
        assert_eq!(grid.value(cell), "Dinner");
    });
}

/// Try to change or clear a key of the tag while the first file has the edit `Wedding`
/// pending in it. The edit was made for the keys the tag has, so each change is refused, also
/// a key of another kind of file and with a new name.
fn refused_key_changes(tags: &CustomTags, canvas: &Canvas, music: &Path) {
    for (location, keys, new_name) in [
        (Location::Vorbis, &["OTHER"][..], "Occasion"),
        (Location::Vorbis, &[], "Occasion"),
        (Location::Vorbis, &["EVENT", "OCCASION"], "Occasion"),
        (Location::Ape, &["Occasion"], "Event"),
    ] {
        let custom = renamed(&with_keys(tags, location, keys), new_name);
        assert_eq!(
            tags.replace(&custom).unwrap_err().to_string(),
            "Occasion has unsaved edits, which were made for its current fields. Save or discard \
             them in the tag editor before changing the fields."
        );
        assert_eq!(
            canvas.read_grid(|grid| grid.title(custom_field()).into_owned()),
            "Occasion"
        );
        assert_eq!(value(canvas, 0), "Wedding");
        assert_eq!(canvas.pending_edits(), 1);
        assert_eq!(occasion(&music.join("a.flac")), ["Party"]);
    }
}

/// Change values in the tag editor and save. Another program instance can change the tag meanwhile,
/// which this one does with its settings only once the editor is closed.
fn edit_and_rename(library: &Library, music: &Path) {
    activate(library, "edit-tags");
    let (editor, view) = editor_dialog("Edit Tags of 2 Files");
    wait_for(|| view.frame.status.text().is_empty());
    let canvas = &view.canvas;
    let cell = |record| CellId {
        record: RecordId(record),
        field: custom_field(),
    };
    canvas.with_grid(|grid| {
        assert_eq!(grid.title(custom_field()), "Occasion");
        assert_eq!(
            grid.field(grid.columns() - 1),
            custom_field(),
            "shown here too"
        );
        assert_eq!(grid.value(cell(0)), "Party");
        assert!(grid.editable(cell(0)) && grid.editable(cell(1)));
    });
    let tags = &library.custom_tags;
    change_key(tags, canvas);

    // Type a value and leave it in the cell's editor.
    let cursor = canvas.with_grid(|grid| {
        let position = grid.position(cell(0)).unwrap();
        grid.select(position, media_organizer::grid::Select::Replace);
        position
    });
    canvas.activate_action("grid.edit", None).unwrap();
    canvas.editor().expect("an open editor").set_text("Wedding");
    let invalid = with_keys(tags, Location::Vorbis, &["A=B"]);
    assert!(matches!(tags.replace(&invalid), Err(Refused::Library(_))));
    assert_eq!(canvas.pending_edits(), 0, "not committed yet");
    // The text counts as an edit of the tag, as new columns would commit it.
    let other = with_keys(tags, Location::Vorbis, &["OTHER"]);
    assert!(matches!(
        tags.replace(&other),
        Err(Refused::PendingEdits(_))
    ));
    assert_eq!(canvas.pending_edits(), 1);

    refused_key_changes(tags, canvas, music);
    tags.replace(&renamed(&tags.current(), "Event")).unwrap();
    let custom = tags.current();
    let keys = custom.keys(OCCASION);
    let keys = keys.filter(|key| key.location == Location::Vorbis);
    let keys: Vec<_> = keys.map(|key| key.name.as_str()).collect();
    assert_eq!(
        keys,
        ["OCCASION", "EVENT"],
        "stored in upper case and in their order, and a rename leaves them"
    );

    // Both windows follow, and the editor keeps its edit and its cell selection.
    for canvas in [canvas, &library.canvas] {
        assert_eq!(
            canvas.read_grid(|grid| grid.title(custom_field()).into_owned()),
            "Event"
        );
    }
    canvas.read_grid(|grid| {
        assert_eq!(grid.value(cell(0)), "Wedding");
        assert_eq!(grid.cursor(), Some(cursor));
        assert!(!grid.selects_rows());
    });
    assert_eq!(canvas.pending_edits(), 1);

    // The value of the MP3 file goes through the writer that keeps the other frames.
    canvas.with_grid(|grid| assert!(grid.edit(cell(1), "Dinner")));
    editor.activate_action("batch.save", None).unwrap();
    wait_for(|| !editor.is_visible());
    assert_eq!(occasion(&music.join("a.flac")), ["Wedding"]);
    wait_for(|| value(&library.canvas, 0) == "Wedding");
}

/// Move and hide the column of the tag, and change the tag in the settings. The column stays as it
/// is.
fn rename_with_its_column(library: &Library) {
    let canvas = &library.canvas;
    let columns = manage_columns_dialog(canvas);
    let list = column_list(&columns);
    let custom_row = (0..=i32::try_from(COLUMNS.len()).unwrap())
        .find(|&i| widgets::<gtk::Label>(&list.row_at_index(i).unwrap())[0].text() == "Event")
        .unwrap();
    list.unselect_all();
    list.select_row(list.row_at_index(custom_row).as_ref());
    for _ in 0..custom_row {
        let moved = press_key(&columns, gdk::Key::Up, gdk::ModifierType::ALT_MASK);
        assert!(moved);
    }
    let row = list.row_at_index(0).unwrap();
    assert_eq!(widgets::<gtk::Label>(&row)[0].text(), "Event");
    let check = widgets::<gtk::CheckButton>(&row).remove(0);
    check.set_active(false);
    columns.close();
    let first = || canvas.read_grid(|grid| grid.column_layout().next().unwrap());
    assert_eq!(first(), (custom_field(), false));

    for (name, shown) in [("Again", false), ("Occasion", true)] {
        canvas.with_grid(|grid| grid.set_column_visible(custom_field(), shown));
        let tags = Tags::open(library);
        let before = canvas.read_grid(|grid| grid.title(custom_field()).into_owned());
        let dialog = tags.edit(&before, "Edit Custom Tag");
        dialog.name.as_ref().unwrap().set_text(name);
        dialog.set_keys(Location::Vorbis, &["OCCASION"]);
        dialog.save();
        // An open list of the columns follows.
        let columns = manage_columns_dialog(canvas);
        let first_row = || {
            let row = column_list(&columns).row_at_index(0).unwrap();
            widgets::<gtk::Label>(&row)[0].text()
        };
        assert_eq!(first_row(), before);
        tags.dialog.finish();
        assert_eq!(first_row(), name);
        columns.close();
        assert_eq!(first(), (custom_field(), shown));
        assert_eq!(
            canvas.read_grid(|grid| grid.title(custom_field()).into_owned()),
            name
        );
    }
}

/// Remove the tag in the settings. Its columns go once that is applied.
fn remove(library: &Library) {
    let tags = Tags::open(library);
    tags.remove("Occasion");
    assert_eq!(tags.changed(), [""; 0]);
    for canvas in lists(library) {
        assert_eq!(canvas.read_grid(Grid::fields), list_fields(1));
    }
    tags.dialog.finish();
    for canvas in lists(library) {
        assert_eq!(canvas.read_grid(Grid::fields), list_fields(0));
    }
}
