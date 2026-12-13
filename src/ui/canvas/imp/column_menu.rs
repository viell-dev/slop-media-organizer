use std::{
    cell::{Cell, OnceCell},
    path::PathBuf,
};

use gtk::{gio, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::{
    folder::Records,
    grid::{FieldId, Grid},
};

use crate::ui::column_settings::Layout;

use super::Canvas;

#[derive(Default)]
pub(super) struct Controls {
    menu: glib::WeakRef<gtk::MenuButton>,
    pub(super) status: glib::WeakRef<gtk::Label>,
    path: OnceCell<PathBuf>,
    dirty: Cell<bool>,
    scheduled: Cell<bool>,
    reported_save_error: Cell<bool>,
}

impl Canvas {
    pub(in crate::ui) fn column_menu(&self) -> gtk::MenuButton {
        let button = gtk::MenuButton::builder().label("Columns").build();
        self.column_controls.menu.set(Some(&button));
        self.rebuild_column_menu();
        button
    }

    pub(in crate::ui) fn column_status(&self) -> gtk::Label {
        let status = gtk::Label::builder()
            .xalign(0.0)
            .margin_start(6)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .visible(false)
            .build();
        self.column_controls.status.set(Some(&status));
        status
    }

    fn report_column_settings(&self, message: &str) {
        if let Some(status) = self.column_controls.status.upgrade() {
            status.set_text(message);
            status.set_visible(true);
        }
    }

    pub(in crate::ui) fn configure_column_settings(&self, path: PathBuf) {
        assert!(self.column_controls.path.set(path).is_ok());
        let mut grid = self.grid_mut();
        if grid.source::<Records>().is_some() {
            self.load_column_layout(&mut grid);
        }
        drop(grid);
        self.columns_changed();
        self.rebuild_column_menu();
    }

    fn load_column_layout(&self, grid: &mut Grid) {
        let Some(path) = self.column_controls.path.get() else {
            return;
        };
        // No file is the normal state until the layout is first changed. Only report other failures.
        if matches!(path.try_exists(), Ok(false)) {
            return;
        }
        match Layout::load(path) {
            Ok(layout) => {
                grid.set_column_layout(layout.order);
                self.widths.replace(layout.widths);
            }
            Err(error) => self.report_column_settings(&format!(
                "Using default columns. Could not load column settings ({error})"
            )),
        }
    }

    pub(super) fn prepare_column_layout(&self, next: &mut Grid, current: &Grid) {
        if next.source::<Records>().is_some() && current.source::<Records>().is_some() {
            next.set_column_layout(current.column_layout());
        } else {
            self.widths.borrow_mut().clear();
            if next.source::<Records>().is_some() {
                self.load_column_layout(next);
            }
        }
    }

    pub(super) fn rebuild_column_menu(&self) {
        let Some(button) = self.column_controls.menu.upgrade() else {
            return;
        };
        let grid = self.grid().borrow();
        let mut fields: Vec<_> = grid.column_layout().collect();
        fields.sort_unstable_by_key(|&(field, _)| field);
        let menu = gio::Menu::new();
        let items = gio::Menu::new();
        let actions = gio::SimpleActionGroup::new();
        for (field, shown) in fields {
            let name = format!("field-{}", field.0);
            let action = gio::SimpleAction::new_stateful(&name, None, &shown.to_variant());
            action.connect_change_state(glib::clone!(
                #[weak(rename_to = canvas)]
                self.obj(),
                move |action, value| {
                    if let Some(shown) = value.and_then(glib::Variant::get::<bool>)
                        && canvas.imp().set_column_visible(field, shown)
                    {
                        action.set_state(&shown.to_variant());
                    }
                }
            ));
            actions.add_action(&action);
            items.append(Some(&grid.title(field)), Some(&format!("columns.{name}")));
        }
        menu.append_section(None, &items);
        let reset = gio::SimpleAction::new("reset", None);
        reset.connect_activate(glib::clone!(
            #[weak(rename_to = canvas)]
            self.obj(),
            move |_, _| canvas.imp().reset_columns()
        ));
        actions.add_action(&reset);
        menu.append(Some("Reset Columns"), Some("columns.reset"));
        button.insert_action_group("columns", Some(&actions));
        button.set_menu_model(Some(&menu));
    }

    fn set_column_visible(&self, field: FieldId, shown: bool) -> bool {
        self.finish_edit(true);
        if !self.grid_mut().set_column_visible(field, shown) {
            if !shown && self.grid().borrow().columns() == 1 {
                self.report("At least one column must stay visible.");
            }
            return false;
        }
        self.columns_changed();
        self.schedule_column_save();
        true
    }

    fn reset_columns(&self) {
        self.finish_edit(true);
        self.grid_mut().set_column_layout([]);
        self.widths.borrow_mut().clear();
        self.columns_changed();
        self.rebuild_column_menu();
        self.schedule_column_save();
    }

    fn columns_changed(&self) {
        let obj = self.obj();
        self.update_grid_accessibility();
        self.configure_adjustments(obj.width(), obj.height());
        self.reveal_cursor();
    }

    pub(super) fn schedule_column_save(&self) {
        let controls = &self.column_controls;
        if controls.path.get().is_none() || self.grid().borrow().source::<Records>().is_none() {
            return;
        }
        controls.dirty.set(true);
        if !controls.scheduled.replace(true) {
            glib::idle_add_local_once(glib::clone!(
                #[weak(rename_to = canvas)]
                self.obj(),
                move || {
                    canvas.imp().column_controls.scheduled.set(false);
                    canvas.imp().flush_column_settings();
                }
            ));
        }
    }

    pub(in crate::ui) fn flush_column_settings(&self) {
        let controls = &self.column_controls;
        if !controls.dirty.get() {
            return;
        }
        let path = controls
            .path
            .get()
            .expect("dirty layout has a settings path");
        let grid = self.grid().borrow();
        if grid.source::<Records>().is_some() {
            match Layout::save(&grid, &self.widths.borrow(), path) {
                Ok(()) => {
                    controls.dirty.set(false);
                    if let Some(status) = controls.status.upgrade() {
                        status.set_visible(false);
                    }
                }
                Err(error) if !controls.reported_save_error.replace(true) => {
                    self.report_column_settings(&format!(
                        "Could not save column settings ({error})"
                    ));
                }
                Err(_) => {}
            }
        }
    }
}
