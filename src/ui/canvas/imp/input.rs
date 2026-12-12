use gtk::{accessible::Property, gdk, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::{FieldId, Move, Position, Select};

use super::{Canvas, HEADER_HEIGHT, MAX_WIDTH, MIN_WIDTH, ROW_HEIGHT, pixel};

impl Canvas {
    pub(super) fn install_controllers(&self) {
        let obj = self.obj();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| canvas.imp().handle_grid_key(key, modifiers)
        ));
        self.obj().add_controller(keys);
        self.install_pointer();
        self.install_scroll();
    }

    pub(super) fn handle_grid_key(
        &self,
        key: gdk::Key,
        modifiers: gdk::ModifierType,
    ) -> glib::Propagation {
        use gdk::{Key, ModifierType as Mod};
        use glib::Propagation::{Proceed, Stop};

        let Some(cursor) = self.grid().borrow().cursor() else {
            // An empty grid has nothing to navigate, so keys such as Tab move focus onward.
            return Proceed;
        };
        if self.editor.borrow().is_some() || modifiers.intersects(Mod::ALT_MASK | Mod::SUPER_MASK) {
            return Proceed;
        }
        let ctrl = modifiers.contains(Mod::CONTROL_MASK);
        let shift = modifiers.contains(Mod::SHIFT_MASK);
        let tab = tab_movement(key, modifiers);
        if ctrl && tab.is_some() {
            return Proceed;
        }
        let page = u32::try_from(((self.obj().height() - HEADER_HEIGHT) / ROW_HEIGHT).max(1))
            .expect("page size is positive");
        let movement = match (key, tab) {
            (_, Some(tab)) => tab,
            (Key::Up, _) if ctrl => Move::Top,
            (Key::Down, _) if ctrl => Move::Bottom,
            (Key::Up, _) => Move::Up,
            (Key::Down, _) => Move::Down,
            (Key::Left, _) if !ctrl => Move::Left,
            (Key::Right, _) if !ctrl => Move::Right,
            (Key::Home, _) if ctrl => Move::First,
            (Key::End, _) if ctrl => Move::Last,
            (Key::Left | Key::Home, _) => Move::Home,
            (Key::Right | Key::End, _) => Move::End,
            (Key::Page_Up, _) => Move::PageUp(page),
            (Key::Page_Down, _) => Move::PageDown(page),
            (Key::space, _) if shift || ctrl => {
                let mut grid = self.grid().borrow_mut();
                if shift {
                    grid.select_row_at(cursor, Select::Extend);
                } else {
                    grid.select_column_at(cursor, Select::Extend);
                }
                self.obj().queue_draw();
                return Stop;
            }
            (Key::Escape, _) => {
                self.grid().borrow_mut().select(cursor, Select::Replace);
                self.obj().queue_draw();
                return Stop;
            }
            _ => return Proceed,
        };
        let last = {
            let grid = self.grid().borrow();
            Position {
                row: grid.rows() - 1,
                column: grid.columns() - 1,
            }
        };
        if matches!(movement, Move::Tab) && cursor == last
            || matches!(movement, Move::BackTab) && cursor == Position::default()
        {
            return Proceed;
        }
        let how = if shift && tab.is_none() {
            Select::Extend
        } else {
            Select::Replace
        };
        self.navigate(movement, how);
        Stop
    }

    fn navigate(&self, movement: Move, how: Select) {
        self.grid().borrow_mut().navigate(movement, how);
        self.reveal_cursor();
    }

    pub(super) fn start_edit(&self) {
        if self.editor.borrow().is_some() {
            return;
        }
        self.reveal_cursor();
        let grid = self.grid().borrow();
        let Some(cursor) = grid.cursor() else {
            return;
        };
        let cell = grid.cell(cursor);
        let obj = self.obj();
        let entry = gtk::Entry::builder()
            .has_frame(false)
            .text(grid.value(cell).as_ref())
            .build();
        entry.update_property(&[Property::Label(&format!(
            "{}, row {}",
            grid.title(cell.field),
            cursor.row + 1
        ))]);
        drop(grid);

        entry.connect_activate(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_| canvas.imp().finish_edit(true)
        ));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| canvas.imp().handle_editor_key(key, modifiers)
        ));
        entry.add_controller(keys);

        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            #[weak]
            entry,
            move |focus| {
                // GTK is still walking the focus chain during this signal.
                glib::idle_add_local_once(glib::clone!(
                    #[weak]
                    canvas,
                    #[weak]
                    entry,
                    #[weak]
                    focus,
                    move || {
                        let same_editor = canvas
                            .imp()
                            .editor
                            .borrow()
                            .as_ref()
                            .is_some_and(|(_, current)| *current == entry);
                        // Switching to another window keeps the edit open, as spreadsheets do.
                        let window_active = canvas
                            .root()
                            .and_downcast::<gtk::Window>()
                            .is_none_or(|window| window.is_active());
                        if same_editor && window_active && !focus.contains_focus() {
                            canvas.imp().finish_edit(true);
                        }
                    }
                ));
            }
        ));
        entry.add_controller(focus);

        entry.set_parent(&*obj);
        self.editor.replace(Some((cell, entry.clone())));
        self.obj().queue_allocate();
        entry.grab_focus();
        entry.select_region(0, -1);
    }

    fn handle_editor_key(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        use glib::Propagation::{Proceed, Stop};

        if key == gdk::Key::Escape {
            self.finish_edit(false);
            return Stop;
        }
        if modifiers.intersects(
            gdk::ModifierType::CONTROL_MASK
                | gdk::ModifierType::ALT_MASK
                | gdk::ModifierType::SUPER_MASK,
        ) {
            return Proceed;
        }
        if let Some(movement) = tab_movement(key, modifiers) {
            self.finish_edit(true);
            self.navigate(movement, Select::Replace);
            Stop
        } else {
            Proceed
        }
    }

    /// Closes the editor, committing its text when `commit` is true.
    ///
    /// Focus returns to the grid when the editor held it, or when nothing in the window has focus,
    /// so keyboard navigation keeps working on every close path. Focus that already moved to
    /// another widget, such as a toolbar button, stays there.
    pub(super) fn finish_edit(&self, commit: bool) {
        let Some((cell, entry)) = self.editor.take() else {
            return;
        };
        if commit {
            self.grid().borrow_mut().edit(cell, entry.text().as_str());
        }
        let editor_had_focus = self
            .obj()
            .root()
            .and_then(|root| root.focus())
            .is_none_or(|widget| widget == entry || widget.is_ancestor(&entry));
        entry.unparent();
        if editor_had_focus {
            self.obj().grab_focus();
        }
        self.obj().queue_draw();
    }

    fn install_pointer(&self) {
        let obj = self.obj();
        let clicks = gtk::GestureClick::new();
        clicks.set_button(gdk::BUTTON_PRIMARY);
        clicks.connect_pressed(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |gesture, count, x, y| canvas.imp().press(
                count,
                x,
                y,
                gesture.current_event_state()
            )
        ));
        self.obj().add_controller(clicks);

        let drag = gtk::GestureDrag::new();
        drag.set_button(gdk::BUTTON_PRIMARY);
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |gesture, x, y| {
                let resize = canvas.imp().resize_handle(pixel(x), pixel(y));
                canvas.imp().resize.set(resize);
                if resize.is_some() {
                    canvas.imp().finish_edit(true);
                    gesture.set_state(gtk::EventSequenceState::Claimed);
                } else {
                    gesture.set_state(gtk::EventSequenceState::Denied);
                }
            }
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, dx, _| {
                if let Some((field, original)) = canvas.imp().resize.get() {
                    canvas.imp().widths.borrow_mut().insert(
                        field,
                        original
                            .saturating_add(pixel(dx))
                            .clamp(MIN_WIDTH, MAX_WIDTH),
                    );
                    canvas
                        .imp()
                        .configure_adjustments(canvas.width(), canvas.height());
                    canvas.queue_allocate();
                    canvas.queue_draw();
                }
            }
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, _, _| canvas.imp().resize.set(None)
        ));
        self.obj().add_controller(drag);

        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_, x, y| {
                let resize = canvas.imp().resize.get().is_some()
                    || canvas.imp().resize_handle(pixel(x), pixel(y)).is_some();
                canvas.set_cursor_from_name(resize.then_some("col-resize"));
            }
        ));
        self.obj().add_controller(motion);
    }

    pub(super) fn press(&self, count: i32, x: f64, y: f64, modifiers: gdk::ModifierType) {
        let inside_editor = self.editor.borrow().as_ref().is_some_and(|(_, entry)| {
            self.obj()
                .pick(x, y, gtk::PickFlags::DEFAULT)
                .is_some_and(|widget| widget == *entry || widget.is_ancestor(entry))
        });
        if inside_editor {
            return;
        }
        self.finish_edit(true);
        let (x, y) = (pixel(x), pixel(y));
        if self.resize_handle(x, y).is_some() {
            return;
        }
        self.obj().grab_focus();
        let how = if modifiers.contains(gdk::ModifierType::SHIFT_MASK) {
            Select::Extend
        } else if modifiers.contains(gdk::ModifierType::CONTROL_MASK) {
            Select::Add
        } else {
            Select::Replace
        };
        if self.select_hit(x, y, how) && count == 2 {
            self.start_edit();
        }
    }

    pub(super) fn resize_handle(&self, x: i32, y: i32) -> Option<(FieldId, i32)> {
        if y >= HEADER_HEIGHT {
            return None;
        }
        let (column, start, width) = self.hit_column(x)?;
        (x >= start + width - 6).then(|| (self.grid().borrow().field(column), width))
    }

    fn install_scroll(&self) {
        let obj = self.obj();
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        scroll.connect_scroll(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |event, mut dx, mut dy| {
                if event
                    .current_event_state()
                    .contains(gdk::ModifierType::SHIFT_MASK)
                    && dx == 0.0
                {
                    (dx, dy) = (dy, 0.0);
                }
                let scale = if event.unit() == gdk::ScrollUnit::Wheel {
                    f64::from(ROW_HEIGHT) * 3.0
                } else {
                    1.0
                };
                let horizontal = canvas.imp().horizontal_adjustment();
                let vertical = canvas.imp().vertical_adjustment();
                horizontal.set_value(horizontal.value() + dx * scale);
                vertical.set_value(vertical.value() + dy * scale);
                glib::Propagation::Stop
            }
        ));
        self.obj().add_controller(scroll);
    }
}

fn tab_movement(key: gdk::Key, modifiers: gdk::ModifierType) -> Option<Move> {
    use gdk::{Key, ModifierType as Mod};
    match key {
        Key::Tab | Key::KP_Tab if modifiers.contains(Mod::SHIFT_MASK) => Some(Move::BackTab),
        Key::ISO_Left_Tab => Some(Move::BackTab),
        Key::Tab | Key::KP_Tab => Some(Move::Tab),
        _ => None,
    }
}
