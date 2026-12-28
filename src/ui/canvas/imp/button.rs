//! The button at the right of a cell, for splitting names, choosing release words or editing lyrics.

use gtk::{glib, graphene, gsk, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::{release, values},
    grid::{CellId, Grid, Position, Select, Symbols},
};

use super::{Canvas, pixel, style::Palette, unit};
use crate::ui::icons::{Icon, SIZE};

/// The width of the button in a cell, and that of its icon.
const BUTTON: i32 = 26;
const ICON: i32 = 14;

impl Canvas {
    /// A click acts on the pointed cell. Alt+Down acts on the cursor.
    pub(super) fn open_button(&self, at: Position) {
        let grid = self.grid();
        let field = grid.field(at.column);
        let choose = release::tag(&grid, field).is_some();
        let has_lines = grid.has_lines(field);
        let has_pictures = grid.symbols(field) == Some(Symbols::Picture);
        let select = if choose || has_lines || has_pictures {
            !grid.is_selected(at)
        } else {
            grid.cursor() != Some(at)
        };
        drop(grid);
        if select {
            self.grid_mut().select(at, Select::Replace);
        }
        if choose {
            self.choose_at(at);
        } else if has_lines {
            self.edit_lyrics(at);
        } else if has_pictures {
            self.edit_pictures();
        } else {
            self.split_cell();
        }
    }

    /// Follow the pointer, as the cell below it has a button if it offers a choice.
    pub(super) fn install_cell_button(&self) {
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

    pub(super) fn point_at(&self, pointer: Option<(i32, i32)>) {
        let shown = || (self.pointed_cell(), self.pointed_button());
        let before = shown();
        self.pointer.set(pointer);
        if shown() != before {
            self.obj().queue_draw();
        }
    }

    /// The cell below the pointer, if it has a button.
    pub(super) fn pointed_cell(&self) -> Option<Position> {
        let (x, y) = self.pointer.get()?;
        self.button_hit(x, y).map(|(position, _)| position)
    }

    pub(super) fn pointed_button(&self) -> Option<Position> {
        let (x, y) = self.pointer.get()?;
        self.cell_button_at(x, y)
    }

    /// The cell at a point that has a button, and whether the point is at its button.
    fn button_hit(&self, x: i32, y: i32) -> Option<(Position, bool)> {
        let row = self.hit_row(y)?;
        let (column, left, width) = self.hit_column(x)?;
        let position = Position { row, column };
        let grid = self.grid();
        has_button(
            &grid,
            grid.cell(position),
            width - super::tree::indent(&grid, position),
        )
        .then_some((position, x >= left + width - BUTTON))
    }

    /// The cell whose button is at a point.
    pub(super) fn cell_button_at(&self, x: i32, y: i32) -> Option<Position> {
        let (position, on_button) = self.button_hit(x, y)?;
        on_button.then_some(position)
    }

    /// Draw the button of a cell with these bounds, and return the width that is left for text.
    pub(super) fn draw_cell_button(
        &self,
        snapshot: &gtk::Snapshot,
        palette: &Palette,
        position: Position,
        (x, y, width, height): (i32, i32, i32, i32),
    ) -> i32 {
        let left = x + width - BUTTON;
        let (beside, above) = (2.0, 2.0);
        let area = graphene::Rect::new(
            unit(left) + beside,
            unit(y) + above,
            unit(BUTTON) - 2.0 * beside,
            unit(height) - 2.0 * above,
        );
        let shape = gsk::RoundedRect::from_rect(area, 0.0);
        snapshot.push_rounded_clip(&shape);
        snapshot.append_color(&palette.header, &area);
        if self.pointed_button() == Some(position) {
            snapshot.append_color(&palette.selection.color, &area);
        }
        snapshot.pop();
        snapshot.append_border(&shape, &[1.0; 4], &[palette.line; 4]);
        snapshot.save();
        snapshot.translate(&graphene::Point::new(
            unit(left + (BUTTON - ICON) / 2),
            unit(y + (height - ICON) / 2),
        ));
        let scale = unit(ICON) / unit(SIZE);
        snapshot.scale(scale, scale);
        Icon::Choices.draw(snapshot.upcast_ref(), &self.obj().color());
        snapshot.restore();
        width - BUTTON
    }
}

/// The space that a button takes from the text of a cell.
pub(super) fn button_width(grid: &Grid, cell: CellId) -> i32 {
    let field = cell.field;
    let has_choice = release::tag(grid, field).is_some();
    if (grid.has_splits(field) || has_choice || grid.has_lines(field)) && grid.editable(cell)
        || values::available(grid, cell)
    {
        BUTTON
    } else {
        0
    }
}

/// Whether a cell has a button and room for it.
pub(super) fn has_button(grid: &Grid, cell: CellId, width: i32) -> bool {
    width >= 2 * BUTTON && button_width(grid, cell) > 0
}
