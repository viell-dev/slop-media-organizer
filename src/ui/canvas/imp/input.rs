use std::{cell::Cell, rc::Rc};

use gtk::{accessible::Property, gdk, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::{FieldId, Move, Position, Select};

use super::{Canvas, Editor, MAX_WIDTH, MIN_WIDTH, pixel};

impl Canvas {
    pub(super) fn install_controllers(&self) {
        let obj = self.obj();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |keys, key, _, modifiers| {
                let imp = canvas.imp();
                match imp.handle_grid_key(key, modifiers) {
                    glib::Propagation::Proceed if starts_text(key, modifiers) => {
                        imp.type_into_cell(keys)
                    }
                    handled => handled,
                }
            }
        ));
        self.obj().add_controller(keys);
        self.install_pointer();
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
        let page =
            u32::try_from(((self.obj().height() - self.row_height()) / self.row_height()).max(1))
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
                let mut grid = self.grid_mut();
                if shift {
                    grid.select_row_at(cursor, Select::Extend);
                } else {
                    grid.select_column_at(cursor, Select::Extend);
                }
                return Stop;
            }
            (Key::Escape, _) => {
                self.grid_mut().select(cursor, Select::Replace);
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
        self.grid_mut().navigate(movement, how);
        self.reveal_cursor();
    }

    /// Edit the text of the cell at the cursor.
    pub(super) fn start_edit(&self) {
        if let Some(entry) = self.open_editor(true) {
            entry.select_region(0, -1);
        }
    }

    /// Replace the text of the cell at the cursor with what is typed, starting with the key
    /// press that `keys` is handling.
    fn type_into_cell(&self, keys: &gtk::EventControllerKey) -> glib::Propagation {
        if self.editor.borrow().is_some() || self.grid().borrow().cursor().is_none() {
            return glib::Propagation::Proceed;
        }
        // The entry's input method must see the key press to compose a dead key or other input.
        if let Some(text) = self.open_editor(false).and_then(|entry| entry.delegate())
            && keys.current_event().is_some()
        {
            keys.forward(&text);
        }
        glib::Propagation::Stop
    }

    /// Open a focused editor at the cursor, with the cell's text or empty.
    fn open_editor(&self, keep_text: bool) -> Option<gtk::Entry> {
        if self.editor.borrow().is_some() {
            return None;
        }
        self.reveal_cursor();
        let grid = self.grid().borrow();
        let cursor = grid.cursor()?;
        let cell = grid.cell(cursor);
        let obj = self.obj();
        // GTK text cannot hold NUL characters, so such a value cannot be edited faithfully.
        if !grid.editable(cell) || grid.value(cell).contains('\0') {
            obj.error_bell();
            self.report("This cell is read-only");
            return None;
        }
        let entry = gtk::Entry::builder()
            .has_frame(false)
            .css_classes(["grid-editor"])
            .build();
        if keep_text {
            entry.set_text(&grid.value(cell));
        }
        let changed = Rc::new(Cell::new(false));
        entry.connect_changed(glib::clone!(
            #[strong]
            changed,
            move |_| changed.set(true)
        ));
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
                            .is_some_and(|editor| editor.entry == entry);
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

        // GTK picking respects the overflow clip before visiting the entry's children.
        let clip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        clip.set_layout_manager(None::<gtk::LayoutManager>);
        clip.set_overflow(gtk::Overflow::Hidden);
        clip.set_parent(&*obj);
        clip.append(&entry);
        self.editor.replace(Some(Editor {
            cell,
            changed,
            entry: entry.clone(),
            clip,
        }));
        self.report("");
        self.obj().queue_allocate();
        entry.grab_focus();
        Some(entry)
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
        let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        let movement = match key {
            gdk::Key::Up if !shift => Some(Move::Up),
            gdk::Key::Down if !shift => Some(Move::Down),
            _ => tab_movement(key, modifiers),
        };
        if let Some(movement) = movement {
            self.finish_edit(true);
            self.navigate(movement, Select::Replace);
            Stop
        } else {
            Proceed
        }
    }

    /// Closes the editor, committing changed text when `commit` is true.
    ///
    /// Focus returns to the grid when the editor held it, or when nothing in the window has focus,
    /// so keyboard navigation keeps working on every close path. Focus that already moved to
    /// another widget, such as a toolbar button, stays there.
    pub(in crate::ui) fn finish_edit(&self, commit: bool) {
        if commit {
            self.obj().emit_by_name::<()>("commit-form", &[]);
        }
        let Some(Editor {
            cell,
            changed,
            entry,
            clip,
        }) = self.editor.take()
        else {
            return;
        };
        if commit && changed.get() {
            self.grid_mut().edit(cell, &entry.text());
        }
        let editor_had_focus = self
            .obj()
            .root()
            .and_then(|root| root.focus())
            .is_none_or(|widget| widget == entry || widget.is_ancestor(&entry));
        clip.unparent();
        if editor_had_focus {
            self.obj().grab_focus();
        }
        self.obj().refresh();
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
                    canvas.refresh();
                    canvas.imp().schedule_column_save();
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
        let inside_editor =
            self.editor
                .borrow()
                .as_ref()
                .is_some_and(|Editor { entry, .. }| {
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
        if y >= self.row_height() {
            return None;
        }
        let (column, start, width) = self.hit_column(x)?;
        (x >= start + width - 6).then(|| (self.grid().borrow().field(column), width))
    }
}

/// Whether a key press in the grid begins text that replaces the cell's value.
fn starts_text(key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    use gdk::ModifierType as Mod;

    let composes = key == gdk::Key::Multi_key || key.name().is_some_and(|n| n.starts_with("dead_"));
    !modifiers.intersects(Mod::CONTROL_MASK | Mod::ALT_MASK | Mod::SUPER_MASK)
        && (composes || key.to_unicode().is_some_and(|letter| !letter.is_control()))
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
