use std::{
    cell::{Cell, OnceCell},
    path::PathBuf,
};

use gtk::{glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::{FieldId, Grid};

use crate::ui::column_settings::Layout;

use super::{
    Canvas,
    bulk::{MenuCommand, command},
};

/// The **Columns** menu, with a separator between the groups.
pub(super) static COLUMN_MENU: [&[MenuCommand]; 2] = [
    &[
        command(
            "Manage Columns…",
            "manage-columns",
            &[],
            Canvas::manage_columns,
        ),
        command(
            "Sort by Current Column",
            "sort-column",
            &[],
            Canvas::sort_column,
        ),
    ],
    &[command(
        "Reset Columns",
        "reset-columns",
        &[],
        Canvas::reset_columns,
    )],
];

#[derive(Default)]
pub(super) struct Controls {
    pub(super) status: glib::WeakRef<gtk::Label>,
    path: OnceCell<PathBuf>,
    dirty: Cell<bool>,
    scheduled: Cell<bool>,
    reported_save_error: Cell<bool>,
}

impl Canvas {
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
        if grid.file_columns() {
            self.load_column_layout(&mut grid);
        }
        drop(grid);
        self.columns_changed();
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

    /// Carry the column layout and sort over to a grid replacing one of the same kind.
    pub(super) fn prepare_column_layout(&self, next: &mut Grid, current: &Grid) {
        if next.file_columns() && current.file_columns() {
            next.set_column_layout(current.column_layout());
            next.set_sorting(current.sorting());
        } else {
            self.widths.borrow_mut().clear();
            if next.file_columns() {
                self.load_column_layout(next);
            }
        }
    }

    /// Show or hide a column and return whether it is visible. The last one stays.
    pub(super) fn set_column_visible(&self, field: FieldId, shown: bool) -> bool {
        if self.grid_mut().set_column_visible(field, shown) {
            self.columns_changed();
            self.schedule_column_save();
        } else if !shown && self.grid().borrow().columns() == 1 {
            self.report("At least one column must stay visible.");
            return true;
        }
        shown
    }

    fn reset_columns(&self) {
        self.grid_mut().set_column_layout([]);
        self.widths.borrow_mut().clear();
        self.columns_changed();
        self.schedule_column_save();
    }

    pub(super) fn columns_changed(&self) {
        let obj = self.obj();
        self.update_grid_accessibility();
        self.configure_adjustments(obj.width(), obj.height());
        self.reveal_cursor();
    }

    pub(super) fn schedule_column_save(&self) {
        let controls = &self.column_controls;
        if controls.path.get().is_none() || !self.grid().borrow().file_columns() {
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
        if grid.file_columns() {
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
