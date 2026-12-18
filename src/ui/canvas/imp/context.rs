//! The context menu of cells and rows.
//!
//! A right-click on something outside the selection selects it first, so the menu always acts
//! on what is highlighted. Inside the selection, the selection stays as it is.

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::{Position, Select};

use super::{Canvas, GUTTER, pixel};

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
        if y < self.row_height() {
            return;
        }
        self.finish_edit(true);
        self.obj().grab_focus();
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
        let Some(cursor) = self.grid().borrow().cursor() else {
            return;
        };
        self.reveal_cursor();
        let (x, y, width) = self.cell_bounds(cursor);
        let x = if self.selects_rows() { GUTTER } else { x };
        self.popup_menu(x + width.min(24), y + self.row_height() / 2);
    }

    fn popup_menu(&self, x: i32, y: i32) {
        let model: gio::MenuModel = if self.selects_rows() {
            match &*self.row_menu.borrow() {
                Some(build) => build(),
                None => return,
            }
        } else {
            cell_menu().upcast()
        };
        let menu = self.context_menu.get_or_init(|| {
            let menu = gtk::PopoverMenu::builder()
                .has_arrow(false)
                .halign(gtk::Align::Start)
                .build();
            menu.set_parent(&*self.obj());
            menu.connect_closed(glib::clone!(
                #[weak(rename_to = canvas)]
                self.obj(),
                move |_| {
                    canvas.grab_focus();
                }
            ));
            menu
        });
        menu.set_menu_model(Some(&model));
        menu.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
        menu.popup();
    }
}

/// Clipboard commands for the cells of the editor.
///
/// The canvas handles these keys itself, so the menu names them rather than relying on
/// application accelerators.
fn cell_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    for (label, action, accel) in [
        ("Cut", "grid.cut", "<Control>x"),
        ("Copy", "grid.copy", "<Control>c"),
        ("Paste", "grid.paste", "<Control>v"),
    ] {
        let item = gio::MenuItem::new(Some(label), Some(action));
        item.set_attribute_value("accel", Some(&accel.to_variant()));
        menu.append_item(&item);
    }
    menu
}
