//! The dialogs that arrange the columns of a table and put them back. Changes apply at once.

#[cfg(test)]
pub(super) mod tests;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::{Column, Computed},
    grid::FieldId,
    tr, tr_count,
};

use super::{Canvas, Widget, column_menu::Offered, marked_title, spoken_title};
use crate::ui::{
    check_list,
    column_settings::Arrangement,
    computed, dialog,
    icons::Icon,
    presets::{Presets, Presettable, Row},
    remove_rows,
    reorder::Together,
};

/// The open dialog **Manage Columns**.
pub(super) struct Manager {
    window: glib::WeakRef<gtk::Window>,
    canvas: Widget,
    list: gtk::ListBox,
    together: Rc<Together>,
    presets: Rc<Row<Self>>,
    /// The row of each column that can be shown.
    rows: RefCell<Vec<(FieldId, gtk::ListBoxRow)>>,
    /// Whether the check boxes are being set to what the grid shows.
    filling: Cell<bool>,
    /// What changes and deletes the selected computed column.
    edit: gtk::Button,
    delete: gtk::Button,
}

impl Canvas {
    pub(super) fn manage_columns(&self) {
        let canvas = self.obj();
        let Some(parent) = canvas.root().and_downcast::<gtk::Window>() else {
            return;
        };
        self.update_presets();
        // Translators: {table} is Files, Playlist or Edit Tags.
        let title = tr!("Manage Columns · {table}", table = self.table().name());
        let (window, content) = dialog::titled(&parent, Icon::Columns, &title, 546);
        dialog::set_height(&window, 716);
        dialog::set_panel(&window, self.panel.get());

        let list = check_list::new();
        list.update_property(&[Property::Label(tr!("Columns"))]);
        list.add_css_class("column-list");
        let together = Together::new(&list);
        let button = |label| gtk::Button::builder().label(label).build();
        let manager = Rc::new_cyclic(|manager| Manager {
            window: window.downgrade(),
            canvas: canvas.clone(),
            list: list.clone(),
            together: Rc::clone(&together),
            presets: Row::new(manager.clone()),
            rows: RefCell::default(),
            filling: Cell::default(),
            edit: button(tr!("Edit")),
            delete: button(tr!("Delete")),
        });
        let controls = &self.column_controls;
        controls.manager.replace(Rc::downgrade(&manager));
        let presets = &manager.presets.widget;
        // The columns of generated rows have no names to keep them by.
        presets.set_visible(self.grid().has_field_keys());
        content.append(presets);
        content.append(
            &dialog::scrolled(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .has_frame(true)
                .build(),
        );
        content.append(
            &gtk::Label::builder()
                .label(tr!(
                    "Shift-click for a range or Ctrl-click to select individual columns."
                ))
                .wrap(true)
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build(),
        );
        if let Some(offered) = controls.computed.get() {
            content.append(&manager.computed(offered));
        }
        content.append(&buttons(&window, &list, &together));
        window.add_controller(together.keys());

        together.connect_moved(glib::clone!(
            #[weak]
            manager,
            move || {
                manager.reorder();
                manager.presets.update();
            }
        ));
        manager.fill();
        // The widgets only have weak references to it.
        let open = RefCell::new(Some(manager));
        window.connect_destroy(move |_| drop(open.take()));
        window.present();
    }

    /// Ask what to put back, starting with the columns alone.
    pub(super) fn reset_columns(&self) {
        let canvas = self.obj();
        let Some(parent) = canvas.root().and_downcast::<gtk::Window>() else {
            return;
        };
        // Translators: {table} is Files, Playlist or Edit Tags.
        let title = tr!("Reset Columns · {table}", table = self.table().name());
        let (window, content) = dialog::titled(&parent, Icon::Columns, &title, 374);
        dialog::set_panel(&window, self.panel.get());
        let [preset, sizes, both] = [
            tr!("Column _preset only"),
            tr!("Column _sizes only"),
            tr!("_Both preset and sizes"),
        ]
        .map(gtk::CheckButton::with_mnemonic);
        content.set_spacing(14);
        let choices = gtk::Box::new(gtk::Orientation::Vertical, 7);
        for choice in [&preset, &sizes, &both] {
            if choice != &preset {
                choice.set_group(Some(&preset));
            }
            choices.append(choice);
        }
        content.append(&choices);
        preset.set_active(true);
        let default = {
            let presets = self.column_controls.presets.borrow();
            tr!("Default preset: {name}", name = presets.default_name())
        };
        content.append(
            &gtk::Label::builder()
                .label(default)
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build(),
        );
        let reset = gtk::Button::with_mnemonic(tr!("_Reset"));
        reset.add_css_class("suggested-action");
        dialog::buttons(&window, &content, &reset);
        reset.connect_clicked(glib::clone!(
            #[weak]
            canvas,
            #[weak]
            window,
            #[weak]
            preset,
            move |_| {
                canvas
                    .imp()
                    .put_columns_back(!sizes.is_active(), !preset.is_active());
                window.close();
            }
        ));
        window.present();
        preset.grab_focus();
    }
}

impl Manager {
    pub(super) fn close(&self) {
        if let Some(window) = self.window.upgrade() {
            window.close();
        }
    }

    /// List the columns that there are now, in their order, and select the one with the focus.
    pub(super) fn fill(self: &Rc<Self>) {
        remove_rows(&self.list);
        let fields: Vec<_> = {
            let grid = self.canvas.imp().grid();
            let fields = grid.column_layout().map(|(field, _)| field);
            fields.filter(|&field| grid.available(field)).collect()
        };
        let rows = fields.into_iter().map(|field| (field, self.row(field)));
        let rows: Vec<_> = rows.collect();
        for (_, row) in &rows {
            self.list.append(row);
        }
        self.rows.replace(rows);
        self.presets.update();
        self.select_focused();
    }

    /// The row of a column.
    fn row(self: &Rc<Self>, field: FieldId) -> gtk::ListBoxRow {
        let label = {
            let grid = self.canvas.imp().grid();
            let [title, spoken] = [marked_title, spoken_title].map(|title| {
                let title = title(&grid, field);
                if grid.read_only_field(field) {
                    // Translators: {title} is a column whose values cannot be edited.
                    tr!("{title} (read-only)", title).into()
                } else {
                    title
                }
            });
            let label = gtk::Label::new(Some(&title));
            label.update_property(&[Property::Label(&spoken)]);
            label
        };
        let (content, check) = check_list::content(&label, is_shown(&self.canvas, field));
        content.append(&self.together.grip());
        check.connect_toggled(glib::clone!(
            #[weak(rename_to = manager)]
            self,
            move |check| {
                if !manager.filling.get() {
                    // The grid keeps its last visible column.
                    let canvas = manager.canvas.imp();
                    check.set_active(canvas.set_column_visible(field, check.is_active()));
                    manager.presets.update();
                }
            }
        ));
        gtk::ListBoxRow::builder().child(&content).build()
    }

    /// Select the row of the column with the focus, or the first one in a table without rows.
    fn select_focused(&self) {
        let grid = self.canvas.imp().grid();
        let focused = grid.cursor().map(|cursor| grid.field(cursor.column));
        drop(grid);
        self.select(|field| Some(field) == focused);
    }

    /// Only select the row of a column, or the first one if there is none.
    fn select(&self, wanted: impl Fn(FieldId) -> bool) {
        let rows = self.rows.borrow().clone();
        let row = rows.iter().find(|(field, _)| wanted(*field));
        if let Some((_, row)) = row.or(rows.first()) {
            self.list.unselect_all();
            self.list.select_row(Some(row));
            row.grab_focus();
        }
    }

    /// The buttons for the computed columns.
    fn computed(self: &Rc<Self>, offered: &Offered) -> gtk::Box {
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let new = gtk::Button::builder()
            .label(tr!("New Column"))
            .tooltip_text(tr!("Make a column that shows several tags in one text"))
            .build();
        for button in [&new, &self.edit, &self.delete] {
            buttons.append(button);
        }
        new.connect_clicked(glib::clone!(
            #[weak(rename_to = manager)]
            self,
            #[strong]
            offered,
            move |_| manager.edit_column(&offered, None)
        ));
        self.edit.connect_clicked(glib::clone!(
            #[weak(rename_to = manager)]
            self,
            #[strong]
            offered,
            move |_| {
                if let Some(column) = manager.selected(&offered) {
                    manager.edit_column(&offered, Some(column));
                }
            }
        ));
        self.delete.connect_clicked(glib::clone!(
            #[weak(rename_to = manager)]
            self,
            #[strong]
            offered,
            move |_| manager.delete_column(&offered)
        ));
        self.list.connect_selected_rows_changed(glib::clone!(
            #[weak(rename_to = manager)]
            self,
            #[strong]
            offered,
            move |_| {
                let one = manager.selected(&offered).is_some();
                manager.edit.set_sensitive(one);
                manager.delete.set_sensitive(one);
            }
        ));
        buttons
    }

    /// The selected computed column, if nothing else is selected.
    fn selected(&self, offered: &Offered) -> Option<Computed> {
        let selected = self.list.selected_rows();
        let [row] = &*selected else { return None };
        let rows = self.rows.borrow();
        let (field, _) = rows.iter().find(|(_, other)| other == row)?;
        let grid = self.canvas.imp().grid();
        let key = grid.field_key(*field)?;
        let columns = offered.columns.current();
        let mut columns = columns.iter();
        let column = columns.find(|column| Column::Computed(column.id).key() == key);
        column.cloned()
    }

    /// Open the window for a computed column, or for a new one. The table shows a new one at once, after
    /// the others that it shows.
    fn edit_column(self: &Rc<Self>, offered: &Offered, column: Option<Computed>) {
        let sample = (offered.sample)(&self.canvas.imp().grid());
        let (Some(window), Some(sample)) = (self.window.upgrade(), sample) else {
            return;
        };
        let new = column.is_none();
        let done = glib::clone!(
            #[weak(rename_to = manager)]
            self,
            move |id| {
                let key = Column::Computed(id).key();
                let field = {
                    let grid = manager.canvas.imp().grid();
                    let mut fields = (0..grid.fields()).map(FieldId);
                    fields.find(|field| grid.field_key(*field).as_ref() == Some(&key))
                };
                if let Some(field) = field.filter(|_| new) {
                    let canvas = manager.canvas.imp();
                    let mut layout: Vec<_> = canvas.grid().column_layout().collect();
                    layout.retain(|(other, _)| *other != field);
                    let last = layout.iter().rposition(|(_, shown)| *shown);
                    layout.insert(last.map_or(0, |last| last + 1), (field, true));
                    canvas.set_column_layout(layout);
                    manager.fill();
                }
                manager.select(|other| Some(other) == field);
            }
        );
        computed::dialog::open(&window, &offered.columns, column, sample, done);
    }

    fn delete_column(self: &Rc<Self>, offered: &Offered) {
        let (Some(window), Some(column)) = (self.window.upgrade(), self.selected(offered)) else {
            return;
        };
        let (columns, id) = (Rc::clone(&offered.columns), column.id);
        let canvas = self.canvas.downgrade();
        dialog::ask_to_delete(
            &window,
            tr!("Delete Column"),
            column.display_name(),
            move || {
                if let (Err(error), Some(canvas)) = (columns.delete(id), canvas.upgrade()) {
                    let message = tr!("Could not delete the column ({error})", error);
                    canvas.imp().report_column_settings(&message);
                }
            },
        );
    }

    /// Give the grid the order of the rows. Columns without a row keep their places.
    fn reorder(&self) {
        let mut rows = self.rows.borrow().clone();
        rows.sort_by_key(|(_, row)| row.index());
        let mut fields = rows.into_iter().map(|(field, _)| field);
        let canvas = self.canvas.imp();
        let layout: Vec<_> = {
            let grid = canvas.grid();
            let before: Vec<_> = grid.column_layout().collect();
            let layout = before.iter().map(|&(field, _)| {
                if grid.available(field) {
                    fields.next().expect("each available column has a row")
                } else {
                    field
                }
            });
            let shows = |field| before.contains(&(field, true));
            layout.map(|field| (field, shows(field))).collect()
        };
        canvas.set_column_layout(layout);
    }
}

impl Presettable for Manager {
    type Value = Arrangement;

    fn presets(&self) -> &RefCell<Presets<Arrangement>> {
        &self.canvas.imp().column_controls.presets
    }

    fn current(&self, former: &Arrangement) -> Arrangement {
        let canvas = self.canvas.imp();
        let current = Arrangement::of(&canvas.grid());
        if canvas.column_controls.computed.get().is_some() {
            current
        } else {
            // This table does not know them, but the others that offer the preset do.
            current.with_computed_of(former)
        }
    }

    fn changed(&self) -> bool {
        self.canvas.imp().differs_from_preset()
    }

    fn apply(&self) {
        let canvas = self.canvas.imp();
        canvas.apply_preset();
        let order: Vec<_> = {
            let grid = canvas.grid();
            grid.column_layout().map(|(field, _)| field).collect()
        };
        let mut rows = self.rows.borrow().clone();
        rows.sort_by_key(|(field, _)| order.iter().position(|other| other == field));
        self.filling.set(true);
        for (field, row) in &rows {
            if let Some(check) = check_list::check_of(row) {
                check.set_active(is_shown(&self.canvas, *field));
            }
        }
        self.filling.set(false);
        self.together.arrange(rows.into_iter().map(|(_, row)| row));
    }

    fn store(&self) {
        self.canvas.imp().store_presets();
    }
}

fn is_shown(canvas: &Widget, field: FieldId) -> bool {
    let grid = canvas.imp().grid();
    (0..grid.columns()).any(|column| grid.field(column) == field)
}

/// The end of the dialog: moving the selected columns, how many those are, and **Close**.
fn buttons(window: &gtk::Window, list: &gtk::ListBox, together: &Rc<Together>) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let [up, down] = together.buttons(
        tr!("Move the selected columns left (Alt+Up)"),
        tr!("Move the selected columns right (Alt+Down)"),
    );
    let count = gtk::Label::builder()
        .css_classes(["dim-label"])
        .margin_start(6)
        .hexpand(true)
        .xalign(0.0)
        .build();
    let update = glib::clone!(
        #[weak]
        count,
        move |list: &gtk::ListBox| {
            count.set_text(&tr_count!(
                // Translators: Columns.
                "{count} selected",
                "{count} selected",
                count = list.selected_rows().len()
            ));
        }
    );
    update(list);
    list.connect_selected_rows_changed(update);
    let close = gtk::Button::with_mnemonic(tr!("_Close"));
    dialog::close_on_click(&close, window);
    for widget in [
        up.upcast_ref::<gtk::Widget>(),
        down.upcast_ref(),
        count.upcast_ref(),
        close.upcast_ref(),
    ] {
        buttons.append(widget);
    }
    buttons
}
