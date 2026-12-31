use std::{borrow::Cow, cell::Cell, rc::Rc};

use gtk::{accessible::Property, gdk, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    grid::{Grid, Move, Position, Select, Symbols},
    tr, tr_mark, translation,
};

use super::{Canvas, Editor, picture, pixel};
use crate::ui::{cells::entry_limit, soon};

/// The most lines of a text that a tooltip has.
const TIP_LINES: usize = 16;

/// Why a cell does not take the text that was put into it.
const TOO_LONG: &str = tr_mark!(
    "The cell was not changed, as the text is too long to edit there and its end may be missing. \
     Paste the text without opening the cell"
);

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
                if imp.chooser.get().is_some_and(WidgetExt::is_visible) {
                    return glib::Propagation::Proceed;
                }
                if key == gdk::Key::i
                    && modifiers & gtk::accelerator_get_default_mod_mask()
                        == gdk::ModifierType::CONTROL_MASK
                    && imp.editor.borrow().is_none()
                    && let Some(at) = imp.grid().cursor()
                    && let Some(source) = imp.picture_of(at)
                {
                    imp.open_picture(source);
                    return glib::Propagation::Stop;
                }
                if imp.selects_rows() {
                    return imp.handle_row_key(key, modifiers);
                }
                match imp.handle_grid_key(key, modifiers) {
                    glib::Propagation::Proceed
                        if starts_text(key, modifiers, used_modifiers(keys)) =>
                    {
                        imp.type_into_cell(keys)
                    }
                    handled => handled,
                }
            }
        ));
        self.obj().add_controller(keys);
        self.install_pointer();
        self.install_headings();
        self.install_row_drag();
        self.install_cell_button();
        self.install_context_menu();
    }

    pub(super) fn handle_grid_key(
        &self,
        key: gdk::Key,
        modifiers: gdk::ModifierType,
    ) -> glib::Propagation {
        use gdk::{Key, ModifierType as Mod};
        use glib::Propagation::{Proceed, Stop};

        let Some(cursor) = self.grid().cursor() else {
            // An empty grid has nothing to navigate, so keys such as Tab move focus onward.
            return Proceed;
        };
        if self.editor.borrow().is_none()
            && key == Key::F4
            && (modifiers & gtk::accelerator_get_default_mod_mask()).is_empty()
        {
            self.reveal_cursor();
            self.open_button(cursor);
            return Stop;
        }
        if self.editor.borrow().is_none()
            && modifiers & gtk::accelerator_get_default_mod_mask() == Mod::ALT_MASK
            && self.branch_key(cursor, key)
        {
            return Stop;
        }
        if self.editor.borrow().is_some() || modifiers.intersects(Mod::ALT_MASK | Mod::SUPER_MASK) {
            return Proceed;
        }
        let ctrl = modifiers.contains(Mod::CONTROL_MASK);
        let shift = modifiers.contains(Mod::SHIFT_MASK);
        let tab = tab_movement(key, modifiers);
        if ctrl && tab.is_some() {
            return Proceed;
        }
        if opens_menu(key, modifiers) {
            self.popup_menu_at_cursor();
            return Stop;
        }
        let page = self.page_rows();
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
                if self.cancel_drag() {
                    return Stop;
                }
                // The window can use the key if there is nothing to end here.
                if self.grid().selects_one_cell() {
                    return Proceed;
                }
                self.grid_mut().select(cursor, Select::Replace);
                return Stop;
            }
            _ => return Proceed,
        };
        let last = {
            let grid = self.grid();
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

    /// Keys for a grid of whole rows: the rows of a list, where only the selection changes.
    ///
    /// Tab leaves the grid and typing does nothing, as nothing here is edited.
    pub(super) fn handle_row_key(
        &self,
        key: gdk::Key,
        modifiers: gdk::ModifierType,
    ) -> glib::Propagation {
        use gdk::{Key, ModifierType as Mod};
        use glib::Propagation::{Proceed, Stop};

        if modifiers.intersects(Mod::ALT_MASK | Mod::SUPER_MASK) {
            return Proceed;
        }
        if opens_menu(key, modifiers) {
            self.popup_menu_at_cursor();
            return Stop;
        }
        let Some(cursor) = self.grid().cursor() else {
            return Proceed;
        };
        if (modifiers & gtk::accelerator_get_default_mod_mask()).is_empty()
            && self.branch_key(cursor, key)
        {
            return Stop;
        }
        let ctrl = modifiers.contains(Mod::CONTROL_MASK);
        let shift = modifiers.contains(Mod::SHIFT_MASK);
        let movement = match key {
            Key::Up | Key::KP_Up => Move::Up,
            Key::Down | Key::KP_Down => Move::Down,
            Key::Page_Up | Key::KP_Page_Up => Move::PageUp(self.page_rows()),
            Key::Page_Down | Key::KP_Page_Down => Move::PageDown(self.page_rows()),
            Key::Home | Key::KP_Home => Move::Top,
            Key::End | Key::KP_End => Move::Bottom,
            Key::Left | Key::KP_Left => Move::Left,
            Key::Right | Key::KP_Right => Move::Right,
            Key::space | Key::KP_Space => {
                let how = if ctrl {
                    Select::Add
                } else if shift {
                    Select::Extend
                } else {
                    Select::Replace
                };
                self.grid_mut().select(cursor, how);
                return Stop;
            }
            key if ctrl && shift && key.to_lower() == Key::a => {
                self.grid_mut().select_none();
                return Stop;
            }
            Key::Escape if self.cancel_drag() => return Stop,
            _ => return Proceed,
        };
        if ctrl && !shift {
            self.grid_mut().move_focus(movement);
            self.reveal_cursor();
        } else {
            self.navigate(
                movement,
                if shift {
                    Select::Extend
                } else {
                    Select::Replace
                },
            );
        }
        Stop
    }

    /// The number of whole rows in view, for Page Up and Page Down.
    fn page_rows(&self) -> u32 {
        u32::try_from(((self.obj().height() - self.row_height()) / self.row_height()).max(1))
            .expect("page size is positive")
    }

    fn navigate(&self, movement: Move, how: Select) {
        self.grid_mut().navigate(movement, how);
        self.reveal_cursor();
    }

    /// Do what Enter and a double-click do: edit the cell at the cursor, or what the canvas's
    /// owner does with a row.
    pub(super) fn open(&self) {
        if !self.selects_rows() {
            return self.start_edit();
        }
        let record = self.grid().cursor_record();
        if let Some(record) = record
            && let Some(activated) = &*self.row_activated.borrow()
        {
            activated(record);
        }
    }

    /// Edit the text of the cell at the cursor, in a window if it is split or has lyrics. Rows are
    /// never edited in place.
    pub(super) fn start_edit(&self) {
        if self.selects_rows() {
            return;
        }
        if self.cursor_is_split() {
            return self.split_cell();
        }
        let cursor = self.grid().cursor();
        if let Some(cursor) = cursor.filter(|_| self.cursor_has_lines()) {
            return self.edit_lyrics(cursor);
        }
        if self.cursor_has_pictures() {
            return self.edit_pictures();
        }
        if let Some(entry) = self.open_editor(true) {
            entry.select_region(0, -1);
        }
    }

    fn cursor_is_editable(&self) -> bool {
        let grid = self.grid();
        let cursor = grid.cursor();
        cursor.is_some_and(|cursor| grid.editable(grid.cell(cursor)))
    }

    fn cursor_is_split(&self) -> bool {
        let grid = self.grid();
        let cell = grid.cursor().map(|cursor| grid.cell(cursor));
        cell.is_some_and(|cell| grid.can_split(cell) && grid.split(cell).is_some())
    }

    /// Replace the text of the cell at the cursor with what is typed, starting with the key
    /// press that `keys` is handling.
    fn type_into_cell(&self, keys: &gtk::EventControllerKey) -> glib::Propagation {
        if self.editor.borrow().is_some() || self.grid().cursor().is_none() {
            return glib::Propagation::Proceed;
        }
        let refusal = if self.cursor_is_split() {
            Some(tr!(
                "This cell is split. Press Enter to change its names, or Delete to clear it"
            ))
        } else if self.cursor_has_lines() && self.cursor_is_editable() {
            Some(tr!(
                "Press Enter to edit the lyrics, or Delete to clear them"
            ))
        } else if self.cursor_has_pictures() {
            Some(picture::hint())
        } else {
            None
        };
        if let Some(refusal) = refusal {
            self.obj().error_bell();
            self.report(refusal);
            return glib::Propagation::Stop;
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
        let grid = self.grid();
        let cursor = grid.cursor()?;
        let cell = grid.cell(cursor);
        let obj = self.obj();
        // GTK text cannot hold NUL characters, so such a value cannot be edited faithfully.
        if !grid.editable(cell) || grid.value(cell).contains('\0') {
            obj.error_bell();
            let reason = grid.no_place(cell);
            self.report(reason.unwrap_or_else(|| tr!("This cell is read-only")));
            return None;
        }
        let entry = gtk::Entry::builder()
            .has_frame(false)
            .css_classes(["grid-editor"])
            .build();
        if keep_text {
            let text = grid.value(cell);
            if !entry_limit::fits(&text) {
                obj.error_bell();
                self.report(tr!(
                    "This text is too long to edit in its cell. Find and Replace can change parts \
                     of it, and typing replaces it"
                ));
                return None;
            }
            entry.set_text(&text);
        }
        let changed = Rc::new(Cell::new(false));
        let cut = entry_limit::watch(&entry);
        entry.connect_changed(glib::clone!(
            #[strong]
            changed,
            move |_| changed.set(true)
        ));
        entry.update_property(&[Property::Label(&tr!(
            "{title}, row {row}",
            title = grid.title(cell.field),
            row = cursor.row + 1
        ))]);
        drop(grid);

        entry.connect_activate(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |_| {
                canvas.imp().finish_edit(true);
            }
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

        self.commit_on_leave(&entry);

        // GTK picking respects the overflow clip before visiting the entry's children.
        let clip = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        clip.set_layout_manager(None::<gtk::LayoutManager>);
        clip.set_overflow(gtk::Overflow::Hidden);
        clip.set_parent(&*obj);
        clip.append(&entry);
        self.editor.replace(Some(Editor {
            cell,
            changed,
            cut,
            entry: entry.clone(),
            clip,
        }));
        self.report("");
        self.obj().queue_allocate();
        entry.grab_focus();
        Some(entry)
    }

    /// Close the editor when its entry loses the focus to something else in the window.
    fn commit_on_leave(&self, entry: &gtk::Entry) {
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(glib::clone!(
            #[weak(rename_to = canvas)]
            self.obj(),
            #[weak]
            entry,
            move |focus| {
                // GTK is still walking the focus chain during this signal.
                soon(glib::clone!(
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
                            let accepted = canvas.imp().finish_edit(true);
                            canvas.imp().note_refusal(accepted);
                        }
                    }
                ));
            }
        ));
        entry.add_controller(focus);
    }

    fn handle_editor_key(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        use glib::Propagation::{Proceed, Stop};

        if key == gdk::Key::Escape {
            self.finish_edit(false);
            return Stop;
        }
        if key.to_lower() == gdk::Key::d
            && modifiers & gtk::accelerator_get_default_mod_mask()
                == gdk::ModifierType::CONTROL_MASK
        {
            self.obj()
                .activate_action("grid.fill-down", None)
                .expect("Fill Down is installed");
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
    ///
    /// Returns `false` if the text was refused. A command that works on the grid's values must not
    /// go on then, as it would use the old value and hide the reason.
    pub(in crate::ui) fn finish_edit(&self, commit: bool) -> bool {
        // A click on a button takes the focus from the text first, which commits it before this.
        let accepted = self.refused.take() != Some(self.cells.revision());
        let Some(Editor {
            cell,
            changed,
            cut,
            entry,
            clip,
        }) = self.editor.take()
        else {
            return accepted;
        };
        let mut refused = false;
        if commit && changed.get() {
            let edit = |grid: &mut Grid| grid.edit(cell, &entry.text());
            let result = if cut.get() {
                (false, Some(translation::find(TOO_LONG).into()))
            } else {
                self.grid_mut().refusals(edit)
            };
            if let (false, Some(reason)) = result {
                self.report(reason);
                refused = true;
            }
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
        accepted && !refused
    }

    /// Remember whether text was refused, for a command that the user gave by leaving it. Any
    /// change to the grid or its selection makes it irrelevant.
    pub(in crate::ui) fn note_refusal(&self, accepted: bool) {
        let revision = self.cells.revision();
        self.refused.set((!accepted).then_some(revision));
    }

    pub(super) fn tip_at(
        &self,
        x: i32,
        y: i32,
        keyboard: bool,
    ) -> Option<(String, gdk::Rectangle)> {
        let menu = self.context_menu.get();
        if menu.is_some_and(WidgetExt::is_visible) {
            // On Windows, it would open over the menu.
            return None;
        }
        if !keyboard && let Some(tip) = self.arrow_tip(x, y) {
            return Some(tip);
        }
        if self.selects_rows() {
            return self.row_tip_at(x, y, keyboard);
        }
        let grid = self.grid();
        let height = self.row_height();
        let position = if keyboard {
            grid.cursor()?
        } else {
            let (column, left, width) = self.hit_column(x)?;
            if y < height {
                let title = super::column_heading(&grid, column);
                let title = if grid.read_only_field(grid.field(column)) {
                    tr!("{title} (read-only)", title)
                } else {
                    title.into_owned()
                };
                return Some((title, gdk::Rectangle::new(left, 0, width, height)));
            }
            Position {
                row: self.hit_row(y)?,
                column,
            }
        };
        let cell = grid.cell(position);
        if !keyboard && self.cell_button_at(x, y).is_some() {
            let (left, top, width) = self.cell_bounds(position);
            let bounds = gdk::Rectangle::new(left, top, width, height);
            let tip = if grid.has_splits(cell.field) {
                tr!("Split into names (F4)")
            } else if grid.has_lines(cell.field) {
                tr!("Edit the lyrics (F4)")
            } else if media_organizer::folder::release::tag(&grid, cell.field).is_some() {
                tr!("Choose a value (F4)")
            } else {
                tr!("Split into values (F4)")
            };
            return Some((tip.to_owned(), bounds));
        }
        let text = if let Some(reason) = grid.invalid_reason(cell) {
            tr!(
                // Translators: {reason} is a sentence.
                "Cannot save this value. {reason}",
                reason
            )
        } else if grid.symbols(cell.field) == Some(Symbols::Picture) {
            let value = grid.value(cell);
            let lines = [&*value, picture::hint()];
            lines[usize::from(value.is_empty())..].join("\n")
        } else if !grid.editable(cell) {
            let title = tr!("{title} (read-only)", title = grid.title(cell.field));
            format!("{title}\n{}", first_lines(grid.value(cell)))
        } else {
            let hint = crate::ui::cells::tempo::hint(&grid, cell);
            match (hint, grid.remark(cell)) {
                (Some(hint), Some(remark)) => format!("{hint}\n{remark}"),
                (Some(hint), None) => hint.to_owned(),
                (None, remark) => remark?.into_owned(),
            }
        };
        let (left, top, width) = self.cell_bounds(position);
        Some((text, gdk::Rectangle::new(left, top, width, height)))
    }

    /// Nothing in a row grid is editable, so its tips show headings, the longer explanation a
    /// cell has, and otherwise clipped text in full and what there is to know about the value.
    fn row_tip_at(&self, x: i32, y: i32, keyboard: bool) -> Option<(String, gdk::Rectangle)> {
        let grid = self.grid();
        let height = self.row_height();
        let position = if keyboard {
            grid.cursor()?
        } else {
            let (column, left, width) = self.hit_column(x)?;
            if y < height {
                let mut title = super::column_heading(&grid, column).into_owned();
                if let Some(formula) = grid.formula(grid.field(column)) {
                    title.extend(["\n", &*formula]);
                }
                return Some((title, gdk::Rectangle::new(left, 0, width, height)));
            }
            Position {
                row: self.hit_row(y)?,
                column,
            }
        };
        let (left, top, width) = self.cell_bounds(position);
        if let Some(detail) = grid.detail(grid.cell(position)) {
            let bounds = gdk::Rectangle::new(left, top, width, height);
            return Some((detail.into_owned(), bounds));
        }
        let text = grid.shown(position);
        let layout = self.text_layout();
        layout.set_text(&text);
        let (_, room) = self.content_bounds(&grid, position, left, width);
        let clipped = layout.pixel_size().0 > room - 2 * super::PADDING;
        let cell = grid.cell(position);
        let has_more = grid.has_lines(cell.field) && *text != *grid.value(cell);
        let text = if has_more {
            first_lines(grid.value(cell))
        } else {
            text
        };
        let lines = [(clipped || has_more).then_some(text), grid.remark(cell)];
        let lines: Vec<_> = lines.into_iter().flatten().collect();
        let bounds = gdk::Rectangle::new(left, top, width, height);
        (!lines.is_empty()).then(|| (lines.join("\n"), bounds))
    }

    /// Give up moving a column or rows, and return whether that was going on.
    fn cancel_drag(&self) -> bool {
        let moving = self.is_moving_rows();
        if moving {
            self.stop_row_drag();
        }
        self.cancel_heading_drag() || moving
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
    }

    /// Whether a point is in the text of the cell that is edited.
    pub(super) fn in_editor(&self, x: i32, y: i32) -> bool {
        let editor = self.editor.borrow();
        editor.as_ref().is_some_and(|Editor { entry, .. }| {
            let picked = self
                .obj()
                .pick(f64::from(x), f64::from(y), gtk::PickFlags::DEFAULT);
            picked.is_some_and(|widget| widget == *entry || widget.is_ancestor(entry))
        })
    }

    pub(super) fn press(&self, count: i32, x: f64, y: f64, modifiers: gdk::ModifierType) {
        let (x, y) = (pixel(x), pixel(y));
        if self.in_editor(x, y) {
            return;
        }
        if let Some((parent, open)) = self.arrow_at(x, y) {
            if count == 1 {
                self.expand(Some(parent), !open);
                self.obj().grab_focus();
            }
            return;
        }
        self.finish_edit(true);
        self.obj().grab_focus();
        if (modifiers & gtk::accelerator_get_default_mod_mask()).is_empty()
            && let Some(position) = self.picture_at(x, y)
        {
            if count == 1
                && let Some(source) = self.picture_of(position)
            {
                self.open_picture(source);
            }
            return;
        }
        if let Some(position) = self.cell_button_at(x, y) {
            if count == 1 {
                self.open_button(position);
            }
            return;
        }
        if count == 2
            && let Some(column) = self.resize_handle(x, y)
        {
            self.fit_column(column);
        }
        let how = if modifiers.contains(gdk::ModifierType::SHIFT_MASK) {
            Select::Extend
        } else if modifiers.contains(gdk::ModifierType::CONTROL_MASK) {
            Select::Add
        } else {
            Select::Replace
        };
        if count == 1 && matches!(how, Select::Replace) && self.keeps_selection(x, y) {
            self.kept_press.set(Some((x, y)));
            return;
        }
        // With Shift or Ctrl the second press of a double-click only changes the selected rows.
        let opens = count == 2 && (!self.selects_rows() || matches!(how, Select::Replace));
        if self.select_hit(x, y, how) && opens {
            self.open();
        }
    }
}

/// A text for a tooltip, which has only the first lines of a long one.
fn first_lines(text: Cow<'_, str>) -> Cow<'_, str> {
    if text.lines().nth(TIP_LINES).is_none() {
        return text;
    }
    let lines = text.lines().take(TIP_LINES).chain(["…"]);
    lines.collect::<Vec<_>>().join("\n").into()
}

/// Whether a key opens the context menu: the Menu key or Shift+F10.
fn opens_menu(key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
    key == gdk::Key::Menu && modifiers.is_empty()
        || key == gdk::Key::F10 && modifiers == gdk::ModifierType::SHIFT_MASK
}

/// The modifiers that have chosen the letter of the key that is pressed now, such as Shift.
fn used_modifiers(keys: &gtk::EventControllerKey) -> gdk::ModifierType {
    let press = keys.current_event();
    let press = press.and_then(|event| event.downcast::<gdk::KeyEvent>().ok());
    press.map_or(gdk::ModifierType::empty(), |press| {
        press.consumed_modifiers()
    })
}

/// Whether a key press in the grid begins text that replaces the cell's value.
///
/// `used` has the modifiers that have chosen its letter.
pub(super) fn starts_text(
    key: gdk::Key,
    mut modifiers: gdk::ModifierType,
    used: gdk::ModifierType,
) -> bool {
    use gdk::ModifierType as Mod;

    // Windows reports AltGr as Ctrl and Alt together. Elsewhere, it is a modifier of its own.
    let alt_gr = Mod::CONTROL_MASK | Mod::ALT_MASK;
    if cfg!(windows) && used.contains(alt_gr) {
        modifiers -= alt_gr;
    }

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
