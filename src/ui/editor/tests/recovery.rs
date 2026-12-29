//! A changed recording, a partial batch and a file that cannot yet take edits.

use super::*;
use crate::ui::testing::{opened, widgets};

fn click(window: &gtk::Window, name: &str) {
    button(window.upcast_ref(), name).unwrap().emit_clicked();
}

fn review(editor: &gtk::Window) -> gtk::Window {
    click(editor, "Review Edits");
    opened("Review Edits")
}

fn says(widget: &impl IsA<gtk::Widget>, text: &str) -> bool {
    widgets::<gtk::Label>(widget)
        .iter()
        .any(|label| label.text() == text)
}

fn check(window: &gtk::Window, name: &str) -> gtk::CheckButton {
    widgets::<gtk::CheckButton>(window)
        .into_iter()
        .find(|button| says(button, name))
        .unwrap()
}

fn select(window: &gtk::Window, index: i32) {
    let list = widgets::<gtk::ListBox>(window).remove(0);
    list.select_row(Some(&list.row_at_index(index).unwrap()));
}

pub(super) fn choose_value(window: &gtk::Window, view: &crate::ui::View, path: &Path) {
    let disk = fs::read(path).unwrap();
    let review_button = button(window.upcast_ref(), "Review Edits").unwrap();
    let dialog = review(window);
    let keep = check(&dialog, "Your edit");
    let take = check(&dialog, "In file");
    assert!(keep.is_active() && says(&keep, "Mine"));
    assert!(says(&take, "Their title"));
    take.set_active(true);
    click(&dialog, "Cancel");
    assert_eq!(view.canvas.pending_edits(), 1);
    let dialog = review(window);
    assert!(check(&dialog, "Your edit").is_active());
    check(&dialog, "In file").set_active(true);
    click(&dialog, "Apply");
    wait_for(|| !review_button.is_visible());
    assert_eq!(view.canvas.pending_edits(), 0);
    assert_eq!(
        GtkWindowExt::focus(window).as_ref(),
        Some(view.canvas.upcast_ref())
    );
    view.canvas.activate_action("grid.undo", None).unwrap();
    wait_for(|| review_button.is_visible());
    assert_eq!(view.canvas.pending_edits(), 1);
    assert_eq!(fs::read(path).unwrap(), disk);
}

fn write(path: &Path, title: &str) {
    let edits = [(Field::Title, vec![title.to_owned()])];
    tags::write(path, &edits.into(), &Custom::default()).unwrap();
}

fn edit(grid: &mut Grid, row: u32, text: &str) {
    let cell = CellId {
        record: RecordId(row),
        field: field(Column::Tag(Field::Title)),
    };
    assert!(grid.edit(cell, text));
}

pub(super) fn partial() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c] = ["a.flac", "b.flac", "c.flac"].map(|name| dir.path().join(name));
    for path in [&a, &b, &c] {
        fs::copy("tests/fixtures/tone.flac", path).unwrap();
        write(path, "Original");
    }
    let (window, editor, view) = test_editor();
    reopen(&editor, &view, dir.path(), 0);
    let artist = CellId {
        record: RecordId(2),
        field: field(Column::Tag(Field::Artist)),
    };
    let split = "␟Ada Fern␟ & ␟West Pier␟";
    view.canvas.with_grid(|grid| {
        edit(grid, 0, "Saved");
        edit(grid, 1, "");
        edit(grid, 2, "Third");
        assert_eq!(grid.resplit([(artist, split.to_owned())]), 1);
    });
    write(&b, "External");
    let other = fs::read(&b).unwrap();
    fs::remove_file(&c).unwrap();
    let save = || view.canvas.activate_action("batch.save", None).unwrap();
    save();
    wait_for(|| view.frame.status.text() == "Saved 1 of 3 · 2 failed");
    let saved = fs::read(&a).unwrap();
    let dialog = review(&window);
    assert!(says(&dialog, "1 file saved · 2 files to review"));
    assert!(says(&dialog, "(clear)") && says(&dialog, "External"));
    assert!(!says(&dialog, "a.flac"));
    check(&dialog, "In file").set_active(true);
    select(&dialog, 1);
    let discard = check(&dialog, "Discard edits for this file");
    assert!(!discard.is_active());
    discard.set_active(true);
    click(&dialog, "Apply");
    assert_eq!(view.canvas.pending_edits(), 0);
    view.canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(view.canvas.pending_edits(), 3);
    view.canvas
        .read_grid(|grid| assert_eq!(grid.split(artist).as_deref(), Some(split)));
    assert_eq!(fs::read(&b).unwrap(), other);
    let dialog = review(&window);
    select(&dialog, 1);
    check(&dialog, "Discard edits for this file").set_active(true);
    click(&dialog, "Apply");
    assert_eq!(view.canvas.pending_edits(), 1);

    // A further change after Apply still blocks Save.
    write(&b, "Latest");
    save();
    wait_for(|| view.frame.status.text() == "Saved 0 of 1 · 1 failed");
    let dialog = review(&window);
    assert!(says(&dialog, "Latest") && says(&dialog, "(clear)"));
    click(&dialog, "Apply");
    save();
    wait_for(|| !window.is_visible());
    assert!(
        !tags::read(&b, &Custom::default())
            .unwrap()
            .fields
            .contains_key(&Field::Title)
    );
    assert_eq!(fs::read(&a).unwrap(), saved);
    assert!(!c.exists());
}

pub(super) fn unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.flac");
    fs::copy("tests/fixtures/tone.flac", &path).unwrap();
    let (window, editor, view) = test_editor();
    reopen(&editor, &view, dir.path(), 0);
    view.canvas.with_grid(|grid| edit(grid, 0, "Mine"));
    fs::remove_file(&path).unwrap();
    view.canvas.activate_action("batch.save", None).unwrap();
    wait_for(|| view.frame.status.text() == "Saved 0 of 1 · 1 failed");
    let dialog = review(&window);
    assert!(says(&dialog, "Missing"));
    check(&dialog, "Discard edits for this file").set_active(true);
    click(&dialog, "Cancel");
    assert_eq!(view.canvas.pending_edits(), 1);

    let dialog = review(&window);
    fs::write(&path, b"broken").unwrap();
    click(&dialog, "Try Again");
    wait_for(|| says(&dialog, "Cannot read"));
    check(&dialog, "Discard edits for this file").set_active(true);
    fs::copy("tests/fixtures/tone.mp3", &path).unwrap();
    click(&dialog, "Try Again");
    wait_for(|| says(&dialog, "Different recording"));
    check(&dialog, "Discard edits for this file").set_active(true);
    fs::copy("tests/fixtures/tone.flac", &path).unwrap();
    write(&path, "Mine");
    let original = fs::read(&path).unwrap();
    click(&dialog, "Try Again");
    wait_for(|| says(&dialog, "Changed"));
    assert_eq!(widgets::<gtk::CheckButton>(&dialog).len(), 0);
    click(&dialog, "Apply");
    assert_eq!(view.canvas.pending_edits(), 1);
    assert_eq!(fs::read(&path).unwrap(), original);
    view.canvas.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
}
