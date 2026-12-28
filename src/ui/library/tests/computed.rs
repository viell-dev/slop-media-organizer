//! Columns that are made of several tags, in the files and the playlist.

use std::{fs, path::Path};

use gtk::prelude::*;
use media_organizer::{
    grid::{Grid, Position},
    tags::{self, Custom, Field, Fields},
};

use super::{
    Canvas, Library, activate, build, enabled, input, paths, renaming::add_tag,
    tag_settings::open_editor, wait_for_library,
};
use crate::ui::{
    canvas::{assert_label, choose_preset, column_list, manage_columns_dialog},
    check_list, opened,
    testing::{button, respond},
    wait_for, widgets,
};

/// The titles of the columns that a list shows.
fn columns(canvas: &Canvas) -> Vec<String> {
    canvas.read_grid(|grid| {
        let columns = (0..grid.columns()).map(|column| grid.title(grid.field(column)).into_owned());
        columns.collect()
    })
}

/// The texts of a column from the first row on.
fn texts(canvas: &Canvas, title: &str) -> Vec<String> {
    let column = columns(canvas).iter().position(|other| other == title);
    let column = column.unwrap();
    canvas.read_grid(|grid| {
        let rows = (0..grid.rows()).map(|row| grid.shown(Position { row, column }).into_owned());
        rows.collect()
    })
}

/// The rows of **Manage Columns** with their texts.
fn rows(dialog: &gtk::Window) -> Vec<(gtk::ListBoxRow, String)> {
    let rows = widgets::<gtk::ListBoxRow>(&column_list(dialog)).into_iter();
    rows.map(|row| {
        let text = check_list::label_of(&row).unwrap().text().into();
        (row, text)
    })
    .collect()
}

fn row(dialog: &gtk::Window, text: &str) -> gtk::ListBoxRow {
    let mut rows = rows(dialog).into_iter();
    rows.find(|(_, other)| other == text).unwrap().0
}

/// Only select one row.
fn select(dialog: &gtk::Window, text: &str) {
    let list = column_list(dialog);
    list.unselect_all();
    list.select_row(Some(&row(dialog, text)));
}

fn selected(dialog: &gtk::Window) -> Vec<String> {
    let rows = rows(dialog).into_iter();
    let selected = rows.filter(|(row, _)| row.is_selected());
    selected.map(|(_, text)| text).collect()
}

fn is_offered(window: &gtk::Window, label: &str) -> bool {
    button(window.upcast_ref(), label).unwrap().is_sensitive()
}

fn press(window: &gtk::Window, label: &str) {
    let button = button(window.upcast_ref(), label).unwrap();
    assert!(button.is_sensitive(), "{label}");
    button.emit_clicked();
}

/// The parts of a column as its window shows them.
fn parts(window: &gtk::Window) -> Vec<gtk::ToggleButton> {
    let mut parts = widgets::<gtk::ToggleButton>(window);
    parts.retain(|part| part.has_css_class("name-part"));
    parts
}

/// The second column of the preview, with its heading.
fn preview(window: &gtk::Window) -> (String, Vec<String>) {
    let list = widgets::<gtk::ColumnView>(window).remove(0);
    let column = list.columns().item(1).unwrap();
    let title = column.downcast::<gtk::ColumnViewColumn>().unwrap().title();
    let labels = widgets::<gtk::Label>(&list).into_iter();
    // The headings come first.
    let labels = labels.skip(2).filter(WidgetExt::is_mapped);
    let texts: Vec<String> = labels.map(|label| label.text().into()).collect();
    let texts = texts.chunks(2).map(|cells| cells[1].clone());
    (title.unwrap().into(), texts.collect())
}

fn sorting(canvas: &Canvas) -> usize {
    canvas.read_grid(|grid| grid.sorting().len())
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    for (name, title, subtitle, version) in [
        ("a.flac", "Slow Tide", "Reprise", ""),
        ("b.flac", "Glass Harbor", "", ""),
        ("c.flac", "Paper Lanterns", "Second Take", "Live"),
    ] {
        let path = music.join(name);
        fs::copy(&fixture, &path).unwrap();
        let fields = [
            (Field::Title, title),
            (Field::Subtitle, subtitle),
            (Field::Version, version),
        ];
        let fields = fields.into_iter().filter(|(_, value)| !value.is_empty());
        let fields: Fields = fields
            .map(|(field, value)| (field, vec![value.to_owned()]))
            .collect();
        tags::write(&path, &fields, &Custom::default()).unwrap();
    }
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music.clone()));
    window.present();
    wait_for_library(&library, 3, 0);
    show_the_one_of_the_app(&library);
    change_it(&library);
    make_another(&library);
    keep_them_apart_from_the_editor(&library);
    window.close();
    wait_for(|| !window.is_visible());

    // Both are there the next time, where they were.
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, 3, 0);
    let shown = columns(&library.canvas);
    let ends = [shown.first(), shown.last()].map(|title| title.unwrap().as_str());
    assert_eq!(ends, ["Full title", "Name"]);
    delete_both(&library);
    window.close();
    wait_for(|| !window.is_visible());
}

/// It is hidden at first, and shows the tags that a file has.
fn show_the_one_of_the_app(library: &Library) {
    let canvas = &library.canvas;
    let dialog = manage_columns_dialog(canvas);
    assert!(!is_offered(&dialog, "Edit…") && !is_offered(&dialog, "Delete…"));
    let last = rows(&dialog).pop().unwrap();
    assert_eq!(last.1, "Full title ƒ");
    let label = check_list::label_of(&last.0).unwrap();
    assert_label(&label, "Full title, computed");
    let check = check_list::check_of(&last.0).unwrap();
    assert!(!check.is_active());
    check.set_active(true);
    dialog.close();
    let full = [
        "Slow Tide - Reprise",
        "Glass Harbor",
        "Paper Lanterns - Second Take (Live)",
    ];
    assert_eq!(texts(canvas, "Full title"), full);

    // Its heading says what it is, and it can be sorted by.
    wait_for(|| canvas.width() > 0);
    // The columns that are hidden are behind it then.
    canvas.with_grid(|grid| {
        let mut layout: Vec<_> = grid.column_layout().collect();
        layout.rotate_right(1);
        grid.set_column_layout(layout);
        grid.sort_by_column(0, false);
    });
    let full_title = 0;
    assert_eq!(texts(canvas, "Full title"), [full[1], full[2], full[0]]);
    let tip = input::heading_tip(canvas, full_title).unwrap();
    assert_eq!(tip, "Full title ƒ ▲\n{Title} - {Subtitle} ({Version})");
    assert_eq!(
        input::spoken(canvas, 0, full_title),
        "Full title, computed, row 1, Glass Harbor"
    );

    // Other rows than those that are sorted by it stay in order.
    let title = columns(canvas).iter().position(|other| other == "Title");
    let title = title.unwrap();
    canvas.with_grid(|grid| grid.sort_by_column(title, false));
    let dialog = manage_columns_dialog(canvas);
    select(&dialog, "Full title ƒ");
    press(&dialog, "Edit…");
    let window = opened("Edit Column");
    press(&window, "Save");
    wait_for(|| !window.is_visible());
    dialog.close();
    let sort = canvas.read_grid(|grid| grid.sort(title)).unwrap();
    assert!(!sort.stale);
    canvas.with_grid(|grid| grid.sort_by_column(full_title, false));
}

/// The window shows what the column is going to have, and the list is sorted by that at once.
fn change_it(library: &Library) {
    let canvas = &library.canvas;
    let dialog = manage_columns_dialog(canvas);
    select(&dialog, "Full title ƒ");
    press(&dialog, "Edit…");
    let window = opened("Edit Column");
    let texts_of = |parts: &[gtk::ToggleButton]| {
        let texts = parts.iter().map(|part| part.label().unwrap().to_string());
        texts.collect::<Vec<_>>()
    };
    assert_eq!(
        texts_of(&parts(&window)),
        ["{Title}", "␣- {Subtitle}", "␣({Version})"]
    );
    let sorted = |subtitles: [&str; 3]| ("Full title".to_owned(), subtitles.map(str::to_owned));
    let shows = |expected: [&str; 3]| {
        let expected = sorted(expected);
        wait_for(|| preview(&window) == (expected.0.clone(), expected.1.to_vec()));
    };
    shows([
        "Glass Harbor",
        "Paper Lanterns - Second Take (Live)",
        "Slow Tide - Reprise",
    ]);
    parts(&window)[0].set_active(true);
    press(&window, "Remove");
    assert_eq!(texts_of(&parts(&window)), ["␣- {Subtitle}", "␣({Version})"]);
    shows(["", "- Second Take (Live)", "- Reprise"]);
    assert_eq!(texts(canvas, "Full title")[0], "Glass Harbor", "not saved");
    press(&window, "Save");
    wait_for(|| !window.is_visible());
    assert_eq!(selected(&dialog), ["Full title ƒ"], "it can be moved now");
    assert_eq!(
        texts(canvas, "Full title"),
        ["", "- Reprise", "- Second Take (Live)"],
        "sorted by what it has now"
    );
    dialog.close();
}

/// A new column is after those that the list shows. The playlist only offers it.
fn make_another(library: &Library) {
    let canvas = &library.canvas;
    let playlist = &library.player.playlist.canvas;
    let before = columns(playlist);
    let names = ["Glass Harbor", "Slow Tide", "Paper Lanterns"];
    let dialog = manage_columns_dialog(canvas);
    press(&dialog, "New Column…");
    let window = opened("New Column");
    let name = widgets::<gtk::Entry>(&window).remove(0);
    assert_eq!(preview(&window).0, "New column");
    name.set_text("full title");
    let part = add_tag(&window, "title", "Title");
    press(&part, "OK");
    wait_for(|| !part.is_visible());
    assert!(!is_offered(&window, "Save"), "the name is taken");
    name.set_text("Name");
    assert_eq!(preview(&window).0, "Name");
    wait_for(|| preview(&window).1 == names);
    press(&window, "Save");
    wait_for(|| !window.is_visible());
    assert_eq!(selected(&dialog), ["Name ƒ"]);
    let place = rows(&dialog).iter().position(|(_, text)| text == "Name ƒ");
    let place = place.unwrap();
    assert_eq!(place + 1, columns(canvas).len(), "before the hidden ones");
    dialog.close();
    assert_eq!(texts(canvas, "Name"), names);

    assert_eq!(columns(playlist), before);
    let dialog = manage_columns_dialog(playlist);
    let check = check_list::check_of(&row(&dialog, "Name ƒ")).unwrap();
    check.set_active(true);
    dialog.close();
    canvas.with_grid(Grid::select_all);
    wait_for(|| enabled(library, "add-to-playlist"));
    activate(library, "add-to-playlist");
    wait_for(|| texts(playlist, "Name") == names);

    // Another list of files has them too.
    library.search.set_text("Tide");
    wait_for(|| texts(canvas, "Name") == ["Slow Tide"]);
    library.search.set_text("");
    wait_for(|| texts(canvas, "Name").len() == 3);
}

/// Tags are edited in columns of their own. A preset of the files keeps the computed ones there, also
/// as a copy with another name.
fn keep_them_apart_from_the_editor(library: &Library) {
    let save_preset = |dialog: &gtk::Window, name: &str| {
        press(dialog, "_Save");
        let window = opened("Save preset");
        widgets::<gtk::Entry>(&window).remove(0).set_text(name);
        press(&window, "Save");
        wait_for(|| !window.is_visible());
    };
    let before = columns(&library.canvas);
    let manage = manage_columns_dialog(&library.canvas);
    save_preset(&manage, "Mine");
    manage.close();
    library.canvas.with_grid(Grid::select_all);
    wait_for(|| enabled(library, "edit-tags"));
    let (dialog, view) = open_editor(library, 3);
    let manage = manage_columns_dialog(&view.canvas);
    assert!(rows(&manage).iter().all(|(_, text)| !text.contains('ƒ')));
    assert!(button(manage.upcast_ref(), "New Column…").is_none());
    choose_preset(&manage, "Mine");
    save_preset(&manage, "Copy");
    manage.close();
    dialog.close();
    wait_for(|| !dialog.is_visible());

    let manage = manage_columns_dialog(&library.canvas);
    choose_preset(&manage, "Files Simple");
    assert!(!columns(&library.canvas).contains(&"Name".to_owned()));
    choose_preset(&manage, "Copy");
    assert_eq!(columns(&library.canvas), before);
    manage.close();
}

/// A list that was sorted by a column goes back to its own order without it.
fn delete_both(library: &Library) {
    let canvas = &library.canvas;
    let playlist = &library.player.playlist.canvas;
    let dialog = manage_columns_dialog(canvas);
    let last = columns(canvas).len() - 1;
    canvas.with_grid(|grid| {
        grid.sort_by_column(last, false);
        grid.sort_by_column(last, false);
    });
    assert_eq!(
        texts(canvas, "Name"),
        ["Slow Tide", "Paper Lanterns", "Glass Harbor"]
    );
    for name in ["Name", "Full title"] {
        select(&dialog, &format!("{name} ƒ"));
        press(&dialog, "Delete…");
        respond("Delete");
        wait_for(|| rows(&dialog).iter().all(|(_, text)| !text.contains(name)));
        assert!(!columns(canvas).contains(&name.to_owned()));
    }
    assert!(!is_offered(&dialog, "Edit…"));
    assert!(!columns(playlist).contains(&"Name".to_owned()));
    assert_eq!(sorting(canvas), 0);
    assert_eq!(texts(canvas, "File name"), ["a.flac", "b.flac", "c.flac"]);
    dialog.close();
}
