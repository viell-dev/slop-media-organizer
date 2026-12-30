//! The context menus of cells, rows and headings.
//!
//! A right-click on something outside the selection selects it first, so the menu always acts
//! on what is highlighted. Inside the selection, the selection stays as it is.

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    grid::{Position, Select},
    tr,
};

use crate::ui::{append_commands, dialog::after_layout};

use super::{
    Canvas,
    bulk::{CELL_MENU, KEEP_EMPTY_MENU},
    column_menu::COLUMN_MENU,
    pixel,
};

impl Canvas {
    pub(super) fn install_context_menu(&self) {
        let obj = self.obj();
        let clicks = gtk::GestureClick::new();
        clicks.set_button(gdk::BUTTON_SECONDARY);
        clicks.connect_pressed(glib::clone!(
            #[weak(rename_to = canvas)]
            obj,
            move |gesture, _, x, y| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                canvas.imp().context_press(pixel(x), pixel(y));
            }
        ));
        obj.add_controller(clicks);
    }

    pub(super) fn context_press(&self, x: i32, y: i32) {
        self.finish_edit(true);
        self.obj().grab_focus();
        if y < self.row_height() {
            return self.popup(&heading_menu().upcast(), x, y);
        }
        let row = self.hit_row(y);
        let column = self.hit_column(x).map(|(column, ..)| column);
        let rows = self.selects_rows();
        let at = {
            let mut grid = self.grid_mut();
            let Some(cursor) = grid.cursor() else {
                return;
            };
            let target = match (row, column) {
                (Some(row), Some(column)) => Some(Position { row, column }),
                // Any point level with a row belongs to that file.
                (Some(row), None) if rows => Some(Position { row, ..cursor }),
                // Below the rows, the menu acts on the selection shown in the summary.
                (None, _) if rows => None,
                _ => return,
            };
            if let Some(target) = target
                && !grid.is_selected(target)
            {
                grid.select(target, Select::Replace);
            }
            target.unwrap_or(cursor)
        };
        self.popup_menu(x, y, Some(at));
    }

    pub(super) fn popup_menu_at_cursor(&self) {
        let cursor = self.grid().cursor();
        let Some(cursor) = cursor else {
            // A list without rows still has columns.
            return self.popup_menu(self.gutter(), self.row_height(), None);
        };
        self.reveal_cursor();
        let (x, y, width) = self.cell_bounds(cursor);
        let x = if self.selects_rows() {
            self.gutter()
        } else {
            x
        };
        self.popup_menu(x + width.min(24), y + self.row_height() / 2, Some(cursor));
    }

    /// Open the menu for what is selected, and in particular for the row of `at` if that is.
    fn popup_menu(&self, x: i32, y: i32, at: Option<Position>) {
        let record = at.and_then(|at| {
            let grid = self.grid();
            grid.is_selected(at).then(|| grid.record_at(at.row))?
        });
        let own = self.own_menu.borrow().as_ref().map(|menu| menu(record));
        let branches = self.grid().has_branches();
        let menu = gio::Menu::new();
        if !self.selects_rows() {
            append_commands(&menu, CELL_MENU, forward);
            if at.is_some_and(|at| self.can_keep_empty(at)) {
                append_commands(&menu, KEEP_EMPTY_MENU, forward);
            }
        } else if own.is_none() && !branches {
            return;
        }
        if let Some(own) = &own {
            menu.append_section(None, own);
        }
        if branches {
            let section = gio::Menu::new();
            section.append(Some(tr!("Expand All")), Some("grid.expand-all"));
            section.append(Some(tr!("Collapse All")), Some("grid.collapse-all"));
            menu.append_section(None, &section);
        }
        let picture = at.and_then(|at| self.picture_of(at));
        if picture.is_some() {
            let item = gio::MenuItem::new(Some(tr!("Open Picture")), Some("grid.picture"));
            item.set_attribute_value("accel", Some(&"<Control>i".to_variant()));
            menu.append_item(&item);
        }
        self.menu_picture.replace(picture);
        if !self.selects_rows() && at.is_some_and(|at| self.has_pictures(at)) {
            let item = gio::MenuItem::new(Some(tr!("Edit Pictures")), Some("grid.pictures"));
            item.set_attribute_value("accel", Some(&"Return".to_variant()));
            menu.append_item(&item);
        }
        // For those who use the keyboard, what concerns the columns is here as well.
        append_commands(&menu, COLUMN_MENU, forward);
        self.popup(&menu.upcast(), x, y);
    }

    fn can_keep_empty(&self, at: Position) -> bool {
        let grid = self.grid();
        grid.can_keep_empty(grid.cell(at))
    }

    pub(in crate::ui) fn close_menu(&self) {
        if let Some(menu) = self.context_menu.get() {
            menu.popdown();
        }
    }

    fn popup(&self, model: &gio::MenuModel, x: i32, y: i32) {
        let menu = self.context_menu.get_or_init(|| {
            let menu = gtk::PopoverMenu::builder()
                .has_arrow(false)
                .halign(gtk::Align::Start)
                .build();
            self.attach_popup(menu.upcast_ref());
            menu
        });
        menu.set_menu_model(Some(model));
        menu.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
        menu.popup();
        if cfg!(windows) {
            measure_again(menu);
        }
    }
}

/// Measure a menu once more after it has opened. GTK adds the lines between its sections later than
/// it measures it. On Windows, GTK then compares the right height with the one that the menu had
/// when it was open before, not with the one that it has got now, and can leave the last entries
/// out.
fn measure_again(menu: &gtk::PopoverMenu) {
    let Some(surface) = menu.surface() else {
        return;
    };
    let menu = menu.downgrade();
    after_layout(&surface, move |_| {
        if let Some(menu) = menu.upgrade() {
            menu.queue_resize();
        }
    });
}

/// What concerns all columns.
fn heading_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append(Some(tr!("Manage Columns")), Some("grid.manage-columns"));
    menu.append(Some(tr!("Reset Columns")), Some("grid.reset-columns"));
    menu
}

/// The action of a command. The canvas handles the keys itself, so a menu names them rather than
/// relying on application accelerators.
fn forward(command: &str) -> String {
    format!("grid.{command}")
}
