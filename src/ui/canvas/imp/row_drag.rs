//! Selecting whole rows by dragging over them.

use gtk::{gdk, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::{Position, Select};

use super::{Canvas, pixel};

/// The farthest that the rows scroll in one frame.
const FASTEST: i32 = 24;

#[derive(Clone, Copy)]
pub(super) struct Drag {
    /// Where the press was.
    from: i32,
    /// Where the pointer is, once the press has become a drag.
    to: Option<i32>,
}

impl Canvas {
    /// Let dragging over rows select them. The press selects the first one.
    pub(in crate::ui) fn select_by_dragging(&self) {
        let obj = self.obj();
        let drag = gtk::GestureDrag::new();
        drag.set_button(gdk::BUTTON_PRIMARY);
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |gesture, _, y| {
                // A finger scrolls.
                let source = gesture.device().map(|device| device.source());
                if source != Some(gdk::InputSource::Touchscreen) {
                    canvas.imp().press_row(pixel(y));
                }
            }
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, dx, dy| canvas.imp().drag_rows(pixel(dx), pixel(dy))
        ));
        drag.connect_cancel(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, _| canvas.imp().row_drag.set(None)
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, _, _| canvas.imp().row_drag.set(None)
        ));
        obj.add_controller(drag);
    }

    fn press_row(&self, y: i32) {
        let on_row = self.hit_row(y).is_some();
        self.row_drag
            .set(on_row.then_some(Drag { from: y, to: None }));
    }

    fn drag_rows(&self, dx: i32, dy: i32) {
        let Some(Drag { from, to }) = self.row_drag.get() else {
            return;
        };
        let obj = self.obj();
        if to.is_none() {
            if !obj.drag_check_threshold(0, 0, dx, dy) {
                return;
            }
            obj.add_tick_callback(|canvas, _| canvas.imp().scroll_to_row_drag());
        }
        let to = from.saturating_add(dy);
        self.row_drag.set(Some(Drag { from, to: Some(to) }));
        self.select_to(to);
    }

    /// Select the rows from the pressed one to the one at `y`, or to the nearest one in view.
    fn select_to(&self, y: i32) {
        let top = self.row_height();
        let y = y.min(self.obj().height() - 1).max(top);
        let row = {
            let grid = self.grid().borrow();
            let Some(cursor) = grid.cursor() else {
                return;
            };
            let row = self.hit_row(y).unwrap_or(grid.rows() - 1);
            (row != cursor.row).then_some(Position { row, ..cursor })
        };
        if let Some(row) = row {
            self.grid_mut().select(row, Select::Extend);
        }
    }

    /// Scroll on every frame while the pointer is held above or below the rows.
    fn scroll_to_row_drag(&self) -> glib::ControlFlow {
        let Some(Drag { to: Some(y), .. }) = self.row_drag.get() else {
            return glib::ControlFlow::Break;
        };
        let beyond = (y - self.obj().height()).max(0) + (y - self.row_height()).min(0);
        if beyond != 0 {
            let adjustment = self.vertical.get();
            let step = beyond.clamp(-FASTEST, FASTEST);
            adjustment.set_value(adjustment.value() + f64::from(step));
            self.select_to(y);
        }
        glib::ControlFlow::Continue
    }
}
