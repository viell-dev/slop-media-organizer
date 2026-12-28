use std::{fs, path::Path};

use gtk::{gio, prelude::*};
use media_organizer::{
    folder::Album,
    grid::{CellId, FieldId, Position, RecordId, Select},
    tags::{self, Custom, Field, Fields},
};

use super::{
    super::{File, tests::test_editor},
    *,
};
use crate::ui::{
    View,
    canvas::input,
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
    let album = Fields::from([(Field::Album, vec!["Album".to_owned()])]);
    for name in ["a.wav", "b.wav"] {
        tags::write(&path(name), &album, &Custom::default()).unwrap();
    }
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
    run("tracks");
    assert_eq!(
        view.frame.status.text(),
        "Wait for the files to finish loading"
    );
    wait_for(|| view.frame.status.text().is_empty());
    commands(&view);

    let hidden = " · Info lists the edits in hidden columns";
    let calculated =
        |summary: &str| wait_for(|| view.frame.status.text() == format!("{summary}{hidden}"));
    let shown = || {
        view.canvas.read_grid(|grid| {
            let columns = 0..grid.columns();
            columns.map(|at| grid.field(at)).collect::<Vec<_>>()
        })
    };
    let columns = shown();
    let texts = |calculation: Calculation, row| texts(&view, calculation, row);
    // The cursor is in the first row, and nothing else is selected.
    run("tracks");
    calculated("Calculated 1 of 1");
    let [gain, peak] = texts(Calculation::Tracks, 0);
    assert!(gain.ends_with(" dB"), "{gain}");
    assert_eq!(peak, "0.500000");
    assert_eq!(view.canvas.pending_edits(), 2);
    assert_eq!(texts(Calculation::Tracks, 1), ["", ""]);
    assert_eq!(shown(), columns, "no column is added");
    wait_for(|| view.frame.info.count() == 1);

    let select = |row, how| {
        let first = Position { row, column: 0 };
        view.canvas.with_grid(|grid| grid.select(first, how));
    };
    select(2, Select::Extend);
    run("albums");
    calculated("Calculated 2 of 3 · 1 without an album");
    let album = [0, 1, 2].map(|row| texts(Calculation::Albums, row));
    assert_eq!(album[0][1], "0.500000");
    assert_eq!(album[0], album[1]);
    assert_eq!(album[2], ["", ""]);

    run("one-album");
    wait_for(|| view.frame.status.text().starts_with("Measuring "));
    busy(&window, &view);
    calculated("Calculated 3 of 3");
    let album = [0, 1, 2].map(|row| texts(Calculation::OneAlbum, row));
    assert_eq!(album[0][1], "0.500000");
    assert!(album.iter().all(|texts| *texts == album[0]), "{album:?}");
    assert!(button(window.upcast_ref(), "Cancel").is_some_and(|button| button.is_sensitive()));
    assert_eq!(view.canvas.read_grid(Grid::touched_records).len(), 3);

    run("tracks");
    calculated("Calculated 2 of 3 · 1 skipped");
    assert_eq!(texts(Calculation::Tracks, 1)[1], "0.125000");
    wait_for(|| view.frame.issues.count() == 1);

    // Nothing is known of files that count as one until all are measured.
    let edits = view.canvas.pending_edits();
    run("one-track");
    // Right away, as measuring such short files can end at any time.
    button(window.upcast_ref(), "Stop").unwrap().emit_clicked();
    wait_for(|| view.frame.status.text() == "Calculated 0 of 3 · Stopped");
    assert_eq!(view.canvas.pending_edits(), edits);
    assert_eq!(texts(Calculation::OneTrack, 1)[1], "0.125000");

    window.close();
    respond("Discard Edits");
    wait_for(|| !window.is_visible());
    partly(dir.path());
}

/// A file has its values as a track if its album has none, and they are not hidden from the user.
fn partly(dir: &Path) {
    let mut files = ["a.wav", "lost.wav"].map(|name| File::from(dir.join(name)));
    fs::write(&files[1].path, "not audio").unwrap();
    files[1].album = Album::of(|_| "Album".to_owned(), &files[1].path);
    let artist = Fields::from([(Field::AlbumArtist, vec!["Album".to_owned()])]);
    tags::write(&files[0].path, &artist, &Custom::default()).unwrap();
    let (window, editor, view) = test_editor();
    editor.open(files.into());
    wait_for(|| editor.state.borrow().loading.is_none());
    view.canvas.with_grid(Grid::select_all);
    let target = "tracks-and-albums".to_variant();
    let action = "batch.calculate-replaygain";
    window.activate_action(action, Some(&target)).unwrap();
    let expected =
        "Calculated 0 of 2 · 1 partly · 1 skipped · Info lists the edits in hidden columns";
    wait_for(|| view.frame.status.text() == expected);
    assert_eq!(view.canvas.pending_edits(), 2);
    window.close();
    respond("Discard Edits");
    wait_for(|| !window.is_visible());
}

/// The menu of a cell offers the same as **More**.
fn commands(view: &View) {
    let names = |menu: &gio::MenuModel| {
        let sections = (0..menu.n_items()).filter_map(|item| menu.item_link(item, "section"));
        let mut submenus = sections.flat_map(|section| {
            let items = (0..section.n_items()).collect::<Vec<_>>().into_iter();
            items.filter_map(move |item| section.item_link(item, "submenu"))
        });
        let groups = submenus.next().expect("a submenu with the calculations");
        let bpm = submenus.next().expect("the BPM submenu");
        let action = bpm.item_attribute_value(0, "action", None).unwrap();
        assert_eq!(action.str(), Some("batch.tap-bpm"));
        let mut names = Vec::new();
        for group in (0..groups.n_items()).filter_map(|item| groups.item_link(item, "section")) {
            names.extend((0..group.n_items()).map(|item| {
                let label = group.item_attribute_value(item, "label", None);
                label.unwrap().get::<String>().unwrap()
            }));
            names.push(String::new());
        }
        names
    };
    let more = names(view.frame.more.upcast_ref());
    let expected = [
        "Tracks and Albums",
        "Tracks",
        "Albums",
        "",
        "Selection as One Track",
        "Selection as One Album",
        "",
    ];
    assert_eq!(more, expected);
    let menu = input::right_click_row(&view.canvas, 0);
    assert_eq!(names(&menu.menu_model().unwrap()), expected);
    menu.popdown();
}

/// Only the button that stops it can be used meanwhile.
fn busy(window: &gtk::Window, view: &View) {
    assert!(!view.canvas.is_sensitive());
    for label in ["Undo", "Save"] {
        assert!(button(window.upcast_ref(), label).is_some_and(|button| !button.is_sensitive()));
    }
    window.close();
    let wait = "Wait for the calculation to finish, or stop it, before closing";
    assert_eq!(view.frame.status.text(), wait);
    assert!(window.is_visible());
}

/// The texts for the gain and the peak in a row.
fn texts(view: &View, calculation: Calculation, row: u32) -> [String; 2] {
    let text = |field: FieldId| {
        let record = RecordId(row);
        let cell = CellId { record, field };
        view.canvas.read_grid(|grid| grid.value(cell).into_owned())
    };
    let mut filled = calculation
        .filled()
        .map(|tag| text(field(Column::Tag(tag))));
    [filled.next().unwrap(), filled.next().unwrap()]
}

#[test]
fn the_status_sums_a_calculation_up() {
    let result = |files, library, skipped, without_album| Calculated {
        files,
        library,
        partly: skipped / 2,
        skipped,
        without_album,
    };
    for (result, hidden, stopped, expected) in [
        (result(12, 0, 0, 0), false, false, "Calculated 12 of 12"),
        (
            result(7, 3, 2, 1),
            true,
            true,
            "Calculated 7 of 12 · 1 partly · 2 skipped · 1 without an album · 3 only in the library · Info \
             lists the edits in hidden columns · Stopped",
        ),
        (
            result(0, 0, 0, 0),
            false,
            true,
            "Calculated 0 of 12 · Stopped",
        ),
    ] {
        assert_eq!(summary(result, 12, hidden, stopped), expected);
    }
}
