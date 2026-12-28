//! Dragging over rows and cells, which selects them or moves the selected rows.
//!
//! In the tag editor, cells are selected and rows are moved by their numbers. In a list of whole
//! rows, it is either of the two wherever the row is pressed, depending on what the list is for.

use gtk::{gdk, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    grid::{Position, Select},
    reorder::To,
};

use super::{Canvas, Palette, Viewport, pixel, rect, row_y};

/// The farthest that the rows and columns scroll in one frame.
const FASTEST: i32 = 24;

/// How close to the first and the last row in view moved rows scroll the others.
const SCROLL_ZONE: i32 = 24;

#[derive(Clone, Copy)]
pub(super) struct Drag {
    /// Where the press was.
    from: (i32, i32),
    /// Where the pointer is, once the press has become a drag.
    to: Option<(i32, i32)>,
    does: Does,
}

/// What a drag does.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Does {
    /// Selects from the pressed row or cell to the one at the pointer.
    Select,
    /// Moves the selected rows. If they are next to each other, these are the first of them and
    /// the one after the last.
    Move(Option<(u32, u32)>),
}

impl Canvas {
    pub(super) fn install_row_drag(&self) {
        let obj = self.obj();
        let drag = gtk::GestureDrag::new();
        drag.set_button(gdk::BUTTON_PRIMARY);
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |gesture, x, y| {
                // A finger scrolls.
                let source = gesture.device().map(|device| device.source());
                if source != Some(gdk::InputSource::Touchscreen) {
                    canvas.imp().press_row(pixel(x), pixel(y));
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
            move |_, _| {
                canvas.imp().kept_press.set(None);
                canvas.imp().stop_row_drag();
            }
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, _, _| canvas.imp().release_row()
        ));
        obj.add_controller(drag);
    }

    /// Whether a press at this point can move rows.
    fn moves_rows(&self, x: i32, y: i32) -> bool {
        let on_number = || x < self.gutter() && !self.selects_rows();
        self.hit_row(y).is_some() && (self.rows_dropped.borrow().is_some() || on_number())
    }

    /// Whether a plain press at this point leaves the selection as it is until the button is
    /// released, as it can be the start of moving all selected rows.
    pub(super) fn keeps_selection(&self, x: i32, y: i32) -> bool {
        let row = self.hit_row(y).filter(|_| self.moves_rows(x, y));
        row.is_some_and(|row| self.grid().borrow().is_row_selected(row))
    }

    fn press_row(&self, x: i32, y: i32) {
        let does = if self.in_editor(x, y)
            || self.arrow_at(x, y).is_some()
            || self.cell_button_at(x, y).is_some()
            || self.picture_at(x, y).is_some()
        {
            None
        } else if self.moves_rows(x, y) {
            Some(Does::Move(None))
        } else {
            let on_row = self.selects_rows() || self.hit_column(x).is_some();
            (on_row && self.hit_row(y).is_some()).then_some(Does::Select)
        };
        self.row_drag.set(does.map(|does| Drag {
            from: (x, y),
            to: None,
            does,
        }));
    }

    fn drag_rows(&self, dx: i32, dy: i32) {
        let Some(mut drag) = self.row_drag.get() else {
            return;
        };
        let obj = self.obj();
        if drag.to.is_none() {
            if !obj.drag_check_threshold(0, 0, dx, dy) {
                return;
            }
            self.kept_press.set(None);
            // A double-click has opened the cell, or the press took the row out of the selection.
            let stays = match &mut drag.does {
                Does::Select => self.editor.borrow().is_none(),
                Does::Move(span) => {
                    let grid = self.grid().borrow();
                    let rows = grid.touched_rows();
                    let together = rows.array_windows().all(|[row, next]| row + 1 == *next);
                    let ends = rows.first().zip(rows.last()).filter(|_| together);
                    *span = ends.map(|(first, last)| (*first, last + 1));
                    let row = self.hit_row(drag.from.1);
                    row.is_some_and(|row| grid.is_row_selected(row))
                }
            };
            if !stays {
                self.row_drag.set(None);
                return;
            }
            obj.add_tick_callback(|canvas, _| canvas.imp().scroll_to_row_drag());
        }
        let (x, y) = drag.from;
        let to = (x.saturating_add(dx), y.saturating_add(dy));
        drag.to = Some(to);
        self.row_drag.set(Some(drag));
        if drag.does == Does::Select {
            self.select_to(to);
        } else {
            obj.set_cursor_from_name(Some("grabbing"));
            obj.queue_draw();
        }
    }

    /// Whether rows are being moved.
    pub(super) fn is_moving_rows(&self) -> bool {
        let drag = self.row_drag.get();
        drag.is_some_and(|drag| drag.to.is_some() && drag.does != Does::Select)
    }

    /// Forget the drag, which leaves the rows where they are.
    pub(in crate::ui) fn stop_row_drag(&self) {
        if self.is_moving_rows() {
            self.obj().set_cursor(None);
            self.obj().queue_draw();
        }
        self.row_drag.set(None);
    }

    /// Move the rows that were dragged. A press that did not become a drag selects its row now.
    fn release_row(&self) {
        if let Some((x, y)) = self.kept_press.take() {
            self.select_hit(x, y, Select::Replace);
        }
        let gap = self.gap();
        self.stop_row_drag();
        if let Some(gap) = gap {
            let to = To::Gap(gap as usize);
            match &*self.rows_dropped.borrow() {
                Some(dropped) => dropped(to),
                None => {
                    self.grid_mut().move_rows(to);
                }
            }
        }
    }

    /// How many rows are above the place where the moved ones go, if they are being moved and it is
    /// another place.
    fn gap(&self) -> Option<u32> {
        let Drag {
            to: Some((_, y)),
            does: Does::Move(span),
            ..
        } = self.row_drag.get()?
        else {
            return None;
        };
        let height = i64::from(self.row_height());
        let y = i64::from(y) - height + i64::from(self.offsets().1);
        let rows = i64::from(self.grid().borrow().rows());
        let gap = ((y + height / 2) / height).clamp(0, rows);
        let gap = u32::try_from(gap).expect("it is one of the rows");
        let stays = span.is_some_and(|(first, end)| (first..=end).contains(&gap));
        (!stays).then_some(gap)
    }

    /// Draw a line where the moved rows would go.
    pub(super) fn draw_gap(&self, snapshot: &gtk::Snapshot, palette: &Palette, area: &Viewport) {
        let Some(gap) = self.gap() else {
            return;
        };
        let height = self.row_height();
        let y = row_y(height, gap, self.offsets().1);
        snapshot.push_clip(&rect(0, height - 2, area.width, area.body_height + 2));
        snapshot.append_color(&palette.cursor, &rect(0, y - 2, area.width, 3));
        snapshot.pop();
    }

    /// Select from the press to the row or cell at a point, or to the nearest one in view.
    fn select_to(&self, (x, y): (i32, i32)) {
        let obj = self.obj();
        let y = y.min(obj.height() - 1).max(self.row_height());
        let target = {
            let grid = self.grid().borrow();
            let Some(cursor) = grid.cursor() else {
                return;
            };
            let row = self.hit_row(y).unwrap_or(grid.rows() - 1);
            let column = if grid.selects_rows() {
                cursor.column
            } else {
                let x = x.min(obj.width() - 1).max(self.gutter());
                let column = self.hit_column(x).map(|(column, ..)| column);
                column.unwrap_or(grid.columns() - 1)
            };
            let target = Position { row, column };
            (target != cursor).then_some(target)
        };
        if let Some(target) = target {
            self.grid_mut().select(target, Select::Extend);
        }
    }

    /// Scroll on every frame while the pointer is held beyond the rows or cells in view, or near the
    /// first and the last row for those that are moved.
    fn scroll_to_row_drag(&self) -> glib::ControlFlow {
        let Some(Drag {
            to: Some((x, y)),
            does,
            ..
        }) = self.row_drag.get()
        else {
            return glib::ControlFlow::Break;
        };
        let obj = self.obj();
        let scroll = |adjustment: gtk::Adjustment, at: i32, start: i32, end: i32| {
            let beyond = (at - end).max(0) + (at - start).min(0);
            let step = beyond.clamp(-FASTEST, FASTEST);
            adjustment.set_value(adjustment.value() + f64::from(step));
            beyond != 0
        };
        let (top, bottom) = (self.row_height(), obj.height());
        if does != Does::Select {
            let zone = SCROLL_ZONE.min((bottom - top) / 4);
            scroll(self.vertical.get(), y, top + zone, bottom - zone);
            return glib::ControlFlow::Continue;
        }
        let down = scroll(self.vertical.get(), y, top, bottom);
        let aside =
            !self.selects_rows() && scroll(self.horizontal.get(), x, self.gutter(), obj.width());
        if down || aside {
            self.select_to((x, y));
        }
        glib::ControlFlow::Continue
    }
}

#[cfg(test)]
pub(super) mod tests;
