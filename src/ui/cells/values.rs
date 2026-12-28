//! The list of values of one text tag. The table and the form can use the same dialog.

use std::{cell::RefCell, rc::Rc};

use gtk::{accessible::Property, glib, pango, prelude::*, subclass::prelude::*};
use media_organizer::{folder::values, grid::CellId};

use super::{Cells, entry_limit, split::song};
use crate::ui::{dialog, icons::Icon};

/// Apply the rules to each selected cell separately, as one undoable command.
pub(in crate::ui) fn split_selected(cells: &Cells) {
    let rules = cells.imp().value_rules.borrow();
    cells.run_bulk(|grid| values::split_selected(grid, &rules));
}

/// Edit one cell.
pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window, cell: CellId) {
    open_for(cells, parent, cell, vec![cell]);
}

/// Take the values of one cell and apply the result to all the targets, as for a locked field.
pub(in crate::ui) fn open_for(
    cells: &Cells,
    parent: &gtk::Window,
    cell: CellId,
    targets: Vec<CellId>,
) {
    let grid = cells.grid();
    let rules = cells.imp().value_rules.borrow();
    let Some(mut proposed) = values::proposed(&grid, cell, &rules) else {
        let reason = if grid.has_splits(cell.field) {
            "Use Split Cell for artists and their sort orders"
        } else if values::available(&grid, cell) {
            "To divide this text, turn on splitting at NUL characters in Multiple Values"
        } else {
            "Choose an editable text tag such as Genre or Label"
        };
        parent.error_bell();
        cells.report(reason);
        return;
    };
    if proposed.iter().any(|text| !entry_limit::fits(text)) {
        cells.report("A value is too long to edit here. The cell was left unchanged");
        return;
    }
    cells.report("");
    let title = format!(
        "Split {} of “{}”",
        grid.title(cell.field),
        song(&grid, cell)
    );
    let (window, content) = dialog::titled(parent, Icon::Split, &title, 520);
    let text = grid.value(cell);
    let original = gtk::Label::builder()
        .label(text.as_ref())
        .selectable(true)
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .max_width_chars(50)
        .tooltip_text(text.as_ref())
        .build();
    original.add_css_class("heading");
    original.set_visible(!text.is_empty());
    content.append(&original);
    let together = targets.iter().any(|&cell| !values::multiple(&grid, cell));
    let list = List::new(&content, together);
    if proposed.is_empty() {
        proposed.push(String::new());
    }
    for value in proposed {
        list.insert(-1, &value);
    }
    list.select(0);
    let apply = &list.apply;
    dialog::buttons(&window, &content, apply);
    let generation = cells.generation();
    apply.connect_clicked(glib::clone!(
        #[weak]
        list,
        #[weak]
        window,
        #[weak]
        cells,
        move |_| {
            if generation == cells.generation() {
                let values = list.texts();
                cells.run_bulk(|grid| values::apply(grid, &targets, &values));
            }
            window.close();
        }
    ));
    window.present();
    let keep = RefCell::new(Some(list));
    window.connect_close_request(move |_| {
        keep.take();
        glib::Propagation::Proceed
    });
}

struct List {
    rows: gtk::ListBox,
    remove: gtk::Button,
    up: gtk::Button,
    down: gtk::Button,
    message: gtk::Label,
    together: bool,
    apply: gtk::Button,
}

impl List {
    fn new(content: &gtk::Box, together: bool) -> Rc<Self> {
        let rows = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .build();
        rows.update_property(&[Property::Label("Values")]);
        let scrolled = dialog::scrolled(&rows)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .min_content_height(100)
            .max_content_height(320)
            .vexpand(true)
            .has_frame(true)
            .build();
        content.append(&scrolled);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let button = |label| {
            let button = gtk::Button::with_mnemonic(label);
            buttons.append(&button);
            button
        };
        let add = button("_Add");
        let list = Rc::new(Self {
            rows,
            remove: button("_Remove"),
            up: button("Move _Up"),
            down: button("Move _Down"),
            message: gtk::Label::builder().xalign(0.0).wrap(true).build(),
            together,
            apply: gtk::Button::with_mnemonic("_Apply"),
        });
        content.append(&buttons);
        content.append(&list.message);
        list.rows.connect_row_selected(glib::clone!(
            #[weak]
            list,
            move |_, _| list.update()
        ));
        add.connect_clicked(glib::clone!(
            #[weak]
            list,
            move |_| {
                let index = list.rows.selected_row().map_or(0, |row| row.index() + 1);
                list.insert(index, "");
                list.select(index);
            }
        ));
        for (button, step) in [(&list.remove, 0), (&list.up, -1), (&list.down, 1)] {
            button.connect_clicked(glib::clone!(
                #[weak]
                list,
                move |_| list.move_or_remove(step)
            ));
        }
        list
    }

    fn insert(self: &Rc<Self>, index: i32, value: &str) {
        let entry = gtk::Entry::builder()
            .text(value)
            .hexpand(true)
            .activates_default(true)
            .build();
        let row = gtk::ListBoxRow::builder()
            .activatable(false)
            .focusable(false)
            .child(&entry)
            .build();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(glib::clone!(
            #[weak(rename_to = rows)]
            self.rows,
            #[weak]
            row,
            move |_| rows.select_row(Some(&row))
        ));
        entry.add_controller(focus);
        let cut = entry_limit::watch(&entry);
        entry.connect_changed(glib::clone!(
            #[weak(rename_to = list)]
            self,
            move |entry| {
                if cut.get() {
                    entry.add_css_class("error");
                } else {
                    entry.remove_css_class("error");
                }
                list.update();
            }
        ));
        self.rows.insert(&row, index);
    }

    fn move_or_remove(&self, step: i32) {
        let Some(row) = self.rows.selected_row() else {
            return;
        };
        let index = row.index() + step;
        // A removed row can keep its selected state when reinserted, leaving the list
        // without a current row for the next command.
        self.rows.unselect_row(&row);
        self.rows.remove(&row);
        if step != 0 {
            self.rows.insert(&row, index);
        }
        self.select(index);
    }

    fn select(&self, index: i32) {
        let row = self
            .rows
            .row_at_index(index)
            .or_else(|| self.rows.row_at_index(index - 1));
        if let Some(row) = row {
            self.rows.select_row(Some(&row));
            if let Some(entry) = row.child() {
                entry.grab_focus();
            }
        }
        for (index, entry) in self.entries().enumerate() {
            entry.update_property(&[Property::Label(&format!("Value {}", index + 1))]);
        }
        self.update();
    }

    fn entries(&self) -> impl Iterator<Item = gtk::Entry> + '_ {
        (0..).map_while(|index| self.rows.row_at_index(index)?.child()?.downcast().ok())
    }

    fn texts(&self) -> Vec<String> {
        self.entries().map(|entry| entry.text().into()).collect()
    }

    fn update(&self) {
        let selected = self.rows.selected_row().map(|row| row.index());
        self.remove.set_sensitive(selected.is_some());
        self.up.set_sensitive(selected.is_some_and(|i| i > 0));
        self.down
            .set_sensitive(selected.is_some_and(|i| self.rows.row_at_index(i + 1).is_some()));
        let cut = self.entries().any(|entry| entry.has_css_class("error"));
        let empty = self.entries().any(|entry| entry.text().trim().is_empty());
        self.apply.set_sensitive(!cut && !empty);
        self.message.set_text(if cut {
            "A value is too long. Clear it and enter a shorter text."
        } else if empty {
            "Fill in the empty value or remove it."
        } else if self.rows.row_at_index(0).is_none() {
            "Apply clears the tag."
        } else if self.together && self.rows.row_at_index(1).is_some() {
            "Where the tag holds only one value, Save joins these with a semicolon and a space."
        } else {
            "Each row is one value. You can undo the edit before saving."
        });
    }
}
