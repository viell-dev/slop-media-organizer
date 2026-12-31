//! Keep visible data rows in a ring of non-interactive GTK children. The canvas
//! owns painting, picking and keyboard focus. Only the editor takes focus.
use std::borrow::Cow;

use gtk::{
    AccessibleRole as Role,
    accessible::{Property, Relation, State},
    prelude::*,
    subclass::prelude::*,
};
use media_organizer::{
    folder::splitting::split,
    grid::{Grid, Position},
    tags::Split,
    tr, tr_count,
};

use super::{
    Canvas, Viewport, heading_with, row_number, row_y, spoken_title, translation, visible_rows,
};
use crate::ui::announce;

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
            widget.update_property(&[Property::Label(tr!("Column headers"))]);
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
    let row = row_number(pos.row) + 1;
    let cell = grid.cell(pos);
    let place = if grid.has_branches() {
        grid.row_label(pos.row)
    } else {
        row.to_string()
    };
    let place = tr!(
        // Translators: A screen reader says this about a cell, followed by its value.
        "{title}, row {row}",
        title = spoken_title(grid, grid.field(pos.column)),
        row = place
    );
    let value = match grid.stand_in(cell) {
        Some(name) => tr!(
            // Translators: {name} is what an empty cell shows instead, such as the name of a file.
            "empty, {name}",
            name
        )
        .into(),
        None => grid.preview(cell),
    };
    let mut parts: Vec<Cow<str>> = vec![place.into(), value];
    if grid.is_pending(cell) {
        parts.push(tr!("unsaved").into());
    }
    if let Some(split) = split(grid, cell).as_deref().and_then(Split::new) {
        let names: Vec<_> = split.names().collect();
        parts.push(tr!("split into {names}", names = names.join("; ")).into());
    }
    if grid.has_branches() {
        if grid.parent(cell.record).is_some() {
            parts.push(tr!("level 2").into());
        } else {
            parts.push(tr!("level 1").into());
            if let Some(open) = grid.is_expanded(cell.record) {
                parts.push(if open {
                    // Translators: Said about a row by a screen reader.
                    tr!("expanded").into()
                } else {
                    // Translators: Said about a row by a screen reader.
                    tr!("collapsed").into()
                });
            }
        }
    } else {
        let place = grid.place(pos.row);
        if place != pos.row {
            // The row is shown with this number instead.
            parts.push(tr!("number {number}", number = place + 1).into());
        }
    }
    if grid.subdued(cell) {
        parts.push(tr!("inherited from parent").into());
    }
    if let Some(mark) = grid.mark(pos.row) {
        parts.push(mark.meaning.into());
    }
    if let Some(reason) = grid.invalid_reason(cell) {
        // Translators: {reason} is a sentence that says why the value cannot be saved.
        parts.push(tr!("invalid. {reason}", reason).into());
    }
    let mut label = parts.join(", ");
    if let Some(hint) = crate::ui::cells::tempo::hint(grid, cell) {
        label.extend([". ", hint]);
    }
    if let Some(remark) = grid.remark(cell) {
        label.extend([". ", &*remark]);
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
    expanded: Option<bool>,
    /// Cell ranges, which are few. A row selection is compared by its revision instead, since
    /// listing every selected row would grow with the selection.
    ranges: Vec<(Position, Position)>,
    revision: u64,
}

impl Navigation {
    fn expanded(grid: &Grid) -> Option<bool> {
        grid.is_expanded(grid.record_at(grid.cursor()?.row)?)
    }

    pub(super) fn new(grid: &Grid) -> Self {
        Self {
            cursor: grid.cursor(),
            expanded: Self::expanded(grid),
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
        if !changed && grid.cursor() == self.cursor && Self::expanded(grid) == self.expanded {
            return None;
        }
        *self = Self::new(grid);
        let text = cell_data(grid, self.cursor?).label;
        if !changed {
            return Some(text);
        }
        if grid.selects_rows() {
            return Some(tr_count!(
                // Translators: {cell} is what a screen reader says about a cell.
                "{cell}. {rows} row selected.",
                "{cell}. {rows} rows selected.",
                rows = grid.selected_count(),
                cell = text
            ));
        }
        let cells = self.ranges.iter().map(|&(first, last)| {
            let (row, column) = (grid.row_label(first.row), first.column + 1);
            if first == last {
                return tr!("row {row}, column {column}", row, column);
            }
            tr!(
                "row {row}, column {column} through row {last_row}, column {last_column}",
                row,
                column,
                last_row = grid.row_label(last.row),
                last_column = last.column + 1
            )
        });
        let cells = cells.collect::<Vec<_>>().join("; ");
        Some(tr!(
            // Translators: {cell} is what a screen reader says about a cell. {cells} is a list such
            // as “row 1, column 2; row 3, column 2 through row 5, column 4”.
            "{cell}. Selected {cells}.",
            cell = text,
            cells
        ))
    }
}

impl Canvas {
    pub(super) fn sync_accessibility(&self) {
        let canvas = self.obj();
        let grid = self.grid();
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
        if let Some(text) = self.navigation.borrow_mut().update(&grid) {
            announce(&*canvas, &text);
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
            let revision = Some(self.cells.revision());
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
                        Property::Label(&heading_with(&grid, column, spoken_title)),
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
                    let record = grid.cell(pos).record;
                    if grid.has_branches() {
                        let level = if grid.parent(record).is_some() { 2 } else { 1 };
                        row.widget.update_property(&[
                            Property::Label(&tr!("Row {row}", row = grid.row_label(r))),
                            Property::Level(level),
                        ]);
                    } else {
                        row.widget.reset_property(gtk::AccessibleProperty::Level);
                        row.widget
                            .update_property(&[Property::Label(&tr!("Row {row}", row = data.row))]);
                    }
                    if let Some(open) = grid.is_expanded(record) {
                        row.widget.update_state(&[State::Expanded(Some(open))]);
                    } else {
                        row.widget.reset_state(gtk::AccessibleState::Expanded);
                    }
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
