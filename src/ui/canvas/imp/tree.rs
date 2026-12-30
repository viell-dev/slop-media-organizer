//! Branch controls live in the fixed gutter. Only the text of the first column moves.

use gtk::{gdk, gsk, prelude::*, subclass::prelude::*};
use media_organizer::{
    grid::{Grid, Position, RecordId, Select},
    tr, tr_in,
};

use super::{Canvas, PADDING, row_y, unit};

const ARROW: i32 = 24;
pub(super) const INDENT: i32 = 18;

pub(super) fn arrow_space(grid: &Grid) -> i32 {
    if grid.has_branches() { ARROW } else { 0 }
}

pub(super) fn indent(grid: &Grid, at: Position) -> i32 {
    if at.column == 0 && grid.has_branches() && grid.parent(grid.cell(at).record).is_some() {
        INDENT
    } else {
        0
    }
}

impl Canvas {
    fn mirrored(&self) -> bool {
        self.obj().direction() == gtk::TextDirection::Rtl
    }

    /// The same space for painting, editing and picking. Leave room for an ellipsis.
    pub(super) fn content_bounds(
        &self,
        grid: &Grid,
        at: Position,
        x: i32,
        width: i32,
    ) -> (i32, i32) {
        let inset = indent(grid, at).min((width - 2 * PADDING - 1).max(0));
        let start = if inset > 0 && !self.mirrored() {
            x + inset
        } else {
            x
        };
        (start, width - inset)
    }

    pub(super) fn draw_arrow(
        &self,
        snapshot: &gtk::Snapshot,
        color: &gdk::RGBA,
        y: i32,
        open: bool,
    ) {
        let x = unit(self.gutter() - ARROW / 2);
        let y = unit(y) + unit(self.row_height()) / 2.0;
        let path = gsk::PathBuilder::new();
        if open {
            path.move_to(x - 5.0, y - 2.5);
            path.line_to(x, y + 2.5);
            path.line_to(x + 5.0, y - 2.5);
        } else {
            let offset = if self.mirrored() { -2.5 } else { 2.5 };
            path.move_to(x - offset, y - 5.0);
            path.line_to(x + offset, y);
            path.line_to(x - offset, y + 5.0);
        }
        snapshot.append_stroke(&path.to_path(), &gsk::Stroke::new(2.0), color);
    }

    pub(super) fn arrow_at(&self, x: i32, y: i32) -> Option<(RecordId, bool)> {
        if !(self.gutter() - ARROW..self.gutter()).contains(&x) {
            return None;
        }
        let grid = self.grid();
        let record = grid.record_at(self.hit_row(y)?)?;
        Some((record, grid.is_expanded(record)?))
    }

    pub(super) fn arrow_tip(&self, x: i32, y: i32) -> Option<(String, gdk::Rectangle)> {
        let (record, open) = self.arrow_at(x, y)?;
        let row = self.grid().row_of(record);
        let height = self.row_height();
        let top = row_y(height, row, self.offsets().1);
        let area = gdk::Rectangle::new(self.gutter() - ARROW, top, ARROW, height);
        let keys = match (open == self.mirrored(), self.selects_rows()) {
            // Translators: The arrow key.
            (true, true) => tr_in!("key", "Right"),
            // Translators: The arrow key.
            (false, true) => tr_in!("key", "Left"),
            (true, false) => tr!("Alt+Right"),
            (false, false) => tr!("Alt+Left"),
        };
        let tip = if open {
            tr!("Collapse ({keys})", keys)
        } else {
            tr!("Expand ({keys})", keys)
        };
        Some((tip, area))
    }

    /// A parent takes the arrow that changes its state. On a child the closing arrow
    /// returns to the parent. Other arrows still scroll along a row as in a flat list.
    pub(super) fn branch_key(&self, at: Position, key: gdk::Key) -> bool {
        use gdk::Key;
        let expand = match key {
            Key::Left | Key::KP_Left => self.mirrored(),
            Key::Right | Key::KP_Right => !self.mirrored(),
            _ => return false,
        };
        let grid = self.grid();
        if !grid.has_branches() {
            return false;
        }
        let Some(record) = grid.record_at(at.row) else {
            return false;
        };
        if grid.is_expanded(record) == Some(!expand) {
            drop(grid);
            self.expand(Some(record), expand);
        } else if !expand && let Some(parent) = grid.parent(record) {
            let row = grid.row_of(parent);
            drop(grid);
            self.grid_mut()
                .select(Position { row, ..at }, Select::Replace);
            self.reveal_cursor();
        } else {
            return false;
        }
        true
    }

    pub(super) fn expand(&self, parent: Option<RecordId>, open: bool) {
        if !self.finish_edit(true) {
            return;
        }
        self.kept_press.set(None);
        self.stop_row_drag();
        let changed = self.with_grid(|grid| match parent {
            Some(record) => grid.set_expanded(record, open),
            None => grid.set_all_expanded(open),
        });
        if changed {
            self.discard_pastes(Some(tr!(
                "Paste discarded because the visible rows changed"
            )));
        } else if open && self.grid().has_closed_branches() {
            let message =
                tr!("Cannot expand beyond one million visible rows. Filter the list first.");
            self.report(message);
            crate::ui::announce(&*self.obj(), message);
        }
    }
}
