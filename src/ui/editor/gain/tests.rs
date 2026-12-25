use slop_media_organizer::{
    folder::Column,
    grid::{CellId, FieldId, Position, Select},
};

use super::{super::tests::test_editor, *};
use crate::ui::{
    View,
    testing::{button, field, respond, write_tone},
    wait_for,
};

/// Measure the files with a selected cell in every way, and stop that.
pub(in crate::ui) fn calculate() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    write_tone(&path("a.wav"), 0.5);
    write_tone(&path("b.wav"), 0.125);
    write_tone(&path("c.wav"), 0.0);
    let (window, editor, view) = test_editor();
    editor.open(
        ["a.wav", "b.wav", "c.wav"]
            .map(|name| path(name).into())
            .into(),
    );
    // The files are still read.
    let run = |target: &str| {
        let target = Some(target.to_variant());
        window
            .activate_action("batch.calculate-replaygain", target.as_ref())
            .unwrap();
    };
    run("each-track");
    assert_eq!(view.status.text(), "Wait for the files to finish loading");
    wait_for(|| view.status.text().is_empty());

    let texts = |calculation: Calculation, row| texts(&view, calculation, row);
    // The cursor is in the first row, and nothing else is selected.
    run("each-track");
    let calculated = "Calculated 1 of 1";
    wait_for(|| view.status.text() == calculated);
    let [gain, peak] = texts(Calculation::EachTrack, 0);
    assert!(gain.ends_with(" dB"), "{gain}");
    assert_eq!(peak, "0.500000");
    assert_eq!(view.canvas.pending_edits(), 2);
    assert_eq!(texts(Calculation::EachTrack, 1), ["", ""]);

    let select = |row, how| {
        let first = Position { row, column: 0 };
        view.canvas.with_grid(|grid| grid.select(first, how));
    };
    select(2, Select::Extend);
    run("one-album");
    wait_for(|| view.status.text().starts_with("Measuring "));
    busy(&window, &view);
    let calculated = "Calculated 3 of 3";
    wait_for(|| view.status.text() == calculated);
    let album = [0, 1, 2].map(|row| texts(Calculation::OneAlbum, row));
    assert_eq!(album[0][1], "0.500000");
    assert!(album.iter().all(|texts| *texts == album[0]), "{album:?}");
    assert!(button(window.upcast_ref(), "Cancel").is_some_and(|button| button.is_sensitive()));
    // The selection stays, and the columns that got the values are in view.
    assert_eq!(view.canvas.read_grid(Grid::touched_records).len(), 3);
    view.canvas.read_grid(|grid| {
        let shown = |column| (0..grid.columns()).any(|at| grid.field(at) == column);
        for tag in Calculation::OneAlbum.filled() {
            assert!(shown(field(Column::Tag(tag))));
        }
    });
    let scrolled = view.canvas.parent().and_downcast::<gtk::ScrolledWindow>();
    assert!(scrolled.unwrap().hadjustment().value() > 0.0);

    run("each-track");
    let calculated = "Calculated 2 of 3 · 1 skipped";
    wait_for(|| view.status.text() == calculated);
    assert_eq!(texts(Calculation::EachTrack, 1)[1], "0.125000");
    wait_for(|| view.issues.count() == 1);

    // Nothing is known of files that count as one until all are measured.
    let edits = view.canvas.pending_edits();
    run("one-track");
    wait_for(|| view.status.text().starts_with("Measuring "));
    button(window.upcast_ref(), "Stop").unwrap().emit_clicked();
    wait_for(|| view.status.text() == "Calculated 0 of 3 · Stopped");
    assert_eq!(view.canvas.pending_edits(), edits);
    assert_eq!(texts(Calculation::OneTrack, 1)[1], "0.125000");

    window.close();
    respond("Discard Edits");
    wait_for(|| !window.is_visible());
}

/// Only the button that stops it can be used meanwhile.
fn busy(window: &gtk::Window, view: &View) {
    assert!(!view.canvas.is_sensitive());
    for label in ["Undo", "Save"] {
        assert!(button(window.upcast_ref(), label).is_some_and(|button| !button.is_sensitive()));
    }
    window.close();
    let wait = "Wait for the calculation to finish, or stop it, before closing";
    assert_eq!(view.status.text(), wait);
    assert!(window.is_visible());
}

/// The texts for the gain and the peak in a row.
fn texts(view: &View, calculation: Calculation, row: u32) -> [String; 2] {
    let text = |field: FieldId| {
        let record = RecordId(row);
        let cell = CellId { record, field };
        view.canvas.read_grid(|grid| grid.value(cell).into_owned())
    };
    calculation
        .filled()
        .map(|tag| text(field(Column::Tag(tag))))
}

#[test]
fn the_status_sums_a_calculation_up() {
    let result = |files, library, skipped| Calculated {
        files,
        library,
        skipped,
    };
    for (result, shown, stopped, expected) in [
        (result(12, 0, 0), true, false, "Calculated 12 of 12"),
        (
            result(7, 3, 2),
            false,
            true,
            "Calculated 7 of 12 · 2 skipped · 3 only in the library · Hidden under Tag Mapping · \
             Stopped",
        ),
        (
            result(0, 0, 1),
            true,
            false,
            "Calculated 0 of 12 · 1 skipped",
        ),
        (result(0, 0, 0), true, true, "Calculated 0 of 12 · Stopped"),
    ] {
        assert_eq!(summary(result, 12, shown, stopped), expected);
    }
}
