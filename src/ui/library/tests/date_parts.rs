//! The columns for parts of a date, which show and edit the date.

use std::{fs, path::Path};

use gtk::{prelude::*, subclass::prelude::*};
use slop_media_organizer::{
    folder::Column,
    grid::{CellId, RecordId, Select},
    tags::{self, Custom, DatePart, Field, Fields},
};

use super::{
    Canvas, activate, build, editor_dialog, enabled, field, opened, paths, settled,
    tag_settings::{listed, press},
    text, wait_for,
};
use crate::ui::{
    canvas::{column_list, manage_columns_dialog},
    editor::conflicts,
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
    assert_eq!(values(0), ["2004-XX-31", ""]);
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
    assert_eq!([values(0), values(1)], [["2004-XX-30", ""], ["1999", ""]]);
    canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(
        [values(0), values(1)],
        [["2004-09-30", "09"], ["1999-09", "09"]]
    );
    wait_for(|| entry.text() == "09");

    // No file can hold a month without its year.
    enter(canvas, cell(1, YEAR), "");
    assert_eq!(values(1), ["XXXX-09", "09"]);
    dialog.activate_action("batch.save", None).unwrap();
    let question = opened(conflicts::KEPT.title);
    assert_eq!(
        listed(&question),
        [
            "b.flac: Date",
            &format!(
                "{}\nLibrary: XXXX-09\nFile: 1999 → (empty)\n\
                 No tag can store a date without its year or month",
                files[1].parent().unwrap().display()
            ),
        ]
    );
    press(&question, "_Keep and Save");
    wait_for(|| !dialog.is_visible());
    assert_eq!(files.each_ref().map(|path| date(path)), ["2004-09-30", ""]);
    wait_for(|| months() == ["09", "09"]);
    assert_eq!(text(&library, "b.flac", YEAR), "");
    window.close();
    wait_for(|| !window.is_visible());
}
