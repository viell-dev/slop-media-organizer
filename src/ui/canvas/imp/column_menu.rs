use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::{Rc, Weak},
};

use gtk::{glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::Computed,
    grid::{FieldId, Grid},
    tags::{Custom, Field},
    tr, tr_mark,
};

use crate::ui::{
    column_settings::{self, Arrangement, Current, FileLayouts, FileView, Layout, Table, differs},
    computed::{ComputedColumns, Listing, Sample},
    custom_tags::CustomTags,
    presets::Presets,
};

use super::{
    Canvas,
    bulk::{MenuCommand, command},
    column_dialog::Manager,
};

/// The field of the grid that shows a tag, if its fields have keys.
fn tag_field(grid: &Grid, field: Field) -> Option<FieldId> {
    let key = field.key();
    (0..grid.fields())
        .map(FieldId)
        .find(|&field| grid.field_key(field).as_deref() == Some(&*key))
}

/// What concerns the columns, with a separator between the groups.
pub(super) static COLUMN_MENU: [&[MenuCommand]; 2] = [
    &[
        command(
            tr_mark!("Manage Columns"),
            "manage-columns",
            &[],
            Canvas::manage_columns,
        ),
        command(
            tr_mark!("Sort by Current Column"),
            "sort-column",
            &[],
            Canvas::sort_column,
        ),
    ],
    &[command(
        tr_mark!("Reset Columns"),
        "reset-columns",
        &[],
        Canvas::reset_columns,
    )],
];

pub(super) struct Controls {
    pub(super) status: glib::WeakRef<gtk::Label>,
    table: Cell<Table>,
    pub(super) presets: RefCell<Presets<Arrangement>>,
    /// The open dialog **Manage Columns**.
    pub(super) manager: RefCell<Weak<Manager>>,
    /// The columns of the user's own, if the table can have them.
    pub(super) computed: OnceCell<Offered>,
    path: OnceCell<PathBuf>,
    files: RefCell<FileLayouts>,
    dirty: Cell<bool>,
    scheduled: Cell<bool>,
    reported_save_error: Cell<bool>,
}

/// The computed columns of a table.
#[derive(Clone)]
pub(super) struct Offered {
    pub(super) columns: Rc<ComputedColumns>,
    /// What their window has to know about the table.
    pub(super) sample: fn(&Grid) -> Option<Sample>,
}

impl Default for Controls {
    fn default() -> Self {
        let table = Table::default();
        Self {
            status: glib::WeakRef::new(),
            table: Cell::new(table),
            presets: RefCell::new(table.presets()),
            manager: RefCell::default(),
            computed: OnceCell::new(),
            path: OnceCell::new(),
            files: RefCell::default(),
            dirty: Cell::default(),
            scheduled: Cell::default(),
            reported_save_error: Cell::default(),
        }
    }
}

impl Canvas {
    pub(super) fn table(&self) -> Table {
        self.column_controls.table.get()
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

    pub(super) fn report_column_settings(&self, message: &str) {
        if let Some(status) = self.column_controls.status.upgrade() {
            status.set_text(message);
            status.set_visible(true);
        }
    }

    /// Be this table, and keep its column layout in the file at `path`, which is loaded if it
    /// exists. The grid must already have the columns of its custom tags, as the file names them.
    pub(in crate::ui) fn configure_column_settings(&self, table: Table, path: PathBuf) {
        self.close_manager();
        self.column_controls.table.set(table);
        assert!(self.column_controls.path.set(path).is_ok());
        let mut grid = self.grid_mut();
        if grid.has_field_keys() {
            self.load_column_layout(&mut grid);
        }
        drop(grid);
        self.columns_changed(&[]);
    }

    /// Give the grid a column for each custom tag of `tags`, now and as they change. That of a new
    /// tag is shown, after the others.
    ///
    /// `apply` gives the grid's source the definitions and returns where each of its fields
    /// went, as [`Grid::reshape_source`] does, or `None` if the grid shows something else.
    pub(in crate::ui) fn follow_custom_tags(
        &self,
        tags: &Rc<CustomTags>,
        apply: impl Fn(&mut Grid, &Custom) -> Option<Vec<Option<FieldId>>> + 'static,
    ) {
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
            let grid = canvas.imp().grid();
            let field = tag_field(&grid, field);
            Some(grid.changes().any(|(cell, _)| Some(cell.field) == field))
        });
    }

    /// Show the computed columns, now and as they change, and offer to change them. The grid has a
    /// `T`, also after it was replaced.
    pub(in crate::ui) fn follow_computed<T: Listing>(&self, columns: &Rc<ComputedColumns>) {
        let offered = Offered {
            columns: Rc::clone(columns),
            sample: Sample::of::<T>,
        };
        assert!(self.column_controls.computed.set(offered).is_ok());
        let canvas = self.obj().downgrade();
        let follow = move |computed: &Rc<[Computed]>| {
            let Some(canvas) = canvas.upgrade() else {
                return false;
            };
            canvas.imp().reshape(|grid| {
                let mapping = grid.reshape_source(|list: &mut T| list.set_computed(computed));
                // The rows can be in the order of texts that are others now.
                grid.resort();
                mapping
            });
            true
        };
        follow(&columns.current());
        columns.connect(follow);
    }

    /// Close the dialog that lists the columns, as it is about something else now. That happens if it
    /// is open before the library is.
    fn close_manager(&self) {
        if let Some(manager) = self.manager() {
            manager.close();
        }
    }

    fn manager(&self) -> Option<Rc<Manager>> {
        self.column_controls.manager.borrow().upgrade()
    }

    /// Change which fields the grid's source has. What belongs to a field follows it.
    fn reshape(&self, apply: impl FnOnce(&mut Grid) -> Option<Vec<Option<FieldId>>>) {
        // An open editor's cell may be about to go.
        self.finish_edit(true);
        self.heading_drag.set(None);
        let seen = self.columns_in_view();
        let mapping = apply(&mut self.grid_mut());
        let Some(mapping) = mapping else {
            return;
        };
        let seen = seen.into_iter();
        let seen: Vec<_> = seen
            .filter_map(|(field, start)| Some((mapping[field.0]?, start)))
            .collect();
        let widths = self.widths.take();
        self.widths.replace(
            widths
                .into_iter()
                .filter_map(|(field, width)| Some((mapping[field.0]?, width)))
                .collect(),
        );
        // Titles may have changed even where the fields have not.
        self.fields_changed();
        self.columns_changed(&seen);
        if let Some(manager) = self.manager() {
            manager.fill();
        }
        let same = mapping.len() == self.grid().fields()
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
        self.cells.outdate();
    }

    /// Show the default preset, or what the settings have.
    fn load_column_layout(&self, grid: &mut Grid) {
        let controls = &self.column_controls;
        let Some(path) = controls.path.get() else {
            return;
        };
        let table = controls.table.get();
        let layout = Layout::load(path, table, grid).unwrap_or_else(|error| {
            self.report_column_settings(&tr!(
                "Using default columns. Could not load column settings ({error})",
                error
            ));
            Layout::first(path, table, grid)
        });
        grid.start_with_layout(layout.order);
        self.widths.replace(layout.widths);
        controls.presets.replace(layout.presets);
        self.fields_changed();
    }

    /// Carry the column layout and sort over to a grid replacing one of the same kind. Fields
    /// are matched by key, as the two grids may differ in their custom tags.
    pub(super) fn prepare_column_layout(
        &self,
        next: &mut Grid,
        current: &Grid,
        files: Option<FileView>,
    ) {
        let controls = &self.column_controls;
        if let Some(view) = files
            && let Some(path) = controls.path.get()
        {
            let (layout, changed) = controls.files.borrow_mut().choose(
                path,
                view,
                &Current {
                    grid: current,
                    presets: &controls.presets.borrow(),
                    widths: &self.widths.borrow(),
                },
                next,
            );
            if let Some(layout) = layout {
                self.close_manager();
                next.start_with_layout(layout.order);
                next.set_sorting(layout.sorting);
                self.widths.replace(layout.widths);
                controls.presets.replace(layout.presets);
                if changed {
                    self.schedule_column_save();
                }
                return;
            }
        }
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
            next.start_with_layout(layout);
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
        let seen = self.columns_in_view();
        if self.grid_mut().set_column_visible(field, shown) {
            self.fields_changed();
            self.columns_changed(&seen);
            self.schedule_column_save();
        } else if !shown && self.grid().columns() == 1 {
            self.report(tr!("At least one column must stay visible."));
            return true;
        }
        shown
    }

    /// Offer the user's own presets as another table may have left them.
    pub(super) fn update_presets(&self) {
        let controls = &self.column_controls;
        if let Some(path) = controls.path.get() {
            column_settings::load_presets(path, &mut controls.presets.borrow_mut());
        }
    }

    /// Keep the user's own presets, for all tables.
    pub(super) fn store_presets(&self) {
        let controls = &self.column_controls;
        if let Some(path) = controls.path.get()
            && let Err(error) = column_settings::save_presets(path, &controls.presets.borrow())
        {
            // Saving the columns now would take the message away.
            self.report_column_settings(&tr!("Could not save column presets ({error})", error));
            return;
        }
        self.schedule_column_save();
    }

    /// Whether the columns are not as the chosen preset has them.
    pub(super) fn differs_from_preset(&self) -> bool {
        differs(&self.grid(), &self.column_controls.presets.borrow())
    }

    /// Show the columns of the chosen preset. Their widths stay.
    pub(super) fn apply_preset(&self) {
        let layout = {
            let presets = self.column_controls.presets.borrow();
            presets.chosen().layout(&self.grid())
        };
        self.set_column_layout(layout);
    }

    /// Show these columns in this order.
    pub(super) fn set_column_layout(&self, layout: Vec<(FieldId, bool)>) {
        let seen = self.columns_in_view();
        self.grid_mut().set_column_layout(layout);
        self.fields_changed();
        self.columns_changed(&seen);
        self.schedule_column_save();
    }

    /// Go back to the default preset, to the first widths of all columns, or to both.
    pub(super) fn put_columns_back(&self, preset: bool, widths: bool) {
        if widths {
            let seen = self.columns_in_view();
            self.widths.borrow_mut().clear();
            self.columns_changed(&seen);
            self.schedule_column_save();
        }
        if preset {
            self.column_controls.presets.borrow_mut().reset();
            self.apply_preset();
        }
    }

    /// The columns in view, with how far each starts from the first one of the table.
    fn columns_in_view(&self) -> Vec<(FieldId, i32)> {
        let grid = self.grid();
        let columns = self.columns(&grid);
        let width = self.obj().width() - self.gutter();
        let seen = columns.visible(self.offsets().0, width);
        seen.map(|(column, ..)| (grid.field(column), columns.start(column)))
            .collect()
    }

    /// Follow a change of the columns. One of those that were `seen` before it stays where it is in
    /// the view, if one is still shown. It is the one for which the table moves the least. A table that
    /// is not scrolled to the side stays so.
    fn columns_changed(&self, seen: &[(FieldId, i32)]) {
        let obj = self.obj();
        self.update_grid_accessibility();
        let moved = {
            let grid = self.grid();
            let columns = self.columns(&grid);
            let starts =
                (0..grid.columns()).map(|column| (grid.field(column), columns.start(column)));
            let starts: HashMap<_, _> = starts.collect();
            let moves = seen
                .iter()
                .filter_map(|(field, start)| Some(starts.get(field)? - start));
            moves.min_by_key(|by| by.abs()).unwrap_or_default()
        };
        let left = self.horizontal.get().value();
        self.configure_adjustments(obj.width(), obj.height());
        if left > 0.0 {
            // The table can be as wide as this place needs only now.
            self.horizontal.get().set_value(left + f64::from(moved));
        }
    }

    /// Only separate Files layouts keep their sorting between sessions.
    pub(super) fn sort_changed(&self) {
        if self.table() == Table::Files && self.column_controls.files.borrow().separate() {
            self.schedule_column_save();
        }
    }

    pub(super) fn schedule_column_save(&self) {
        let controls = &self.column_controls;
        if controls.path.get().is_none() || !self.grid().has_field_keys() {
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
        let grid = self.grid();
        if grid.has_field_keys() {
            let presets = controls.presets.borrow();
            let current = Current {
                grid: &grid,
                presets: &presets,
                widths: &self.widths.borrow(),
            };
            match controls.files.borrow().save(path, &current) {
                Ok(()) => {
                    controls.dirty.set(false);
                    if let Some(status) = controls.status.upgrade() {
                        status.set_visible(false);
                    }
                }
                Err(error) if !controls.reported_save_error.replace(true) => {
                    self.report_column_settings(&tr!(
                        "Could not save column settings ({error})",
                        error
                    ));
                }
                Err(_) => {}
            }
        }
    }
}
