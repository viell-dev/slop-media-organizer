//! Sort, move, resize and fit columns from their headings.

use std::{cmp::Reverse, collections::HashMap};

use gtk::{gdk, glib, pango, prelude::*, subclass::prelude::*};
use media_organizer::grid::{FieldId, Position};

use super::{
    Canvas, MAX_WIDTH, MIN_WIDTH, PADDING, Viewport, columns::ColumnLayout, pixel, rect,
    style::Palette,
};

/// How close to a side of the grid a moved column scrolls it.
const SCROLL_ZONE: i32 = 24;

/// What a press on a heading does as the pointer moves.
#[derive(Clone, Copy)]
pub(super) enum Drag {
    /// Resizes a field's column from its width at the press, once the pointer has moved enough.
    Resize {
        field: FieldId,
        width: i32,
        started: bool,
    },
    /// Sorts or selects the column on release, unless the pointer moves enough to move it.
    Press { column: usize, x: i32 },
    /// Moves a column. The pointer started at `from` and is at `x`.
    Move { column: usize, from: i32, x: i32 },
}

impl Canvas {
    pub(super) fn install_headings(&self) {
        let obj = self.obj();
        let drag = gtk::GestureDrag::new();
        drag.set_button(gdk::BUTTON_PRIMARY);
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, x, y| canvas.imp().press_heading(pixel(x), pixel(y))
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |gesture, dx, dy| {
                if canvas.imp().drag_heading(dx, dy) {
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                }
            }
        ));
        drag.connect_cancel(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, _| {
                canvas.imp().cancel_heading_drag();
            }
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |gesture, _, _| {
                canvas.imp().release_heading(gesture.current_event_state());
            }
        ));
        obj.add_controller(drag);

        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, x, y| {
                let imp = canvas.imp();
                canvas.set_cursor_from_name(match imp.heading_drag.get() {
                    _ if imp.is_moving_rows() => Some("grabbing"),
                    Some(Drag::Move { .. }) => Some("grabbing"),
                    Some(Drag::Resize { .. }) => Some("col-resize"),
                    _ if imp.arrow_at(pixel(x), pixel(y)).is_some()
                        || imp.picture_at(pixel(x), pixel(y)).is_some() =>
                    {
                        Some("pointer")
                    }
                    _ => imp.resize_handle(pixel(x), pixel(y)).map(|_| "col-resize"),
                });
            }
        ));
        obj.add_controller(motion);
    }

    /// The column whose right edge is under the pointer.
    pub(super) fn resize_handle(&self, x: i32, y: i32) -> Option<usize> {
        if y >= self.row_height() {
            return None;
        }
        self.columns(&self.grid().borrow())
            .handle(x, self.offsets().0)
    }

    fn press_heading(&self, x: i32, y: i32) {
        if y >= self.row_height() {
            return;
        }
        self.finish_edit(true);
        let drag = if let Some(column) = self.resize_handle(x, y) {
            let grid = self.grid().borrow();
            let (_, width) = self.columns(&grid).bounds(column, 0);
            Some(Drag::Resize {
                field: grid.field(column),
                width,
                started: false,
            })
        } else {
            self.hit_column(x)
                .map(|(column, ..)| Drag::Press { column, x })
        };
        self.heading_drag.set(drag);
    }

    /// Follow the pointer and return whether the press has become a drag.
    fn drag_heading(&self, dx: f64, dy: f64) -> bool {
        let obj = self.obj();
        let offset = pixel(dx);
        match self.heading_drag.get() {
            None => return false,
            Some(Drag::Resize {
                field,
                width,
                started,
            }) => {
                // A double-click fits the column, also if the pointer moves a little.
                if !started && !obj.drag_check_threshold(0, 0, offset, pixel(dy)) {
                    return false;
                }
                self.heading_drag.set(Some(Drag::Resize {
                    field,
                    width,
                    started: true,
                }));
                self.set_column_width(field, width.saturating_add(offset));
            }
            Some(Drag::Press { column, x: from }) => {
                if !obj.drag_check_threshold(0, 0, offset, pixel(dy)) {
                    return false;
                }
                let x = from.saturating_add(offset);
                self.heading_drag.set(Some(Drag::Move { column, from, x }));
                obj.add_tick_callback(|canvas, _| canvas.imp().scroll_to_drag());
            }
            Some(Drag::Move { column, from, .. }) => {
                let x = from.saturating_add(offset);
                self.heading_drag.set(Some(Drag::Move { column, from, x }));
            }
        }
        obj.queue_draw();
        true
    }

    /// Scroll on every frame while a moved column is held near a side of the grid.
    fn scroll_to_drag(&self) -> glib::ControlFlow {
        let Some(Drag::Move { x, .. }) = self.heading_drag.get() else {
            return glib::ControlFlow::Break;
        };
        let right = self.obj().width() - SCROLL_ZONE;
        let beyond = (x - right).max(0) + (x - self.gutter() - SCROLL_ZONE).min(0);
        if beyond != 0 {
            let adjustment = self.horizontal.get();
            let step = beyond.clamp(-SCROLL_ZONE, SCROLL_ZONE) / 2;
            adjustment.set_value(adjustment.value() + f64::from(step));
        }
        glib::ControlFlow::Continue
    }

    /// Forget the drag, and return whether there was one.
    pub(super) fn cancel_heading_drag(&self) -> bool {
        self.obj().queue_draw();
        self.heading_drag.take().is_some()
    }

    /// Ctrl adds the column to the sort. Shift selects it, or does the same where only rows can be
    /// selected.
    pub(super) fn release_heading(&self, modifiers: gdk::ModifierType) {
        let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        let ctrl = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
        match self.heading_drag.take() {
            Some(Drag::Press { column, .. }) if shift && !self.selects_rows() => {
                self.grid_mut().select_columns_to(column);
            }
            Some(Drag::Press { column, .. }) => {
                self.grid_mut().sort_by_column(column, shift || ctrl);
                self.sort_changed();
            }
            Some(Drag::Move { column, x, .. }) => {
                let target = {
                    let grid = self.grid().borrow();
                    self.columns(&grid).drop_target(column, x, self.offsets().0)
                };
                if let Some((target, _)) = target {
                    self.grid_mut().move_column(column, target);
                    self.schedule_column_save();
                }
                self.obj().queue_draw();
            }
            Some(Drag::Resize { .. }) | None => {}
        }
    }

    /// Mark the column being moved and the edge it would go to.
    pub(super) fn draw_moved_column(
        &self,
        snapshot: &gtk::Snapshot,
        palette: &Palette,
        area: &Viewport,
        columns: &ColumnLayout,
    ) {
        let Some(Drag::Move { column, x, .. }) = self.heading_drag.get() else {
            return;
        };
        let (left, _) = self.offsets();
        let (start, width) = columns.bounds(column, left);
        snapshot.push_clip(&rect(
            self.gutter() - 2,
            0,
            area.body_width + 2,
            area.height,
        ));
        snapshot.append_color(
            &palette.selection.color,
            &rect(start, 0, width, area.height),
        );
        if let Some((_, edge)) = columns.drop_target(column, x, left) {
            snapshot.append_color(&palette.cursor, &rect(edge - 2, 0, 3, area.height));
        }
        snapshot.pop();
    }

    pub(in crate::ui) fn set_column_width(&self, field: FieldId, width: i32) {
        self.widths
            .borrow_mut()
            .insert(field, width.clamp(MIN_WIDTH, MAX_WIDTH));
        let obj = self.obj();
        self.configure_adjustments(obj.width(), obj.height());
        obj.refresh();
        self.schedule_column_save();
    }

    /// Make a column as wide as its longest text.
    pub(in crate::ui) fn fit_column(&self, column: usize) {
        // The second press of the double click may also have started a resize.
        self.heading_drag.set(None);
        let grid = self.grid().borrow();
        let layout = self.text_layout();
        let measure = |text: &str| {
            layout.set_text(text);
            layout.size().0
        };
        // Laying out every text takes seconds in a large folder. Adding up the widths of
        // single characters finds the few that can be the longest.
        let mut letters = HashMap::new();
        let indent = |row| super::tree::indent(&grid, Position { row, column }) * pango::SCALE;
        let mut estimates: Vec<_> = (0..grid.rows())
            .map(|row| {
                let text = grid.shown(Position { row, column });
                let widths = text.chars().map(|letter| {
                    *letters
                        .entry(letter)
                        .or_insert_with(|| i64::from(measure(letter.encode_utf8(&mut [0; 4]))))
                });
                (Reverse(widths.sum::<i64>() + i64::from(indent(row))), row)
            })
            .collect();
        estimates.sort_unstable();
        let width = estimates
            .iter()
            .take(16)
            .map(|&(_, row)| {
                measure(&grid.shown(Position { row, column })).saturating_add(indent(row))
            })
            .max()
            .unwrap_or_default();
        let field = grid.field(column);
        // The longest text is mostly that of a cell with a button, if any has one.
        let button = estimates.first().map_or(0, |&(_, row)| {
            super::button::button_width(&grid, grid.cell(Position { row, column }))
        });
        let icon = if grid.symbols(field) == Some(media_organizer::grid::Symbols::Picture) {
            super::picture::SPACE
        } else {
            0
        };
        drop(grid);
        let width = pixel(pango::units_to_double(width).ceil()).saturating_add(icon);
        self.set_column_width(field, width.saturating_add(2 * PADDING + button));
    }
}
