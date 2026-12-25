//! The dialogs that arrange the columns of a table and put them back. Changes apply at once.

#[cfg(test)]
pub(super) mod tests;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::grid::FieldId;

use super::{Canvas, Widget};
use crate::ui::{
    check_list,
    column_settings::Arrangement,
    dialog,
    icons::Icon,
    presets::{Presets, Presettable, Row},
    reorder::Together,
};

/// The open dialog **Manage Columns**.
struct Manager {
    canvas: Widget,
    list: gtk::ListBox,
    together: Rc<Together>,
    /// The row of each column that can be shown.
    rows: Vec<(FieldId, gtk::ListBoxRow)>,
    /// Whether the check boxes are being set to what the grid shows.
    filling: Cell<bool>,
}

impl Canvas {
    pub(super) fn manage_columns(&self) {
        let canvas = self.obj();
        let Some(parent) = canvas.root().and_downcast::<gtk::Window>() else {
            return;
        };
        self.update_presets();
        let title = format!("Manage Columns · {}", self.table().name());
        let (window, content) = dialog::titled(&parent, Icon::Columns, &title, 546);
        window.set_default_height(716);
        dialog::set_panel(&window, self.panel.get());
        self.column_controls.manager.set(Some(&window));

        let list = check_list::new();
        list.update_property(&[Property::Label("Columns")]);
        list.add_css_class("column-list");
        let together = Together::new(&list);
        let manager = Rc::new(Manager::new(&canvas, &list, &together));
        let presets = Row::new(Rc::downgrade(&manager));
        // The columns of generated rows have no names to keep them by.
        presets
            .widget
            .set_visible(self.grid().borrow().has_field_keys());
        content.append(&presets.widget);
        content.append(
            &dialog::scrolled(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .has_frame(true)
                .build(),
        );
        content.append(
            &gtk::Label::builder()
                .label("Shift-click for a range or Ctrl-click to select individual columns.")
                .wrap(true)
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build(),
        );
        content.append(&buttons(&window, &list, &together));
        window.add_controller(together.keys());

        together.connect_moved(glib::clone!(
            #[weak]
            manager,
            #[weak]
            presets,
            move || {
                manager.reorder();
                presets.update();
            }
        ));
        for (field, row) in &manager.rows {
            let field = *field;
            let check = check_list::check_of(row).expect("each row has a check box");
            check.connect_toggled(glib::clone!(
                #[weak]
                manager,
                #[weak]
                presets,
                move |check| {
                    if !manager.filling.get() {
                        // The grid keeps its last visible column.
                        let canvas = manager.canvas.imp();
                        check.set_active(canvas.set_column_visible(field, check.is_active()));
                        presets.update();
                    }
                }
            ));
        }
        presets.update();
        manager.select_focused();
        // The widgets only have weak references to these.
        let open = RefCell::new(Some((manager, presets)));
        window.connect_destroy(move |_| drop(open.take()));
        window.present();
    }

    /// Ask what to put back, starting with the columns alone.
    pub(super) fn reset_columns(&self) {
        let canvas = self.obj();
        let Some(parent) = canvas.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let title = format!("Reset Columns · {}", self.table().name());
        let (window, content) = dialog::titled(&parent, Icon::Columns, &title, 374);
        dialog::set_panel(&window, self.panel.get());
        let [preset, sizes, both] = [
            "Column _preset only",
            "Column _sizes only",
            "_Both preset and sizes",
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
            format!("Default preset: {}", presets.default_name())
        };
        content.append(
            &gtk::Label::builder()
                .label(default)
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build(),
        );
        let reset = gtk::Button::with_mnemonic("_Reset");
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
    /// List the columns in their order.
    fn new(canvas: &Widget, list: &gtk::ListBox, together: &Rc<Together>) -> Self {
        let grid = canvas.imp().grid().borrow();
        let mut rows = Vec::new();
        for (field, _) in grid.column_layout().filter(|(f, _)| grid.available(*f)) {
            let mut title = grid.title(field);
            if grid.read_only_field(field) {
                title.to_mut().push_str(" (read-only)");
            }
            let label = gtk::Label::new(Some(&title));
            let (content, _) = check_list::content(&label, is_shown(canvas, field));
            content.append(&together.grip());
            let row = gtk::ListBoxRow::builder().child(&content).build();
            list.append(&row);
            rows.push((field, row));
        }
        drop(grid);
        Self {
            canvas: canvas.clone(),
            list: list.clone(),
            together: together.clone(),
            rows,
            filling: Cell::default(),
        }
    }

    /// Select the row of the column with the focus, or the first one in a table without rows.
    fn select_focused(&self) {
        let grid = self.canvas.imp().grid().borrow();
        let focused = grid.cursor().map(|cursor| grid.field(cursor.column));
        drop(grid);
        let mut rows = self.rows.iter();
        let row = rows.find(|(field, _)| Some(*field) == focused);
        if let Some((_, row)) = row.or(self.rows.first()) {
            self.list.select_row(Some(row));
            row.grab_focus();
        }
    }

    /// Give the grid the order of the rows. Columns without a row keep their places.
    fn reorder(&self) {
        let mut rows = self.rows.clone();
        rows.sort_by_key(|(_, row)| row.index());
        let mut fields = rows.into_iter().map(|(field, _)| field);
        let canvas = self.canvas.imp();
        let layout: Vec<_> = {
            let grid = canvas.grid().borrow();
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

    fn current(&self) -> Arrangement {
        Arrangement::of(&self.canvas.imp().grid().borrow())
    }

    fn changed(&self) -> bool {
        self.canvas.imp().differs_from_preset()
    }

    fn apply(&self) {
        let canvas = self.canvas.imp();
        canvas.apply_preset();
        let order: Vec<_> = {
            let grid = canvas.grid().borrow();
            grid.column_layout().map(|(field, _)| field).collect()
        };
        let mut rows = self.rows.clone();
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
    let grid = canvas.imp().grid().borrow();
    (0..grid.columns()).any(|column| grid.field(column) == field)
}

/// The end of the dialog: moving the selected columns, how many those are, and **Close**.
fn buttons(window: &gtk::Window, list: &gtk::ListBox, together: &Rc<Together>) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let [up, down] = together.buttons(
        "Move the selected columns left (Alt+Up)",
        "Move the selected columns right (Alt+Down)",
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
            count.set_text(&format!("{} selected", list.selected_rows().len()));
        }
    );
    update(list);
    list.connect_selected_rows_changed(update);
    let close = gtk::Button::with_mnemonic("_Close");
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
