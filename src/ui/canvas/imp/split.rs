//! Cells that are split into names and the text between them: how they look, and the button that
//! opens their [dialog].

mod dialog;

use std::cell::RefCell;

use gtk::{glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};
use slop_media_organizer::{
    folder::splitting::{self, Rules, Splitter},
    grid::{CellId, Grid, Position},
    tags::Split,
};

use super::{Canvas, pixel, style::Palette, unit};
use crate::ui::editor::count;

/// The width of the button in a cell, and that of its icon.
const BUTTON: i32 = 26;
const ICON: i32 = 16;

/// How opaque the text between names is.
const JOINER_ALPHA: u16 = u16::MAX / 10 * 7;

/// Has a name stay whole from now on, or says why it cannot.
type KeepWhole = Box<dyn Fn(&str) -> Result<(), String>>;

/// How cells are split.
#[derive(Default)]
pub(in crate::ui) struct Splitting {
    pub(in crate::ui) rules: RefCell<Rules>,
    /// Keeps a name that the user no longer wants to be split, which is up to the canvas's owner.
    pub(in crate::ui) keep_whole: RefCell<Option<KeepWhole>>,
}

impl Canvas {
    /// Open the dialog for the cell at the cursor.
    pub(super) fn split_cell(&self) {
        let grid = self.grid().borrow();
        let Some(cell) = grid.cursor().map(|cursor| grid.cell(cursor)) else {
            return;
        };
        if grid.can_split(cell) {
            drop(grid);
            self.reveal_cursor();
            self.report("");
            return dialog::open(self, cell);
        }
        let reason = if grid.has_splits(cell.field) {
            "This cell is read-only"
        } else {
            "Only artists, album artists and their sort orders can be split"
        };
        self.obj().error_bell();
        self.report(reason);
    }

    /// Split the selected cells by the best guess for each.
    pub(super) fn split_selected(&self) {
        let outcome = {
            let rules = self.splitting.rules.borrow();
            let splitter = Splitter::new(&rules);
            splitting::split_selected(&mut self.grid_mut(), &splitter)
        };
        let split = match outcome.split {
            0 => "No cells split".to_owned(),
            split => format!("{} split", count(split, "cell", "cells")),
        };
        let message = if outcome.several > 0 {
            let several = count(outcome.several, "cell", "cells");
            format!("{split}. {several} with separate values skipped, as these need the dialog")
        } else {
            split
        };
        self.report(message);
    }

    /// Follow the pointer, as the cell below it has a button if it can be split.
    pub(super) fn install_split_button(&self) {
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(glib::clone!(
            #[weak(rename_to = canvas)]
            self.obj(),
            move |_, x, y| canvas.imp().point_at(Some((pixel(x), pixel(y))))
        ));
        motion.connect_leave(glib::clone!(
            #[weak(rename_to = canvas)]
            self.obj(),
            move |_| canvas.imp().point_at(None)
        ));
        self.obj().add_controller(motion);
    }

    fn point_at(&self, pointer: Option<(i32, i32)>) {
        let shown = || (self.pointed_split(), self.pointed_button());
        let before = shown();
        self.pointer.set(pointer);
        if shown() != before {
            self.obj().queue_draw();
        }
    }

    /// The cell below the pointer, if it has a button.
    pub(super) fn pointed_split(&self) -> Option<Position> {
        let (x, y) = self.pointer.get()?;
        self.split_at(x, y).map(|(position, _)| position)
    }

    fn pointed_button(&self) -> Option<Position> {
        let (x, y) = self.pointer.get()?;
        self.split_button_at(x, y)
    }

    /// The cell at a point that can be split, and whether the point is at its button.
    fn split_at(&self, x: i32, y: i32) -> Option<(Position, bool)> {
        let row = self.hit_row(y)?;
        let (column, left, width) = self.hit_column(x)?;
        let position = Position { row, column };
        let grid = self.grid().borrow();
        let splits = has_button(&grid, grid.cell(position), width);
        splits.then_some((position, x >= left + width - BUTTON))
    }

    /// The cell whose button is at a point.
    pub(super) fn split_button_at(&self, x: i32, y: i32) -> Option<Position> {
        let (position, on_button) = self.split_at(x, y)?;
        on_button.then_some(position)
    }

    /// Draw the button of a cell with these bounds, and return the width that is left for text.
    pub(super) fn draw_split_button(
        &self,
        snapshot: &gtk::Snapshot,
        palette: &Palette,
        position: Position,
        (x, y, width, height): (i32, i32, i32, i32),
    ) -> i32 {
        let left = x + width - BUTTON;
        // It is a bit higher than wide, as the cell is.
        let (beside, above) = (2.0, 4.0);
        let area = graphene::Rect::new(
            unit(left) + beside,
            unit(y) + above,
            unit(BUTTON) - 2.0 * beside,
            unit(height) - 2.0 * above,
        );
        let shape = gsk::RoundedRect::from_rect(area, 4.0);
        snapshot.push_rounded_clip(&shape);
        snapshot.append_color(&palette.header, &area);
        if self.pointed_button() == Some(position) {
            snapshot.append_color(&palette.selection, &area);
        }
        snapshot.pop();
        snapshot.append_border(&shape, &[1.0; 4], &[palette.line; 4]);
        let obj = self.obj();
        let icon = gtk::IconTheme::for_display(&obj.display()).lookup_icon(
            "view-list-symbolic",
            &[],
            ICON,
            obj.scale_factor(),
            obj.direction(),
            gtk::IconLookupFlags::FORCE_SYMBOLIC,
        );
        let size = f64::from(ICON);
        snapshot.save();
        snapshot.translate(&graphene::Point::new(
            unit(left + (BUTTON - ICON) / 2),
            unit(y + (height - ICON) / 2),
        ));
        icon.snapshot_symbolic(snapshot, size, size, &[obj.color()]);
        snapshot.restore();
        width - BUTTON
    }
}

/// The space that a button takes from the text of a cell.
pub(super) fn button_width(grid: &Grid, cell: CellId) -> i32 {
    if grid.can_split(cell) { BUTTON } else { 0 }
}

/// Whether a cell of this width can be split and has room for the button that does.
pub(super) fn has_button(grid: &Grid, cell: CellId, width: i32) -> bool {
    width >= 2 * BUTTON && grid.can_split(cell)
}

/// How the text of a split looks, in which the text between the names is set apart.
pub(super) fn joiners(split: Split<'_>) -> pango::AttrList {
    let attributes = pango::AttrList::new();
    let mut start = 0;
    for (index, part) in split.parts().enumerate() {
        let end = start + u32::try_from(part.len()).expect("a text fits in a layout");
        if index % 2 == 0 && start < end {
            let italic: pango::Attribute = pango::AttrInt::new_style(pango::Style::Italic).upcast();
            let lighter = pango::AttrInt::new_foreground_alpha(JOINER_ALPHA).upcast();
            for mut attribute in [italic, lighter] {
                attribute.set_start_index(start);
                attribute.set_end_index(end);
                attributes.insert(attribute);
            }
        }
        start = end;
    }
    attributes
}

#[cfg(test)]
pub(super) mod tests;
