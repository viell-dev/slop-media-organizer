//! The columns for parts of a date, which show and edit the date.

use std::{fs, path::Path};

use gtk::{prelude::*, subclass::prelude::*};
use slop_media_organizer::{
    folder::Column,
    grid::{CellId, Grid, RecordId, Select},
    tags::{self, Custom, DatePart, Field, Fields},
};

use super::{
    Canvas, Library, activate, build, editor_dialog, enabled, field, paths, settled,
    tag_settings::open_editor, text, wait_for,
};
use crate::ui::{
    canvas::{column_list, manage_columns_dialog},
    widgets,
};

const DATE: Column = Column::Tag(Field::Date);
const YEAR: Column = Column::DatePart(Field::Date, DatePart::Year);
const MONTH: Column = Column::DatePart(Field::Date, DatePart::Month);

fn date(path: &Path) -> String {
    let mut fields = tags::read(path, &Custom::default()).unwrap().fields;
    fields.remove(&Field::Date).unwrap_or_default().join("; ")
}

/// Select a cell and type into it.
fn enter(canvas: &Canvas, cell: CellId, text: &str) {
    canvas.with_grid(|grid| {
        let position = grid.position(cell).unwrap();
        grid.select(position, Select::Replace);
    });
    canvas.activate_action("grid.edit", None).unwrap();
    canvas.editor().unwrap().set_text(text);
    canvas.commit_edit();
}

/// Show the columns through **Manage Columns**.
fn show(canvas: &Canvas, columns: [&str; 2]) {
    let dialog = manage_columns_dialog(canvas);
    for column in columns {
        let rows = widgets::<gtk::ListBoxRow>(&column_list(&dialog)).into_iter();
        let mut rows = rows.filter(|row| widgets::<gtk::Label>(row)[0].text() == column);
        let check = widgets::<gtk::CheckButton>(&rows.next().unwrap()).remove(0);
        assert!(!check.is_active(), "hidden until it is wanted");
        check.set_active(true);
    }
    dialog.close();
}

/// A command that follows refused text does not go on with the old value.
fn refused_text_stops_commands(canvas: &Canvas, month: CellId) {
    let status = || canvas.imp().edit_status.upgrade().unwrap().text();
    let refusal = "Enter the month as a number from 1 to 12.";
    for action in ["grid.fill-down", "batch.save"] {
        canvas.with_grid(|grid| {
            let position = grid.position(month).unwrap();
            grid.select(position, Select::Replace);
        });
        canvas.activate_action("grid.edit", None).unwrap();
        canvas.editor().unwrap().set_text("June");
        canvas.activate_action(action, None).unwrap();
        assert!(status().starts_with(refusal));
        assert!(canvas.is_sensitive(), "no save runs");
    }
    // The button of a command takes the focus from the text first, which commits it.
    canvas.activate_action("grid.edit", None).unwrap();
    canvas.editor().unwrap().set_text("June");
    canvas.commit_edit();
    canvas.imp().note_refusal(false);
    canvas.activate_action("grid.fill-down", None).unwrap();
    assert!(status().starts_with(refusal));
    canvas.activate_action("grid.fill-down", None).unwrap();
    assert_eq!(status(), "1 cell changed", "the second time it runs");
    canvas.activate_action("grid.undo", None).unwrap();
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let files = [("a.flac", "2004-01-31"), ("b.flac", "1999")].map(|(name, date)| {
        let path = music.join(name);
        fs::copy(&fixture, &path).unwrap();
        let date = Fields::from([(Field::Date, vec![date.to_owned()])]);
        tags::write(&path, &date, &Custom::default()).unwrap();
        path
    });
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for(|| settled(&library, 2, 0));
    let months = || ["a.flac", "b.flac"].map(|name| text(&library, name, MONTH));
    assert_eq!(months(), ["01", ""]);
    let select_all = |canvas: &Canvas| canvas.activate_action("grid.select-all", None).unwrap();
    select_all(&library.canvas);
    wait_for(|| enabled(&library, "edit-tags"));
    activate(&library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 2 Files");
    wait_for(|| view.status.text().is_empty());
    let canvas = &view.canvas;
    show(canvas, ["Year", "Month"]);
    let cell = |record, column| CellId {
        record: RecordId(record),
        field: field(column),
    };
    let status = || canvas.imp().edit_status.upgrade().unwrap().text();
    let values = |record| {
        let cells = [DATE, MONTH].map(|column| cell(record, column));
        canvas.read_grid(|grid| cells.map(|cell| grid.value(cell).into_owned()))
    };

    // The month is the date's, so the day stays. One that the month lacks is marked in both.
    enter(canvas, cell(0, MONTH), "2");
    assert_eq!(values(0), ["2004-02-31", "02"]);
    canvas.read_grid(|grid| {
        for column in [DATE, MONTH] {
            assert!(grid.invalid_reason(cell(0, column)).is_some());
        }
    });
    enter(canvas, cell(0, MONTH), "September");
    assert_eq!(status(), "Enter the month as a number from 1 to 12.");
    assert_eq!(values(0), ["2004-02-31", "02"]);
    enter(canvas, cell(0, MONTH), "");
    assert_eq!(values(0), ["2004", ""]);
    enter(canvas, cell(0, DATE), "2004-06-30");
    assert_eq!(values(0), ["2004-06-30", "06"]);

    refused_text_stops_commands(canvas, cell(0, MONTH));
    assert_eq!([values(0), values(1)], [["2004-06-30", "06"], ["1999", ""]]);

    // The form has the month too, for every selected file.
    // The menus before it have toggle buttons too.
    let form = widgets::<gtk::ToggleButton>(&dialog).pop().unwrap();
    form.set_active(true);
    let entry = || {
        let labels = widgets::<gtk::Label>(&dialog).into_iter();
        let mut labels = labels.filter(|label| label.text() == "Month");
        labels.find_map(|label| label.mnemonic_widget()?.downcast::<gtk::Entry>().ok())
    };
    wait_for(|| entry().is_some_and(|entry| entry.text() == "06"));
    let entry = entry().unwrap();
    select_all(canvas);
    wait_for(|| entry.text().is_empty());
    entry.set_text("9");
    entry.emit_activate();
    assert_eq!(status(), "2 cells changed");
    assert_eq!(
        [values(0), values(1)],
        [["2004-09-30", "09"], ["1999-09", "09"]]
    );
    wait_for(|| entry.text() == "09");
    entry.set_text("");
    entry.emit_activate();
    assert_eq!(status(), "2 cells changed");
    assert_eq!([values(0), values(1)], [["2004", ""], ["1999", ""]]);
    canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(
        [values(0), values(1)],
        [["2004-09-30", "09"], ["1999-09", "09"]]
    );
    wait_for(|| entry.text() == "09");

    // No file can hold a month without its year, and it is no date.
    enter(canvas, cell(1, YEAR), "");
    assert_eq!(values(1), ["", "09"]);
    let marked = |grid: &Grid, record| {
        let cells = [DATE, YEAR, MONTH].map(|column| cell(record, column));
        cells.map(|cell| grid.remark(cell).is_some())
    };
    let only_month = [[false; 3], [false, false, true]];
    let marks = canvas.read_grid(|grid| [0, 1].map(|record| marked(grid, record)));
    assert_eq!(marks, only_month);
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| !dialog.is_visible());
    assert_eq!(files.each_ref().map(|path| date(path)), ["2004-09-30", ""]);
    wait_for(|| months() == ["09", "09"]);
    let shown = [DATE, YEAR, Column::Kept].map(|column| text(&library, "b.flac", column));
    assert_eq!(shown, ["", "", "Month"]);
    let marks = |grid: &Grid| [0, 1].map(|record| marked(grid, record));
    assert_eq!(library.canvas.read_grid(marks), only_month);

    complete_it(&library, &files[1]);
    window.close();
    wait_for(|| !window.is_visible());
}

/// The file gets the whole date with the year that was missing.
fn complete_it(library: &Library, path: &Path) {
    let (dialog, view) = open_editor(library, 2);
    let cell = CellId {
        record: RecordId(1),
        field: field(DATE),
    };
    enter(&view.canvas, cell, "1999");
    dialog.activate_action("batch.save", None).unwrap();
    wait_for(|| !dialog.is_visible());
    assert_eq!(date(path), "1999-09");
    let shown = || [DATE, MONTH, Column::Kept].map(|column| text(library, "b.flac", column));
    wait_for(|| shown() == ["1999-09", "09", ""]);
}
