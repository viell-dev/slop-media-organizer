//! Reuse a row of non-interactive GTK children per viewport slot. The canvas
//! owns painting, picking and keyboard focus. Only the editor takes focus.
use std::fmt::Write;

use gtk::{
    AccessibleRole as Role,
    accessible::{Property, Relation, State},
    prelude::*,
    subclass::prelude::*,
};
use slop_media_organizer::grid::{Grid, Position};

use super::{Canvas, Viewport, column_heading, row_number, row_y, translation, visible_rows};

pub(super) struct Row {
    widget: gtk::Box,
    cells: Vec<gtk::Box>,
}

impl Drop for Row {
    fn drop(&mut self) {
        self.widget.unparent();
    }
}

fn node(role: Role) -> gtk::Box {
    gtk::Box::builder()
        .accessible_role(role)
        .can_target(false)
        .build()
}

impl Row {
    fn new(canvas: &super::Widget, columns: usize, header: bool) -> Self {
        let widget = node(Role::Row);
        widget.set_layout_manager(None::<gtk::LayoutManager>);
        if header {
            widget.update_property(&[Property::Label("Column headers")]);
        }
        widget.set_parent(canvas);
        let cells = (0..columns)
            .map(|column| {
                let cell = node(if header {
                    Role::ColumnHeader
                } else {
                    Role::GridCell
                });
                cell.update_relation(&[Relation::ColIndex(i32::try_from(column + 1).unwrap())]);
                cell.set_parent(&widget);
                cell
            })
            .collect();
        Self { widget, cells }
    }
}

// AT-SPI backends may omit the grid's integer relations and active descendant.
// Keep the same information in the description, including offscreen ranges.
pub(super) fn description(grid: &Grid) -> String {
    let mut text = format!("{} rows, {} columns", grid.rows(), grid.columns());
    if let Some(cursor) = grid.cursor() {
        write!(
            text,
            ". Cursor at row {}, column {} ({}), {}. Selected",
            cursor.row + 1,
            cursor.column + 1,
            grid.title(grid.field(cursor.column)),
            grid.text(cursor)
        )
        .unwrap();
        for (first, last) in grid.selected_ranges() {
            write!(text, " row {}, column {}", first.row + 1, first.column + 1).unwrap();
            if first != last {
                write!(
                    text,
                    " through row {}, column {}",
                    last.row + 1,
                    last.column + 1
                )
                .unwrap();
            }
            text.push('.');
        }
    }
    text
}

impl Canvas {
    pub(super) fn sync_accessibility(&self) {
        let canvas = self.obj();
        let grid = self.grid().borrow();
        let area = Viewport::new(&canvas);
        let height = self.row_height();
        let (left, top) = self.offsets();
        let columns = self.columns(&grid);
        let visible = visible_rows(height, top, area.body_height, grid.rows());
        let extra = grid
            .cursor()
            .map(|pos| pos.row)
            .filter(|row| !visible.contains(row));
        let mut rows = self.accessible_rows.borrow_mut();
        if rows
            .first()
            .is_some_and(|r| r.cells.len() != grid.columns())
        {
            rows.clear();
        }
        let count = 1 + visible.len() + usize::from(extra.is_some());
        rows.truncate(count);
        while rows.len() < count {
            let row = Row::new(&canvas, grid.columns(), rows.is_empty());
            rows.push(row);
        }
        canvas.update_property(&[Property::Description(&description(&grid))]);
        if grid.cursor().is_none() {
            canvas.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
        }
        let indices = std::iter::once(None).chain(visible.chain(extra).map(Some));
        for (row, index) in rows.iter().zip(indices) {
            let y = index.map_or(0, |r| row_y(height, r, top));
            row.widget
                .allocate(area.width, height, -1, Some(translation(0, y)));
            if let Some(r) = index {
                row.widget
                    .update_relation(&[Relation::RowIndex(row_number(r) + 1)]);
                row.widget
                    .update_property(&[Property::Label(&format!("Row {}", r + 1))]);
            }
            for (column, cell) in row.cells.iter().enumerate() {
                let (x, width) = columns.bounds(column, left);
                cell.allocate(width, height, -1, Some(translation(x, 0)));
                let Some(r) = index else {
                    cell.update_property(&[Property::Label(&column_heading(&grid, column))]);
                    continue;
                };
                let pos = Position { row: r, column };
                cell.update_relation(&[Relation::RowIndex(row_number(r) + 1)]);
                let title = grid.title(grid.field(column));
                cell.update_property(&[
                    Property::Label(&format!("{title}, row {}, {}", r + 1, grid.text(pos))),
                    Property::ReadOnly(!grid.editable(grid.cell(pos))),
                ]);
                cell.update_state(&[State::Selected(Some(grid.is_selected(pos)))]);
                if Some(pos) == grid.cursor() {
                    canvas.update_relation(&[Relation::ActiveDescendant(cell.upcast_ref())]);
                }
            }
        }
    }
}
