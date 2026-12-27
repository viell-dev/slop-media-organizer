//! Keep visible data rows in a ring of non-interactive GTK children. The canvas
//! owns painting, picking and keyboard focus. Only the editor takes focus.
use std::fmt::Write;

use gtk::{
    AccessibleRole as Role,
    accessible::{Property, Relation, State},
    prelude::*,
    subclass::prelude::*,
};
use slop_media_organizer::{
    grid::{Grid, Position},
    tags::Split,
};

use super::{Canvas, Viewport, column_heading, row_number, row_y, translation, visible_rows};

pub(super) struct Row {
    pub(super) widget: gtk::Box,
    pub(super) index: Option<u32>,
    pub(super) revision: Option<u64>,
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
        // Allocate cells by hand. GtkBox still unparents them on dispose
        // even without its usual layout manager.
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
                cell.update_relation(&[Relation::ColIndex(
                    i32::try_from(column + 1).expect("column fits GTK relations"),
                )]);
                cell.set_parent(&widget);
                cell
            })
            .collect();
        Self {
            widget,
            cells,
            index: None,
            revision: None,
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) struct CellData {
    pub(super) label: String,
    pub(super) row: i32,
    pub(super) selected: bool,
    pub(super) read_only: bool,
}

pub(super) fn cell_data(grid: &Grid, pos: Position) -> CellData {
    let title = grid.title(grid.field(pos.column));
    let row = row_number(pos.row) + 1;
    let cell = grid.cell(pos);
    let unsaved = if grid.is_pending(cell) {
        ", unsaved"
    } else {
        ""
    };
    let mut label = format!("{title}, row {row}, {}{unsaved}", grid.value(cell));
    if let Some(stand_in) = grid.stand_in(cell) {
        let _ = write!(label, "empty, {stand_in}");
    }
    if let Some(split) = grid.split(cell).as_deref().and_then(Split::new) {
        let names: Vec<_> = split.names().collect();
        let _ = write!(label, ", split into {}", names.join("; "));
    }
    let place = grid.place(pos.row);
    if place != pos.row {
        // The row is shown with this number instead.
        let _ = write!(label, ", number {}", place + 1);
    }
    if let Some(mark) = grid.mark(pos.row) {
        let _ = write!(label, ", {}", mark.meaning);
    }
    if let Some(reason) = grid.invalid_reason(cell) {
        let _ = write!(label, ", invalid. {reason}");
    }
    if let Some(remark) = grid.remark(cell) {
        let _ = write!(label, ". {remark}");
    }
    CellData {
        label,
        row,
        selected: grid.is_selected(pos),
        read_only: !grid.editable(cell),
    }
}

#[derive(Default)]
pub(super) struct Navigation {
    cursor: Option<Position>,
    /// Cell ranges, which are few. A row selection is compared by its revision instead, since
    /// listing every selected row would grow with the selection.
    ranges: Vec<(Position, Position)>,
    revision: u64,
}

impl Navigation {
    pub(super) fn new(grid: &Grid) -> Self {
        Self {
            cursor: grid.cursor(),
            ranges: grid.selected_ranges().collect(),
            revision: grid.selection_revision(),
        }
    }

    // One message per allocation, even when both cursor and selection moved.
    pub(super) fn update(&mut self, grid: &Grid) -> Option<String> {
        let changed = if grid.selects_rows() {
            grid.selection_revision() != self.revision
        } else {
            !grid.selected_ranges().eq(self.ranges.iter().copied())
        };
        if !changed && grid.cursor() == self.cursor {
            return None;
        }
        *self = Self::new(grid);
        let mut text = cell_data(grid, self.cursor?).label;
        if !changed {
            return Some(text);
        }
        if grid.selects_rows() {
            let selected = grid.selected_count();
            let rows = if selected == 1 { "row" } else { "rows" };
            write!(text, ". {selected} {rows} selected.").expect("write to String");
            return Some(text);
        }
        text.push_str(". Selected");
        for &(first, last) in &self.ranges {
            write!(text, " row {}, column {}", first.row + 1, first.column + 1)
                .expect("write to String");
            if first != last {
                write!(
                    text,
                    " through row {}, column {}",
                    last.row + 1,
                    last.column + 1
                )
                .expect("write to String");
            }
            text.push('.');
        }
        Some(text)
    }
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
        // A partially visible row at each edge, plus a separate header and
        // offscreen cursor. Fractional scrolling never resizes the pool.
        let capacity =
            usize::try_from(area.body_height / height + 2).expect("positive viewport capacity");
        if rows.len() != capacity + 2 || rows[0].cells.len() != grid.columns() {
            rows.clear();
            rows.extend((0..capacity + 2).map(|i| Row::new(&canvas, grid.columns(), i == 0)));
        }
        // GTK 4.24.1 calls a null announce vfunc on its test backend.
        // Keep computing navigation changes there and skip only delivery.
        if let Some(text) = self.navigation.borrow_mut().update(&grid)
            && std::env::var_os("GTK_A11Y").as_deref() != Some(std::ffi::OsStr::new("test"))
        {
            canvas.announce(&text, gtk::AccessibleAnnouncementPriority::Medium);
        }
        if grid.cursor().is_none() {
            canvas.reset_relation(gtk::AccessibleRelation::ActiveDescendant);
        }
        // Each visible row r keeps entry r % capacity across scrolls.
        let start = visible.start as usize % capacity;
        let mut visible = visible;
        for slot in 0..capacity + 2 {
            let (row, index) = match slot {
                0 => (&mut rows[0], None),
                n if n > capacity => (&mut rows[n], extra),
                n => (&mut rows[1 + (start + n - 1) % capacity], visible.next()),
            };
            let shown = slot == 0 || index.is_some();
            row.widget.set_visible(shown);
            if !shown {
                row.index = None;
                continue;
            }
            let y = index.map_or(0, |r| row_y(height, r, top));
            row.widget
                .allocate(area.width, height, -1, Some(translation(0, y)));
            let revision = Some(self.grid_revision.get());
            let update = row.index != index || row.revision != revision;
            row.index = index;
            row.revision = revision;
            for (column, cell) in row.cells.iter().enumerate() {
                let (x, width) = columns.bounds(column, left);
                cell.allocate(width, height, -1, Some(translation(x, 0)));
                if !update {
                    continue;
                }
                let Some(r) = index else {
                    cell.update_property(&[
                        Property::Label(&column_heading(&grid, column)),
                        Property::ReadOnly(
                            grid.selects_rows() || grid.read_only_field(grid.field(column)),
                        ),
                    ]);
                    continue;
                };
                let pos = Position { row: r, column };
                let data = cell_data(&grid, pos);
                if column == 0 {
                    row.widget.update_relation(&[Relation::RowIndex(data.row)]);
                    row.widget
                        .update_property(&[Property::Label(&format!("Row {}", data.row))]);
                }
                cell.update_property(&[
                    Property::Label(&data.label),
                    Property::ReadOnly(data.read_only),
                ]);
                cell.update_state(&[State::Selected(Some(data.selected))]);
                if Some(pos) == grid.cursor() {
                    canvas.update_relation(&[Relation::ActiveDescendant(cell.upcast_ref())]);
                }
            }
        }
    }
}
