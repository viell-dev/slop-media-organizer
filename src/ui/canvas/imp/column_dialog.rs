//! The dialog that orders, shows and hides columns. Changes apply at once.

use gtk::{accessible::Relation, gdk, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::FieldId;

use super::{Canvas, Widget, pixel};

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
            let current = grid.cursor().map(|cursor| grid.field(cursor.column));
            let mut selected = None;
            for (field, shown) in grid.column_layout() {
                let mut title = grid.title(field);
                if grid.read_only_field(field) {
                    title.to_mut().push_str(" (read-only)");
                }
                let row = row(&canvas, field, &title, shown);
                list.append(&row);
                if Some(field) == current {
                    selected = Some(row);
                }
            }
            let note = if grid.selects_rows() {
                "The library shows tag values. Use Edit Tags… to change them."
            } else {
                "Italic headings in the grid mark read-only columns."
            };
            (selected, note)
        };
        list.connect_row_activated(|_, row| {
            let check = row
                .child()
                .and_then(|content| content.first_child())
                .and_downcast::<gtk::CheckButton>()
                .expect("a column row starts with a check button");
            check.set_active(!check.is_active());
        });
        install_drag(&canvas, &list);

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
        content.append(&buttons(&canvas, &list));
        let dialog = gtk::Window::builder()
            .title("Manage Columns")
            .modal(true)
            .transient_for(&window)
            .destroy_with_parent(true)
            .default_width(360)
            .child(&content)
            .build();
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            canvas,
            #[weak]
            dialog,
            #[weak]
            list,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                let alt = modifiers.contains(gdk::ModifierType::ALT_MASK);
                match key {
                    gdk::Key::Escape => dialog.close(),
                    gdk::Key::Up if alt => move_selected(&canvas, &list, -1),
                    gdk::Key::Down if alt => move_selected(&canvas, &list, 1),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        dialog.add_controller(keys);
        if let Some(row) = current {
            list.select_row(Some(&row));
            row.grab_focus();
        }
        dialog.present();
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

fn buttons(canvas: &Widget, list: &gtk::ListBox) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for (label, tooltip, step) in [
        ("Move Up", "Move the selected column left (Alt+Up)", -1),
        ("Move Down", "Move the selected column right (Alt+Down)", 1),
    ] {
        let button = gtk::Button::builder()
            .label(label)
            .tooltip_text(tooltip)
            .build();
        button.connect_clicked(glib::clone!(
            #[weak]
            canvas,
            #[weak]
            list,
            move |_| move_selected(&canvas, &list, step)
        ));
        buttons.append(&button);
    }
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

fn move_selected(canvas: &Widget, list: &gtk::ListBox, step: i32) {
    if let Some(row) = list.selected_row() {
        move_row(canvas, list, row.index(), row.index() + step);
    }
}

/// Move a row and its column and select it. A move past either end does nothing.
fn move_row(canvas: &Widget, list: &gtk::ListBox, from: i32, to: i32) {
    let (Some(row), Some(_)) = (list.row_at_index(from), list.row_at_index(to)) else {
        return;
    };
    if let (Ok(source), Ok(target)) = (usize::try_from(from), usize::try_from(to))
        && source != target
    {
        canvas.imp().move_field(source, target);
        // GTK cannot select a row again that was selected when it left the list.
        list.unselect_row(&row);
        list.remove(&row);
        list.insert(&row, to);
    }
    list.select_row(Some(&row));
    row.grab_focus();
}

/// Let a row be dragged onto another to take its place.
fn install_drag(canvas: &Widget, list: &gtk::ListBox) {
    let source = gtk::DragSource::builder()
        .actions(gdk::DragAction::MOVE)
        .build();
    source.connect_prepare(glib::clone!(
        #[weak]
        list,
        #[upgrade_or]
        None,
        move |source, _, y| {
            let row = list.row_at_y(pixel(y))?;
            source.set_icon(Some(&gtk::WidgetPaintable::new(Some(&row))), 0, 0);
            Some(gdk::ContentProvider::for_value(&row.index().to_value()))
        }
    ));
    list.add_controller(source);

    let target = gtk::DropTarget::new(glib::Type::I32, gdk::DragAction::MOVE);
    target.connect_motion(glib::clone!(
        #[weak]
        list,
        #[upgrade_or]
        gdk::DragAction::empty(),
        move |_, _, y| {
            match list.row_at_y(pixel(y)) {
                Some(row) => list.drag_highlight_row(&row),
                None => list.drag_unhighlight_row(),
            }
            gdk::DragAction::MOVE
        }
    ));
    target.connect_leave(glib::clone!(
        #[weak]
        list,
        move |_| list.drag_unhighlight_row()
    ));
    target.connect_drop(glib::clone!(
        #[weak]
        canvas,
        #[weak]
        list,
        #[upgrade_or]
        false,
        move |_, value, _, y| {
            list.drag_unhighlight_row();
            let (Ok(from), Some(row)) = (value.get(), list.row_at_y(pixel(y))) else {
                return false;
            };
            move_row(&canvas, &list, from, row.index());
            true
        }
    ));
    list.add_controller(target);
}
