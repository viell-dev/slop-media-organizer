//! Signing out while the tag editor has changes.

use std::fs;

use gtk::prelude::*;
use media_organizer::{
    folder::Column,
    grid::{Position, Select},
    tags::Field,
};

use super::{build, field, paths, respond, tag_settings::open_editor, wait_for, wait_for_library};
use crate::ui::session;

/// What is typed into an open cell counts as well. The desktop asks as long as there is an edit.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    fs::copy("tests/fixtures/tone.flac", music.join("a.flac")).unwrap();
    let (window, library) = build(app, &paths(dir.path()), Some(music));
    window.present();
    wait_for_library(&library, 1, 0);
    // The desktop asks the app before it ends the session.
    let sign_out = || app.emit_by_name::<()>("query-end", &[]);
    let asks = || session::held() == ["The tag editor has changes that are not saved"];

    let (editor, view) = open_editor(&library, 1);
    sign_out();
    assert_eq!(session::held(), [""; 0]);
    let title = Position {
        row: 0,
        column: field(Column::Tag(Field::Title)).0,
    };
    let canvas = &view.canvas;
    canvas.with_grid(|grid| grid.select(title, Select::Replace));
    canvas.activate_action("grid.edit", None).unwrap();
    canvas.editor().expect("cell editor").set_text("Typed");
    assert_eq!(session::held(), [""; 0]);
    sign_out();
    assert!(asks());
    canvas.activate_action("grid.undo", None).unwrap();
    wait_for(|| session::held().is_empty());
    canvas.activate_action("grid.redo", None).unwrap();
    wait_for(asks);
    editor.close();
    respond("Discard Edits");
    wait_for(|| !editor.is_visible());
    assert_eq!(session::held(), [""; 0]);
    sign_out();
    window.close();
    wait_for(|| !window.is_visible());
}
