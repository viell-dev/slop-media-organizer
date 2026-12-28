//! Listening to the rows of the tag editor without leaving an open cell.

use std::{fs, path::Path};

use gtk::prelude::*;
use media_organizer::{
    folder::Column,
    grid::{Grid, MarkKind, RecordId, Select},
    tags::Field,
};

use super::{
    View, activate, build, editor_dialog, enabled, field, input, paths, play, playlist, row,
    tag_settings::open_editor, title_of, wait_for, wait_for_library, widgets,
};
use crate::ui::{canvas::assert_label, icons::Icon};

fn controls(view: &View) -> [gtk::Button; 4] {
    let buttons: [gtk::Button; 4] = widgets(&view.frame.path_row).try_into().unwrap();
    let icons = [Icon::Previous, Icon::Play, Icon::Stop, Icon::Next];
    for ((button, icon), label) in buttons
        .iter()
        .zip(icons)
        .zip(["Previous", "Play", "Stop", "Next"])
    {
        assert_eq!(Icon::of(button), Some(icon));
        assert_eq!(button.tooltip_text().as_deref(), Some(label));
        assert_label(button, label);
        assert!(!button.has_frame());
        assert!(button.is_focusable() && !button.gets_focus_on_click());
    }
    buttons
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    for (name, title) in [("a.flac", "West"), ("b.flac", "East")] {
        let path = music.join(name);
        fs::copy("tests/playback/silence.flac", &path).unwrap();
        play::tag(&path, title);
    }
    let (window, library) = build(app, &paths(dir.path()), Some(music.clone()));
    window.present();
    wait_for_library(&library, 2, 0);
    playlist::add(&library, &["a.flac"]);
    let (editor, view) = open_editor(&library, 2);
    let [previous, play, stop, next] = controls(&view);
    let width = || editor.measure(gtk::Orientation::Horizontal, -1).0;
    let controls = view.frame.path_row.first_child().unwrap();
    let with_buttons = width();
    controls.set_visible(false);
    assert_eq!(with_buttons, width(), "the minimum width stays the same");
    controls.set_visible(true);

    let canvas = &view.canvas;
    let title = field(Column::Tag(Field::Title));
    let column = canvas.read_grid(|grid| {
        (0..grid.columns())
            .find(|&c| grid.field(c) == title)
            .unwrap()
    });
    input::click_heading(canvas, column);
    wait_for(|| canvas.read_grid(|grid| grid.record_at(0) == Some(RecordId(1))));
    let cell = super::Position { row: 0, column };
    canvas.with_grid(|grid| grid.select(cell, Select::Replace));
    wait_for(|| view.frame.path.text().ends_with("b.flac"));
    assert!(!previous.is_sensitive() && !stop.is_sensitive() && next.is_sensitive());
    tapping(&editor, &library, &music);
    canvas.activate_action("grid.edit", None).unwrap();
    let edit = canvas.editor().unwrap();
    edit.set_text("East wind");
    let player = &library.player;
    let heard = |name| {
        player
            .playing()
            .is_some_and(|song| song.path == music.join(name))
    };
    play.emit_clicked();
    assert!(heard("b.flac"));
    assert_label(&play, "Pause");
    next.emit_clicked();
    wait_for(|| heard("a.flac") && play::offers(&library, "Pause"));
    assert!(previous.is_sensitive() && !next.is_sensitive());
    let mark = canvas.read_grid(|grid| grid.mark(1)).unwrap();
    assert_eq!(mark.kind, MarkKind::Current);
    assert!(mark.highlighted);
    assert_eq!(canvas.read_grid(Grid::cursor), Some(cell));
    assert_eq!(canvas.editor().as_ref(), Some(&edit));
    assert_eq!(edit.text(), "East wind");
    assert!(view.frame.path.text().ends_with("b.flac"));

    play.emit_clicked();
    assert!(play::offers(&library, "Play") && heard("a.flac"));
    assert_label(&play, "Play");
    player.toggle();
    wait_for(|| Icon::of(&play) == Some(Icon::Pause));
    previous.emit_clicked();
    assert!(heard("b.flac"));
    stop.emit_clicked();
    assert!(player.playing().is_none());
    assert!(canvas.read_grid(|grid| grid.mark(0).is_none() && grid.mark(1).is_none()));

    // Save with the file actually open in the player, then go on listening in the main window.
    play.emit_clicked();
    let file = music.join("b.flac");
    assert!(heard("b.flac"));
    wait_for(|| player.place_in(&file).is_some());
    let number = player.number();
    editor.activate_action("batch.save", None).unwrap();
    wait_for(|| !editor.is_visible() && title_of(&library, "b.flac") == "East wind");
    assert_eq!(number, player.number());
    assert!(heard("b.flac") && play::offers(&library, "Pause"));
    player.playlist.canvas.read_grid(|grid| {
        assert_eq!(grid.rows(), 1);
        let list = grid.source::<media_organizer::library::Playlist>().unwrap();
        assert_eq!(list.song(RecordId(0)).path(), music.join("a.flac"));
    });
    player.stop();
    window.close();
    subtracks(app, &music);
}

fn tapping(editor: &gtk::Window, library: &super::Library, music: &Path) {
    editor.activate_action("batch.tap-bpm", None).unwrap();
    let tap = crate::ui::opened("Tap BPM for “East”");
    let action = |name| {
        widgets::<gtk::Button>(&tap)
            .into_iter()
            .find(|button| button.tooltip_text().as_deref() == Some(name))
            .unwrap()
    };
    action("Play").emit_clicked();
    wait_for(|| {
        library
            .player
            .playing()
            .is_some_and(|song| song.path == music.join("b.flac"))
    });
    action("Pause").emit_clicked();
    wait_for(|| play::offers(library, "Play"));
    action("Stop").emit_clicked();
    wait_for(|| library.player.playing().is_none());
    tap.close();
}

fn subtracks(app: &gtk::Application, music: &Path) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        music.join("a.cue"),
        "FILE a.flac WAVE\nTRACK 01 AUDIO\nTITLE One\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE Two\nINDEX 01 00:30:00\n",
    )
    .unwrap();
    let (window, library) = build(app, &paths(dir.path()), Some(music.to_owned()));
    window.present();
    wait_for(|| library.summary.text() == "Music · 2 files, 2 subtracks");
    input::click_row(&library.canvas, row(&library, "a.flac"));
    wait_for(|| enabled(&library, "edit-tags"));
    activate(&library, "edit-tags");
    let (editor, view) = editor_dialog("Edit Tags of 1 File and 2 Subtracks");
    wait_for(|| view.frame.status.text().is_empty());
    let [previous, play, _, next] = controls(&view);
    play.emit_clicked();
    assert!(!previous.is_sensitive() && !next.is_sensitive());
    view.canvas
        .with_grid(|grid| grid.set_expanded(RecordId(0), true));
    wait_for(|| next.is_sensitive());
    let number = || library.player.playing().unwrap().number;
    next.emit_clicked();
    assert_eq!(number(), Some(1));
    next.emit_clicked();
    assert_eq!(number(), Some(2));
    assert!(!next.is_sensitive());
    assert_eq!(
        view.canvas
            .read_grid(|grid| [0, 1, 2].map(|row| grid.mark(row).is_some())),
        [true, false, true]
    );
    previous.emit_clicked();
    assert_eq!(number(), Some(1));
    view.canvas
        .with_grid(|grid| grid.set_expanded(RecordId(0), false));
    wait_for(|| !next.is_sensitive() && !previous.is_sensitive());
    editor.close();
    assert_eq!(number(), Some(1));

    // Open just the second song. It is the only row, with no row for its recording.
    wait_for(|| enabled(&library, "edit-tags") && library.state.borrow().is_idle());
    let file = row(&library, "a.flac");
    library.canvas.with_grid(|grid| {
        grid.set_expanded(grid.record_at(file).unwrap(), true);
    });
    input::click_row(&library.canvas, file + 2);
    activate(&library, "edit-tags");
    let (editor, view) = editor_dialog("Edit Tags of 1 Subtrack");
    wait_for(|| view.frame.status.text().is_empty());
    let [previous, play, _, next] = controls(&view);
    assert!(!previous.is_sensitive() && !next.is_sensitive());
    assert!(play.grab_focus());
    play.emit_activate();
    wait_for(|| number() == Some(2));
    assert!(view.canvas.read_grid(|grid| grid.mark(0).is_some()));
    editor.close();
    window.close();
}
