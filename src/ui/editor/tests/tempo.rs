//! Calculated and tapped tempos are ordinary edits, including when BPM is out of sight.

use gtk::{gdk, prelude::*};
use media_organizer::{
    folder::bpm,
    grid::{Grid, RecordId},
    tags::{self, Custom, Field},
    tempo::Level,
};

use super::test_editor;
use crate::ui::{
    opened, press_key,
    testing::{button, respond, write_tones},
    wait_for, widgets,
};

pub(super) fn calculate() {
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("Beat.wav");
    let short = dir.path().join("Short.wav");
    write_tones(&song, &[0.5, 0.0].repeat(6));
    write_tones(&short, &[0.5]);
    let (window, editor, view) = test_editor();
    editor.open(vec![song.clone().into(), short.into()]);
    wait_for(|| editor.state.borrow().loading.is_none());
    let gutter = || view.canvas.border().unwrap().left();
    let initial = gutter();
    let run = |action| window.activate_action(action, None).unwrap();
    let warn = || {
        run("batch.calculate-bpm");
        opened("Calculate BPM")
    };
    let beats = || {
        view.canvas.read_grid(|grid| {
            let cell = bpm::cell(grid, RecordId(0)).unwrap();
            (grid.value(cell).into_owned(), bpm::level(grid, cell))
        })
    };
    run("batch.tap-bpm");
    tap(&opened("Tap BPM for “Beat.wav”"));
    assert_eq!(view.canvas.pending_edits(), 1);
    assert_ne!(beats().0, "");
    assert_eq!(beats().1, None);
    view.canvas.with_grid(|grid| {
        assert_eq!(grid.undo(), 1);
        grid.select_all();
    });
    let warning = warn();
    assert!(
        widgets::<gtk::Label>(&warning)
            .iter()
            .any(|label| label.text().contains("wildly wrong"))
    );
    respond("Cancel");
    assert_eq!(view.canvas.pending_edits(), 0);
    let dialog = warn();
    button(dialog.upcast_ref(), "Calculate")
        .unwrap()
        .emit_clicked();
    respond("Stop");
    assert_eq!(view.canvas.pending_edits(), 0);
    assert!(view.canvas.cells().status().text().starts_with("Stopped"));
    assert_eq!(gutter(), initial);
    warn();
    respond("Calculate");
    let (text, level) = beats();
    wait_for(|| gutter() > initial);
    let wider = gutter();
    assert_eq!(
        level,
        Some(Level::Unsure),
        "{}",
        view.canvas.cells().status().text()
    );
    assert_eq!(view.canvas.pending_edits(), 1);
    assert!(view.canvas.cells().status().text().contains("1 skipped"));
    run("batch.unsure-bpm");
    assert_eq!(view.canvas.read_grid(Grid::touched_records), [RecordId(0)]);
    let dialog = warn();
    let calculate = button(dialog.upcast_ref(), "Calculate").unwrap();
    assert!(!calculate.is_sensitive());
    widgets::<gtk::CheckButton>(&dialog)[0].set_active(true);
    assert!(calculate.is_sensitive());
    respond("Cancel");
    run("batch.double-bpm");
    assert_eq!(
        beats(),
        ((text.parse::<u32>().unwrap() * 2).to_string(), None)
    );
    run("batch.halve-bpm");
    assert_eq!(beats(), (text.clone(), Some(Level::Unsure)));
    view.canvas.with_grid(|grid| {
        for _ in 0..3 {
            assert_eq!(grid.undo(), 1);
        }
    });
    assert_eq!(view.canvas.pending_edits(), 0);
    assert_eq!(gutter(), wider);
    view.canvas.with_grid(|grid| assert_eq!(grid.redo(), 1));
    run("batch.save");
    wait_for(|| !window.is_visible());
    let saved = tags::read(&song, &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Field::Bpm], [text]);
}

fn tap(dialog: &gtk::Window) {
    let control = |label| button(dialog.upcast_ref(), label).unwrap();
    let apply = control("Apply");
    control("Tap").emit_clicked();
    assert!(!apply.is_sensitive());
    control("Reset").emit_clicked();
    assert!(press_key(
        dialog,
        gdk::Key::space,
        gdk::ModifierType::empty()
    ));
    assert!(!apply.is_sensitive());
    std::thread::sleep(std::time::Duration::from_millis(150));
    control("Tap").emit_clicked();
    assert!(apply.is_sensitive());
    respond("Apply");
}
