//! The dialog that orders, shows and hides columns. Changes apply at once.

use std::rc::Rc;

use gtk::{accessible::Relation, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::{
    grid::FieldId,
    tags::{CustomId, Field},
};

use super::{Canvas, Widget};
use crate::ui::{
    close_on_escape,
    custom_tags::{self, CustomTags},
    reorder::Reorder,
};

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
        if let Some(tags) = self.custom_tags.borrow().as_ref() {
            content.append(&custom_tag_buttons(&canvas, &list, &dialog, tags));
        }
        content.append(&buttons(&reorder));
        dialog.add_controller(reorder.keys());
        close_on_escape(&dialog);
        fill(&canvas, &list, current);
        dialog.present();
    }

    /// The custom tag whose column is at `index` of the full column order.
    fn custom_tag_at(&self, index: i32) -> Option<CustomId> {
        let grid = self.grid().borrow();
        let (field, _) = grid.column_layout().nth(usize::try_from(index).ok()?)?;
        match Field::from_key(&grid.field_key(field)?)? {
            Field::Custom(id) => Some(id),
            _ => None,
        }
    }

    /// Move a field in the full order, which includes hidden columns.
    fn move_field(&self, from: usize, to: usize) {
        let mut grid = self.grid_mut();
        let mut layout: Vec<_> = grid.column_layout().collect();
        let field = layout.remove(from);
        layout.insert(to, field);
        grid.set_column_layout(layout);
        drop(grid);
        self.columns_changed();
        self.schedule_column_save();
    }
}

/// List the columns in their order, replacing any rows, and select the row of `select`.
fn fill(canvas: &Widget, list: &gtk::ListBox, select: Option<FieldId>) {
    list.remove_all();
    let mut selected = None;
    let grid = canvas.imp().grid().borrow();
    for (field, shown) in grid.column_layout() {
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

/// The buttons that define, change and remove custom tags. The last two act on the selected
/// row, when it is the column of a custom tag.
fn custom_tag_buttons(
    canvas: &Widget,
    list: &gtk::ListBox,
    dialog: &gtk::Window,
    tags: &Rc<CustomTags>,
) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let button = |label, tooltip| {
        let button = gtk::Button::builder()
            .label(label)
            .use_underline(true)
            .tooltip_text(tooltip)
            .build();
        buttons.append(&button);
        button
    };
    let add = button(
        "_Add Custom Tag…",
        "Add a column for a tag of your own, stored in the files under keys you choose",
    );
    let edit = button(
        "_Edit Custom Tag…",
        "Rename the selected custom tag or change where files store it",
    );
    let remove = button(
        "_Remove Custom Tag…",
        "Remove the selected custom tag's column. Files keep their values",
    );
    for button in [&edit, &remove] {
        button.set_sensitive(false);
    }
    list.connect_row_selected(glib::clone!(
        #[weak]
        canvas,
        #[weak]
        edit,
        #[weak]
        remove,
        move |_, row| {
            let custom = row.is_some_and(|row| canvas.imp().custom_tag_at(row.index()).is_some());
            edit.set_sensitive(custom);
            remove.set_sensitive(custom);
        }
    ));

    // Show the column of a tag that was just saved, by when the grid has it.
    let show = glib::clone!(
        #[weak]
        canvas,
        #[weak]
        list,
        move |id: CustomId| {
            let field =
                super::column_menu::tag_field(&canvas.imp().grid().borrow(), Field::Custom(id));
            fill(&canvas, &list, field);
        }
    );
    add.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        tags,
        #[strong]
        show,
        move |_| custom_tags::dialog::open(&dialog, &tags, None, show.clone())
    ));
    edit.connect_clicked(glib::clone!(
        #[weak]
        canvas,
        #[weak]
        list,
        #[weak]
        dialog,
        #[strong]
        tags,
        move |_| {
            let selected = list
                .selected_row()
                .and_then(|row| canvas.imp().custom_tag_at(row.index()));
            if let Some(tag) = selected.and_then(|id| tags.current().get(id).cloned()) {
                custom_tags::dialog::open(&dialog, &tags, Some(&tag), show.clone());
            }
        }
    ));
    remove.connect_clicked(glib::clone!(
        #[weak]
        canvas,
        #[weak]
        list,
        #[weak]
        dialog,
        #[strong]
        tags,
        move |_| remove_selected(&canvas, &list, &dialog, &tags)
    ));
    buttons
}

/// Remove the custom tag of the selected row once the user has agreed.
fn remove_selected(
    canvas: &Widget,
    list: &gtk::ListBox,
    dialog: &gtk::Window,
    tags: &Rc<CustomTags>,
) {
    let Some(row) = list.selected_row() else {
        return;
    };
    let Some(tag) = canvas
        .imp()
        .custom_tag_at(row.index())
        .and_then(|id| tags.current().get(id).cloned())
    else {
        return;
    };
    let index = row.index();
    let (canvas, list, dialog, tags) = (
        canvas.clone(),
        list.clone(),
        dialog.clone(),
        Rc::clone(tags),
    );
    glib::spawn_future_local(async move {
        let confirm = gtk::AlertDialog::builder()
            .modal(true)
            .message(format!("Remove the custom tag “{}”?", tag.name))
            .detail(
                "Its column is removed from the library and the tag editor, along with unsaved \
                 edits in it. Files keep the values they store.",
            )
            .buttons(["Cancel", "Remove"])
            .cancel_button(0)
            .default_button(0)
            .build();
        if confirm.choose_future(Some(&dialog)).await != Ok(1) {
            return;
        }
        let mut custom = tags.current();
        custom.remove(tag.id);
        if let Err(error) = tags.store(&custom) {
            gtk::AlertDialog::builder()
                .modal(true)
                .message("Could not remove the custom tag")
                .detail(error.to_string())
                .build()
                .show(Some(&dialog));
            return;
        }
        fill(&canvas, &list, None);
        // Stay where the removed row was, or on the last row.
        let next = (0..=index).rev().find_map(|index| list.row_at_index(index));
        if let Some(row) = next {
            list.select_row(Some(&row));
            row.grab_focus();
        }
    });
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
