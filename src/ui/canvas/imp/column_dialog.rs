//! The dialog that orders, shows and hides columns. Changes apply at once.

use gtk::{accessible::Relation, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::FieldId;

use super::{Canvas, Widget};
use crate::ui::{close_on_escape, reorder::Reorder};

impl Canvas {
    pub(super) fn manage_columns(&self) {
        let canvas = self.obj();
        let Some(window) = canvas.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let list = gtk::ListBox::builder()
            // A click selects a row. Its check button, Enter and Space show or hide the column.
            .activate_on_single_click(false)
            .build();
        let (current, note) = {
            let grid = self.grid().borrow();
            let note = if grid.selects_rows() {
                "The library shows tag values. Use Edit Tags… to change them."
            } else {
                "Italic headings in the grid mark read-only columns."
            };
            (grid.cursor().map(|cursor| grid.field(cursor.column)), note)
        };
        list.connect_row_activated(|_, row| {
            let check = row
                .child()
                .and_then(|content| content.first_child())
                .and_downcast::<gtk::CheckButton>()
                .expect("a column row starts with a check button");
            check.set_active(!check.is_active());
        });
        let reorder = Reorder::new(
            &list,
            glib::clone!(
                #[weak]
                canvas,
                move |from, to| canvas.imp().move_field(from, to)
            ),
        );

        let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        content.append(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .max_content_height(800)
                .vexpand(true)
                .has_frame(true)
                .child(&list)
                .build(),
        );
        content.append(
            &gtk::Label::builder()
                .label(note)
                .wrap(true)
                .xalign(0.0)
                .build(),
        );
        let dialog = gtk::Window::builder()
            .title("Manage Columns")
            .modal(true)
            .transient_for(&window)
            .destroy_with_parent(true)
            .default_width(360)
            .child(&content)
            .build();
        content.append(&buttons(&reorder));
        dialog.add_controller(reorder.keys());
        close_on_escape(&dialog);
        fill(&canvas, &list, current);
        dialog.present();
    }

    /// Move a field in the full order, which includes hidden columns.
    fn move_field(&self, from: usize, to: usize) {
        let mut grid = self.grid_mut();
        let mut layout: Vec<_> = grid.column_layout().collect();
        let mut positions = layout
            .iter()
            .enumerate()
            .filter_map(|(i, (f, _))| grid.available(*f).then_some(i));
        let (Some(from), Some(to)) = (positions.clone().nth(from), positions.nth(to)) else {
            return;
        };
        let field = layout.remove(from);
        layout.insert(to, field);
        grid.set_column_layout(layout);
        drop(grid);
        self.columns_changed();
        self.schedule_column_save();
    }
}

/// List the columns in their order and select the row of `select`.
fn fill(canvas: &Widget, list: &gtk::ListBox, select: Option<FieldId>) {
    let mut selected = None;
    let grid = canvas.imp().grid().borrow();
    for (field, _) in grid.column_layout().filter(|(f, _)| grid.available(*f)) {
        let shown = (0..grid.columns()).any(|i| grid.field(i) == field);
        let mut title = grid.title(field);
        if grid.read_only_field(field) {
            title.to_mut().push_str(" (read-only)");
        }
        let row = row(canvas, field, &title, shown);
        list.append(&row);
        if Some(field) == select {
            selected = Some(row);
        }
    }
    drop(grid);
    if let Some(row) = selected {
        list.select_row(Some(&row));
        row.grab_focus();
    }
}

fn row(canvas: &Widget, field: FieldId, title: &str, shown: bool) -> gtk::ListBoxRow {
    let check = gtk::CheckButton::builder()
        .active(shown)
        // The row has the focus and passes activation on.
        .focusable(false)
        .build();
    check.connect_toggled(glib::clone!(
        #[weak]
        canvas,
        move |check| {
            // The grid keeps its last visible column.
            check.set_active(canvas.imp().set_column_visible(field, check.is_active()));
        }
    ));
    let label = gtk::Label::builder()
        .label(title)
        .hexpand(true)
        .xalign(0.0)
        .build();
    check.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    content.append(&check);
    content.append(&label);
    gtk::ListBoxRow::builder().child(&content).build()
}

fn buttons(reorder: &Reorder) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    reorder.add_buttons(
        &buttons,
        "Move the selected column left (Alt+Up)",
        "Move the selected column right (Alt+Down)",
    );
    let close = gtk::Button::builder()
        .label("Close")
        .hexpand(true)
        .halign(gtk::Align::End)
        .build();
    close.connect_clicked(|close| {
        if let Some(dialog) = close.root().and_downcast::<gtk::Window>() {
            dialog.close();
        }
    });
    buttons.append(&close);
    buttons
}
