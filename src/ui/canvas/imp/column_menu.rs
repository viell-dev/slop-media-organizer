use std::{
    cell::{Cell, OnceCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
};

use gtk::{glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::{
    grid::{FieldId, Grid},
    tags::{Custom, Field},
};

use crate::ui::{column_settings::Layout, custom_tags::CustomTags};

use super::{
    Canvas,
    bulk::{MenuCommand, command},
};

/// The field of the grid that shows a tag, if its fields have keys.
pub(super) fn tag_field(grid: &Grid, field: Field) -> Option<FieldId> {
    let key = field.key();
    (0..grid.fields())
        .map(FieldId)
        .find(|&field| grid.field_key(field).as_deref() == Some(&*key))
}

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

    /// Keep the column layout in the file at `path`, and load it if it exists. The grid must
    /// already have the columns of its custom tags, as the file names them.
    pub(in crate::ui) fn configure_column_settings(&self, path: PathBuf) {
        assert!(self.column_controls.path.set(path).is_ok());
        let mut grid = self.grid_mut();
        if grid.has_field_keys() {
            self.load_column_layout(&mut grid);
        }
        drop(grid);
        self.columns_changed();
    }

    /// Give the grid a column for each custom tag of `tags`, now and as they change, and let
    /// **Manage Columns** change them.
    ///
    /// `apply` gives the grid's source the definitions and returns where each of its fields
    /// went, as [`Grid::reshape_source`] does, or `None` if the grid shows something else.
    pub(in crate::ui) fn follow_custom_tags(
        &self,
        tags: &Rc<CustomTags>,
        apply: impl Fn(&mut Grid, &Custom) -> Option<Vec<Option<FieldId>>> + 'static,
    ) {
        self.custom_tags.replace(Some(Rc::clone(tags)));
        let canvas = self.obj().downgrade();
        let previous = std::cell::RefCell::new(tags.current());
        let follow = move |custom: &Custom| {
            let Some(canvas) = canvas.upgrade() else {
                return false;
            };
            let previous = previous.replace(custom.clone());
            canvas.imp().reshape(|grid| {
                let mapping = apply(grid, custom)?;
                // The values of a tag with other keys are other values. An edit made for the
                // previous ones must not be saved or redone over them. The tags refuse such
                // a change while edits are pending, so only history is left to drop, unless
                // another instance of the program made the change.
                for field in previous.rekeyed(custom) {
                    if let Some(field) = tag_field(grid, field) {
                        grid.forget_field(field);
                    }
                }
                Some(mapping)
            });
            true
        };
        follow(&tags.current());
        tags.connect(follow);
        let canvas = self.obj().downgrade();
        tags.guard_edits(move |field| {
            let canvas = canvas.upgrade()?;
            // Text still in an editor would be committed as the columns change.
            canvas.imp().finish_edit(true);
            let grid = canvas.imp().grid().borrow();
            let field = tag_field(&grid, field);
            Some(grid.changes().any(|(cell, _)| Some(cell.field) == field))
        });
    }

    /// Change which fields the grid's source has. What belongs to a field follows it.
    fn reshape(&self, apply: impl FnOnce(&mut Grid) -> Option<Vec<Option<FieldId>>>) {
        // An open editor's cell may be about to go.
        self.finish_edit(true);
        self.heading_drag.set(None);
        let mapping = apply(&mut self.grid_mut());
        let Some(mapping) = mapping else {
            return;
        };
        let widths = self.widths.take();
        self.widths.replace(
            widths
                .into_iter()
                .filter_map(|(field, width)| Some((mapping[field.0]?, width)))
                .collect(),
        );
        // Titles may have changed even where the fields have not.
        self.fields_changed();
        self.columns_changed();
        let same = mapping.len() == self.grid().borrow().fields()
            && mapping
                .iter()
                .enumerate()
                .all(|(from, &to)| to == Some(FieldId(from)));
        if !same {
            self.schedule_column_save();
        }
    }

    /// Drop pastes that are on their way after columns were shown, hidden or replaced, as their
    /// cells can be elsewhere now.
    fn fields_changed(&self) {
        self.grid_generation
            .set(self.grid_generation.get().wrapping_add(1));
    }

    fn load_column_layout(&self, grid: &mut Grid) {
        let Some(path) = self.column_controls.path.get() else {
            return;
        };
        // No file is the normal state until the layout is first changed. Only report other failures.
        if matches!(path.try_exists(), Ok(false)) {
            return;
        }
        match Layout::load(path, grid) {
            Ok(layout) => {
                grid.set_column_layout(layout.order);
                self.widths.replace(layout.widths);
                self.fields_changed();
            }
            Err(error) => self.report_column_settings(&format!(
                "Using default columns. Could not load column settings ({error})"
            )),
        }
    }

    /// Carry the column layout and sort over to a grid replacing one of the same kind. Fields
    /// are matched by key, as the two grids may differ in their custom tags.
    pub(super) fn prepare_column_layout(&self, next: &mut Grid, current: &Grid) {
        if next.has_field_keys() && current.has_field_keys() {
            let fields: HashMap<_, _> = (0..next.fields())
                .map(FieldId)
                .filter_map(|field| Some((next.field_key(field)?.into_owned(), field)))
                .collect();
            let moved = |field| fields.get(&*current.field_key(field)?).copied();
            let layout: Vec<_> = current
                .column_layout()
                .filter_map(|(field, shown)| Some((moved(field)?, shown)))
                .collect();
            let sorting: Vec<_> = current
                .sorting()
                .into_iter()
                .filter_map(|(field, descending)| Some((moved(field)?, descending)))
                .collect();
            let widths = self.widths.take();
            self.widths.replace(
                widths
                    .into_iter()
                    .filter_map(|(field, width)| Some((moved(field)?, width)))
                    .collect(),
            );
            next.set_column_layout(layout);
            next.set_sorting(sorting);
        } else {
            self.widths.borrow_mut().clear();
            if next.has_field_keys() {
                self.load_column_layout(next);
            }
        }
    }

    /// Show or hide a column and return whether it is visible. The last one stays.
    pub(super) fn set_column_visible(&self, field: FieldId, shown: bool) -> bool {
        if self.grid_mut().set_column_visible(field, shown) {
            self.fields_changed();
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
        self.fields_changed();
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
        if controls.path.get().is_none() || !self.grid().borrow().has_field_keys() {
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
        if grid.has_field_keys() {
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
