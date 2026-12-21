//! The button at the right of a cell, for splitting names or choosing release words.

use gtk::{glib, graphene, gsk, prelude::*, subclass::prelude::*};
use slop_media_organizer::{
    folder::release,
    grid::{CellId, Grid, Position, Select},
};

use super::{Canvas, pixel, style::Palette, unit};

/// The width of the button in a cell, and that of its icon.
const BUTTON: i32 = 26;
const ICON: i32 = 16;

impl Canvas {
    /// A click acts on the pointed cell. Alt+Down acts on the cursor.
    pub(super) fn open_button(&self, at: Position) {
        let grid = self.grid().borrow();
        let choose = release::tag(&grid, grid.field(at.column)).is_some();
        let select = if choose {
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
        let grid = self.grid().borrow();
        has_button(&grid, grid.cell(position), width)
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
    if (grid.has_splits(cell.field) || release::tag(grid, cell.field).is_some())
        && grid.editable(cell)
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
