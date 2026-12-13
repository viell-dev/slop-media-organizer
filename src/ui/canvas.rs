mod imp;

pub(super) use imp::BULK_ACTIONS;

use gtk::{glib, prelude::WidgetExt, subclass::prelude::ObjectSubclassIsExt};
use slop_media_organizer::grid::{Grid, Source};

pub(crate) const MAX_ROWS: u32 = 1_000_000;

pub(super) const DEFAULT_WIDTH: i32 = 154;

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

impl Canvas {
    // Update the accessible children during allocation, before painting the same state.
    fn refresh(&self) {
        self.queue_allocate();
        self.queue_draw();
    }

    pub(super) fn set_edit_status(&self, label: &gtk::Label) {
        self.imp().edit_status.set(Some(label));
    }

    pub(super) fn new(grid: Grid) -> Self {
        check_rows(&grid);
        let canvas: Self = glib::Object::new();
        canvas.imp().set_grid(grid);
        canvas
    }

    /// Show `grid` instead of the current one, discarding any open editor and scroll position.
    ///
    /// # Panics
    ///
    /// Panics if the grid has more than [`MAX_ROWS`] rows.
    pub(super) fn set_grid(&self, grid: Grid) {
        check_rows(&grid);
        self.imp().set_grid(grid);
    }

    pub(super) fn column_menu(&self) -> gtk::MenuButton {
        self.imp().column_menu()
    }

    pub(super) fn column_status(&self) -> gtk::Label {
        self.imp().column_status()
    }

    pub(super) fn configure_column_settings(&self, path: std::path::PathBuf) {
        self.imp().configure_column_settings(path);
    }

    pub(super) fn flush_column_settings(&self) {
        self.imp().flush_column_settings();
    }

    /// Commit pending text in the tag form or cell editor, and close the cell editor.
    pub(super) fn commit_edit(&self) {
        self.imp().finish_edit(true);
    }

    /// The number of edited cells that have not been saved. An open editor's text is not counted
    /// until it is committed.
    pub(super) fn pending_edits(&self) -> usize {
        self.imp().pending_edits()
    }

    #[cfg(test)]
    pub(super) fn editor(&self) -> Option<gtk::Entry> {
        self.imp().editor()
    }

    /// Mutate the grid and invalidate the form summary. Nested calls panic.
    pub(super) fn with_grid<R>(&self, f: impl FnOnce(&mut Grid) -> R) -> R {
        self.imp().with_grid(f)
    }

    /// Update the grid's data source in place, if it is a `T`, and redraw.
    ///
    /// # Panics
    ///
    /// Panics if the update changes the number of records or fields.
    pub(super) fn update_source<T: Source, R>(
        &self,
        update: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        self.imp().update_source(update)
    }
}

fn check_rows(grid: &Grid) {
    assert!(
        grid.rows() <= MAX_ROWS,
        "grid supports up to {MAX_ROWS} rows"
    );
}
