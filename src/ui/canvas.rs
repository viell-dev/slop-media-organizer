mod imp;

#[cfg(test)]
pub(super) use imp::tests::{
    assert_column_states, assert_label, column_list, input, manage_columns_dialog,
};
pub(super) use imp::{BUTTONS, MORE_MENU, MenuCommand};

use gtk::{
    glib,
    prelude::{ObjectExt, RootExt, WidgetExt},
    subclass::prelude::ObjectSubclassIsExt,
};
use media_organizer::{
    folder::{names::Options, release::Words, splitting},
    grid::{FieldId, Grid, RecordId, Source},
    library::LibraryId,
    reorder::To,
    tags::Custom,
};

use super::{
    appearance::Panel,
    column_settings::{FileView, Table},
    soon,
};

pub(crate) use media_organizer::grid::MAX_ROWS;

/// How wide a column is at first, unless its texts are all short.
pub(super) const DEFAULT_WIDTH: i32 = 250;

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
        canvas.imp().set_grid(grid, None);
        canvas
    }

    /// Give the grid the colors of a part of the window. It has those of the file list at first.
    pub(super) fn set_panel(&self, panel: Panel) {
        self.imp().panel.set(panel);
    }

    /// Show `grid` instead of the current one, discarding any open editor and scroll position.
    ///
    /// # Panics
    ///
    /// Panics if the grid has more than [`MAX_ROWS`] rows.
    pub(super) fn set_grid(&self, grid: Grid) {
        check_rows(&grid);
        self.imp().set_grid(grid, None);
    }

    /// Use the columns of the view that contains these files.
    pub(super) fn set_files(&self, grid: Grid, view: FileView, libraries: &[LibraryId]) {
        check_rows(&grid);
        self.imp().set_grid(grid, Some((view, libraries)));
    }

    pub(super) fn scrolled(&self) -> gtk::ScrolledWindow {
        gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .child(self)
            .build()
    }

    pub(super) fn column_status(&self) -> gtk::Label {
        self.imp().column_status()
    }

    /// See [`imp::Canvas::configure_column_settings`].
    pub(super) fn configure_column_settings(&self, table: Table, path: std::path::PathBuf) {
        self.imp().configure_column_settings(table, path);
    }

    /// Give the grid a column for each custom tag, now and as the tags change. See
    /// [`imp::Canvas::follow_custom_tags`].
    pub(super) fn follow_custom_tags(
        &self,
        tags: &std::rc::Rc<super::custom_tags::CustomTags>,
        apply: impl Fn(&mut Grid, &Custom) -> Option<Vec<Option<FieldId>>> + 'static,
    ) {
        self.imp().follow_custom_tags(tags, apply);
    }

    pub(super) fn flush_column_settings(&self) {
        self.imp().flush_column_settings();
    }

    /// Close the open context menu and give up a drag, which would act on something else now.
    pub(super) fn let_go(&self) {
        self.imp().close_menu();
        self.imp().stop_row_drag();
    }

    /// Commit the text of an open cell editor and close it. Returns `false` if it was refused. The
    /// status line has the reason then.
    pub(super) fn commit_edit(&self) -> bool {
        self.imp().finish_edit(true)
    }

    /// Say that a change which the grid took is refused after all. If the text of a cell has lost the
    /// focus to a button, the command of that is not to go on, so [`Self::commit_edit`] returns
    /// `false` once.
    pub(super) fn refuse_change(&self) {
        let focus = self.root().and_then(|root| root.focus());
        let is_within = |widget: gtk::Widget| widget == *self || widget.is_ancestor(self);
        if !focus.is_none_or(is_within) {
            self.imp().note_refusal(false);
        }
    }

    /// Set how **Tags from File Name** starts.
    pub(super) fn set_name_options(&self, options: Options) {
        self.imp().name_options.replace(options);
    }

    /// Count words from the library when the user asks for choices in a release column.
    pub(super) fn connect_library_words(&self, count: impl Fn(&mut Words) + 'static) {
        self.imp()
            .library_words
            .set(Box::new(count))
            .unwrap_or_else(|_| unreachable!());
    }

    /// Set how cells with several artists are split.
    pub(super) fn set_split_rules(&self, rules: splitting::Rules) {
        self.imp().splitting.rules.replace(rules);
    }

    /// Call `keep` with a name that the user no longer wants to be split. It says why that cannot
    /// be kept.
    pub(super) fn connect_never_split(&self, keep: impl Fn(&str) -> Result<(), String> + 'static) {
        let keep_whole = &self.imp().splitting.keep_whole;
        keep_whole.replace(Some(Box::new(keep)));
    }

    pub(super) fn discard_pastes(&self, message: Option<&str>) {
        self.imp().discard_pastes(message);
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

    /// Have the context menu of the rows or the cells offer what `menu` has each time it opens for a
    /// record. That is the one that was clicked, also if others are selected with it. Cells also have
    /// commands of their own.
    pub(super) fn set_context_menu(
        &self,
        menu: impl Fn(Option<RecordId>) -> gtk::gio::MenuModel + 'static,
    ) {
        self.imp().own_menu.replace(Some(Box::new(menu)));
    }

    /// Call `activated` with the record of a row that is double-clicked, or focused when Enter
    /// is pressed, in a grid that selects whole rows.
    pub(super) fn connect_row_activated(&self, activated: impl Fn(RecordId) + 'static) {
        self.imp().row_activated.replace(Some(Box::new(activated)));
    }

    /// Call `changed` after the grid or its selection changes, once the change is complete.
    /// Several changes in a row lead to one call.
    pub(super) fn connect_grid_changed(
        &self,
        changed: impl Fn() + 'static,
    ) -> glib::SignalHandlerId {
        let changed = std::rc::Rc::new(changed);
        let scheduled = std::rc::Rc::new(std::cell::Cell::new(false));
        self.connect_local("grid-changed", false, move |_| {
            // The signal arrives while the grid is borrowed for the change.
            if !scheduled.replace(true) {
                let (changed, scheduled) = (changed.clone(), scheduled.clone());
                soon(move || {
                    scheduled.set(false);
                    changed();
                });
            }
            None
        })
    }

    /// Scroll the focused row or cell into view once the grid has its size, which a grid set
    /// just now does not have yet.
    pub(super) fn reveal_cursor(&self) {
        self.imp().reveal.set(true);
        self.queue_allocate();
    }

    /// The height of a row and of the headings with the current font.
    pub(super) fn row_height(&self) -> i32 {
        self.imp().measure_row()
    }

    /// Let the user drag whole rows to another place, which `dropped` moves the selected ones to.
    /// In other lists, dragging selects rows.
    pub(super) fn connect_rows_dropped(&self, dropped: impl Fn(To) + 'static) {
        self.imp().rows_dropped.replace(Some(Box::new(dropped)));
    }

    /// Scroll a record's row to the middle once the grid has its size, so that those before and
    /// after it can be seen too.
    pub(super) fn center(&self, record: RecordId) {
        self.imp().centered.set(Some(record));
        self.queue_allocate();
    }

    /// Give up scrolling to a record that [`center`](Self::center) was called for, if that has
    /// not been done yet, and return whether it was.
    pub(super) fn cancel_center(&self) -> bool {
        self.imp().centered.take().is_some()
    }

    /// Have the owner undo a change, or redo one if it is called with `false`, as the changes to the
    /// grid are only a part of its own.
    pub(super) fn set_history(&self, step: impl Fn(bool) + 'static) {
        self.imp().history.replace(Some(Box::new(step)));
    }

    /// Read the grid without changing it, so no change is announced.
    pub(super) fn read_grid<R>(&self, f: impl FnOnce(&Grid) -> R) -> R {
        f(&self.imp().grid().borrow())
    }

    /// Mutate the grid and announce the change. Nested calls panic.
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
