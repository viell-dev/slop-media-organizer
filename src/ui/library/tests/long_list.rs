//! The list of issues in a library with more of them than fit in view.

use std::{collections::HashSet, fs};

use gtk::prelude::*;
use media_organizer::{
    grid::{Grid, Position},
    library::Scope,
};

use super::{Library, build, paths, row, search, selected, wait_for, wait_for_library};
use crate::ui::{canvas::input, issues};

/// The number of unreadable files, several times what fits in either list.
const FILES: u32 = 120;

/// Show in List scrolls to a file far below the rows in view. A list that may show fewer issues
/// than there are says so.
pub(super) fn show_far_file(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    for index in 1..=FILES {
        fs::write(music.join(format!("{index}.mp3")), b"not audio").unwrap();
    }
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, FILES as usize, FILES as usize);
    assert!(matches!(library.scope(), Some(Scope::Folder { .. })));
    let target = format!("{FILES}.mp3");
    wait_for(|| library.canvas.height() > 0);
    assert!(!input::row_in_view(&library.canvas, row(&library, &target)));

    look_like_titles(&library);
    drag_over_rows(&library);
    go_on_from_a_found_file(&library, &target);

    library.issues.widget.emit_clicked();
    let opened = issues::Opened::library();
    let issues = opened.issues();
    assert_eq!(issues.len(), FILES as usize);
    assert_eq!(opened.note.text(), "120 issues");
    let title = format!("Failed to read: {target}");
    let position = issues.iter().position(|issue| issue[0] == title).unwrap();
    opened.select(u32::try_from(position).unwrap());
    opened.show.emit_clicked();
    wait_for(|| !opened.window.is_visible());
    assert_eq!(selected(&library), [target.as_str()]);
    wait_for(|| input::row_in_view(&library.canvas, row(&library, &target)));

    library.state.borrow_mut().max_rows = 3;
    library.issues.widget.emit_clicked();
    let opened = issues::Opened::library();
    assert_eq!(opened.issues().len(), 3);
    assert_eq!(opened.note.text(), "The first 3 of 120 issues");
    opened.window.close();
    wait_for(|| !opened.window.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}

/// After a search has led to a file, Escape shows it among all the others.
fn go_on_from_a_found_file(library: &Library, target: &str) {
    let canvas = &library.canvas;
    library.search.set_text(&FILES.to_string());
    wait_for(|| canvas.read_grid(Grid::rows) == 1);
    input::click_row(canvas, 0);
    assert!(search::escape(library));
    assert_eq!(canvas.read_grid(Grid::rows), FILES);
    assert_eq!(selected(library), [target]);
    let place = row(library, target);
    assert_eq!(canvas.read_grid(|grid| grid.cursor().unwrap().row), place);
    wait_for(|| input::row_in_view(canvas, place));
    canvas.vadjustment().unwrap().set_value(0.0);
    input::click_row(canvas, 0);
}

/// The names of files in place of their titles have the color of any other text. In a lighter one, they
/// would look as if they could not be played.
fn look_like_titles(library: &Library) {
    let canvas = &library.canvas;
    let paintable = gtk::WidgetPaintable::new(Some(canvas));
    let draw = || {
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, canvas.width().into(), canvas.height().into());
        snapshot.to_node()
    };
    wait_for(|| draw().is_some());
    let drawn = draw().unwrap().serialize();
    let drawn = String::from_utf8_lossy(&drawn);
    let texts = drawn.split("text {").skip(1);
    let colors: HashSet<_> = texts
        .filter_map(|text| text.lines().find(|line| line.contains("color:")))
        .map(str::trim)
        .collect();
    assert_eq!(colors.len(), 1, "{colors:?}");
}

/// Dragging selects the rows from the pressed one to the pointer, and scrolls beyond the ends.
fn drag_over_rows(library: &Library) {
    let canvas = &library.canvas;
    let height = canvas.row_height();
    let count = || canvas.read_grid(Grid::selected_count);
    let middle = |row: i32| (row + 1) * height + height / 2;
    input::drag_rows(canvas, 1, middle(3), || assert_eq!(count(), 3));
    input::drag_rows(canvas, 3, middle(2), || assert_eq!(count(), 2));
    let rows = canvas.read_grid(|grid| {
        let selected = |row: &u32| {
            let row = *row;
            grid.is_selected(Position { row, column: 0 })
        };
        (0..grid.rows()).filter(selected).collect::<Vec<_>>()
    });
    assert_eq!(rows, [2, 3]);
    let scroll = canvas.vadjustment().unwrap();
    input::drag_rows(canvas, 0, canvas.height() + 400, || {
        wait_for(|| count() == FILES);
    });
    assert!(scroll.value() > 0.0);
    // Letting go ends it.
    scroll.set_value(0.0);
    input::click_row(canvas, 0);
    assert_eq!(count(), 1);
}
