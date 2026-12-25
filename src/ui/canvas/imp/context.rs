//! The context menus of cells, rows and headings.
//!
//! A right-click on something outside the selection selects it first, so the menu always acts
//! on what is highlighted. Inside the selection, the selection stays as it is.

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::{Position, Select};

use crate::ui::append_commands;

use super::{Canvas, bulk::CELL_MENU, column_menu::COLUMN_MENU, pixel};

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
        {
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
        }
        self.popup_menu(x, y);
    }

    pub(super) fn popup_menu_at_cursor(&self) {
        let cursor = self.grid().borrow().cursor();
        let Some(cursor) = cursor else {
            // A list without rows still has columns.
            return self.popup_menu(self.gutter(), self.row_height());
        };
        self.reveal_cursor();
        let (x, y, width) = self.cell_bounds(cursor);
        let x = if self.selects_rows() {
            self.gutter()
        } else {
            x
        };
        self.popup_menu(x + width.min(24), y + self.row_height() / 2);
    }

    fn popup_menu(&self, x: i32, y: i32) {
        let model: gio::MenuModel = if self.selects_rows() {
            match &*self.row_menu.borrow() {
                Some(build) => row_menu(&build()).upcast(),
                None => return,
            }
        } else {
            cell_menu().upcast()
        };
        self.popup(&model, x, y);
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
    }
}

/// What concerns all columns.
fn heading_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append(Some("Manage Columns…"), Some("grid.manage-columns"));
    menu.append(Some("Reset Columns"), Some("grid.reset-columns"));
    menu
}

/// The commands of a list for its rows, and those for its columns.
fn row_menu(rows: &gio::MenuModel) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append_section(None, rows);
    append_commands(&menu, COLUMN_MENU, |name| format!("grid.{name}"));
    menu
}

/// Commands for the cells of the editor and, for those who use the keyboard, its columns.
///
/// The canvas handles these keys itself, so the menu names them rather than relying on
/// application accelerators.
fn cell_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    let groups = CELL_MENU.into_iter().chain(COLUMN_MENU);
    append_commands(&menu, groups, |name| format!("grid.{name}"));
    menu
}
