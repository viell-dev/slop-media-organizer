use gtk::{gdk, prelude::*, subclass::prelude::*};
use media_organizer::grid::{Grid, Position, Select};

use super::super::{
    GUTTER,
    tests::{click, emit_drag, synthetic},
};
use crate::ui::{canvas::Canvas, press_key, wait_for};

const ROWS: u32 = 60;

const fn at(row: u32, column: usize) -> Position {
    Position { row, column }
}

/// Press at a point and move by a distance, without letting go.
fn drag(canvas: &Canvas, (x, y): (i32, i32), (dx, dy): (i32, i32)) {
    click(canvas, 1, x, y);
    emit_drag(canvas, "drag-begin", x, y);
    emit_drag(canvas, "drag-update", 1, 1);
    emit_drag(canvas, "drag-update", dx, dy);
}

/// The first rows, by the number that each had at the start.
fn rows(canvas: &Canvas) -> [u32; 5] {
    canvas.read_grid(|grid| [0, 1, 2, 3, 4].map(|row| grid.cell(at(row, 0)).record.0))
}

fn selected(canvas: &Canvas) -> Vec<(Position, Position)> {
    canvas.read_grid(|grid| grid.selected_ranges().collect())
}

/// Dragging from a cell selects a rectangle, and from a number moves the selected rows.
pub(in crate::ui::canvas::imp) fn drag_cells_and_rows() {
    let view = crate::ui::build(synthetic(ROWS));
    let window = gtk::Window::builder()
        .default_width(640)
        .default_height(320)
        .child(&view.frame.layout)
        .build();
    let canvas = &view.canvas;
    window.present();
    wait_for(|| canvas.is_drawable() && canvas.width() > 0);
    let height = canvas.row_height();
    let last = canvas.read_grid(|grid| grid.columns() - 1);
    let middle = |row: u32, column: usize| {
        let (x, y, width) = canvas.imp().cell_bounds(at(row, column));
        (x + width / 2, y + height / 2)
    };
    let number = |row: u32| (GUTTER / 2, middle(row, 0).1);

    select_cells(canvas, middle);

    // The rows go where the line is. Within their own place there is none.
    drag(canvas, number(1), (0, height / 3));
    assert_eq!(canvas.imp().gap(), None);
    emit_drag(canvas, "drag-update", 0, 2 * height + 4);
    assert_eq!(canvas.imp().gap(), Some(4));
    assert_eq!(rows(canvas), [0, 1, 2, 3, 4], "nothing moves before that");
    emit_drag(canvas, "drag-end", 0, 2 * height + 4);
    assert_eq!(rows(canvas), [0, 2, 3, 1, 4]);
    assert_eq!(selected(canvas), [(at(3, 0), at(3, last))]);

    // Pressing one of several selected rows takes all along. Without a drag it selects that one.
    canvas.with_grid(|grid| {
        grid.select_row_at(at(1, 0), Select::Replace);
        grid.select_row_at(at(3, 0), Select::Add);
    });
    drag(canvas, number(3), (0, -4 * height));
    emit_drag(canvas, "drag-end", 0, -4 * height);
    assert_eq!(rows(canvas), [2, 1, 0, 3, 4]);
    let (x, y) = number(1);
    click(canvas, 1, x, y);
    emit_drag(canvas, "drag-begin", x, y);
    assert_eq!(canvas.read_grid(Grid::touched_rows), [0, 1]);
    emit_drag(canvas, "drag-end", 1, 1);
    assert_eq!(selected(canvas), [(at(1, 0), at(1, last))]);

    // Escape gives up.
    drag(canvas, number(1), (0, 2 * height));
    assert!(press_key(
        canvas,
        gdk::Key::Escape,
        gdk::ModifierType::empty()
    ));
    emit_drag(canvas, "drag-end", 0, 2 * height);
    assert_eq!(rows(canvas), [2, 1, 0, 3, 4]);

    // Near the end the others scroll, so that a row can go to any place.
    let scroll = canvas.vadjustment().unwrap();
    let down = canvas.height() - 4 - number(0).1;
    drag(canvas, number(0), (0, down));
    wait_for(|| scroll.value() + scroll.page_size() >= scroll.upper());
    emit_drag(canvas, "drag-end", 0, down);
    assert!(rows(canvas).starts_with(&[1, 0, 3]));
    let end = canvas.read_grid(|grid| grid.cell(at(ROWS - 1, 0)).record.0);
    assert_eq!(end, 2);
    scroll.set_value(0.0);

    move_by_commands(canvas);
    window.close();
}

/// Select by dragging in both directions, also beyond what is in view.
fn select_cells(canvas: &Canvas, middle: impl Fn(u32, usize) -> (i32, i32)) {
    let (from, to) = (middle(1, 1), middle(3, 2));
    let distance = (to.0 - from.0, to.1 - from.1);
    drag(canvas, from, distance);
    assert_eq!(selected(canvas), [(at(1, 1), at(3, 2))]);
    emit_drag(canvas, "drag-update", -canvas.width(), 0);
    assert_eq!(selected(canvas), [(at(1, 0), at(1, 1))]);
    emit_drag(canvas, "drag-end", 0, 0);

    let last = canvas.read_grid(|grid| at(grid.rows() - 1, grid.columns() - 1));
    let beyond = (canvas.width() + 900, canvas.height() + 900);
    drag(canvas, from, beyond);
    wait_for(|| selected(canvas) == [(at(1, 1), last)]);
    emit_drag(canvas, "drag-end", beyond.0, beyond.1);
    for adjustment in [canvas.hadjustment(), canvas.vadjustment()] {
        adjustment.unwrap().set_value(0.0);
    }

    // A double-click edits the cell, also if the pointer moves a little.
    let (x, y) = middle(1, 1);
    click(canvas, 1, x, y);
    click(canvas, 2, x, y);
    emit_drag(canvas, "drag-begin", x, y);
    emit_drag(canvas, "drag-update", distance.0, distance.1);
    assert!(canvas.editor().is_some());
    assert_eq!(selected(canvas), [(at(1, 1), at(1, 1))]);
    emit_drag(canvas, "drag-end", distance.0, distance.1);
    canvas.imp().finish_edit(false);
}

/// The commands move rows by one, from the order that is shown.
fn move_by_commands(canvas: &Canvas) {
    canvas.with_grid(|grid| {
        grid.sort_by_column(0, false);
        grid.sort_by_column(0, false);
        grid.select(at(1, 1), Select::Replace);
    });
    let run = |name: &str| canvas.activate_action(name, None).unwrap();
    run("grid.move-rows-up");
    let first = ROWS - 1;
    let moved = [first - 1, first, first - 2, first - 3, first - 4];
    assert_eq!(rows(canvas), moved);
    assert_eq!(selected(canvas), [(at(0, 1), at(0, 1))]);
    assert!(canvas.read_grid(|grid| grid.sorting().is_empty()));
    run("grid.move-rows-up");
    assert_eq!(rows(canvas), moved, "it is the first one");
    run("grid.move-rows-down");
    assert_eq!(rows(canvas)[..2], [first, first - 1]);
}
