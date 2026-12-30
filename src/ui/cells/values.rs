//! The list of values of one text tag. The table and the form can use the same dialog.

use std::{cell::RefCell, rc::Rc};

use gtk::{accessible::Property, glib, pango, prelude::*, subclass::prelude::*};
use media_organizer::{folder::values, grid::CellId, tr};

use super::{Cells, entry_limit, rows::Rows, split::songs};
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
        let reason = if values::available(&grid, cell) {
            tr!("To split this text, turn on NUL characters under Settings → Multiple Values")
        } else {
            tr!("Choose a cell of artists, or of a tag with several values such as Genre or Label")
        };
        parent.error_bell();
        cells.report(reason);
        return;
    };
    if proposed.iter().any(|text| !entry_limit::fits(text)) {
        cells.report(tr!(
            "A value is too long to edit here. The cell was left unchanged"
        ));
        return;
    }
    cells.report("");
    let title = tr!(
        "Split {tag} of {songs}",
        tag = grid.title(cell.field),
        songs = songs(&grid, cell, targets.len())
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
    list.rows.select(0);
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
    list.rows.fit();
    let keep = RefCell::new(Some(list));
    window.connect_close_request(move |_| {
        keep.take();
        glib::Propagation::Proceed
    });
}

struct List {
    rows: Rc<Rows>,
    message: gtk::Label,
    together: bool,
    apply: gtk::Button,
}

impl List {
    fn new(content: &gtk::Box, together: bool) -> Rc<Self> {
        let rows = Rows::new(content, tr!("Values"), None);
        let list = Rc::new(Self {
            rows,
            message: gtk::Label::builder().xalign(0.0).wrap(true).build(),
            together,
            apply: gtk::Button::with_mnemonic(tr!("_Apply")),
        });
        content.append(&list.message);
        list.rows.connect(
            glib::clone!(
                #[weak]
                list,
                move |index| list.insert(index, "")
            ),
            glib::clone!(
                #[weak]
                list,
                move || list.update()
            ),
        );
        list
    }

    fn insert(&self, index: i32, value: &str) {
        let entry = self.rows.entry(value);
        entry.set_hexpand(true);
        self.rows.insert(index, &entry);
    }

    fn entries(&self) -> impl Iterator<Item = gtk::Entry> + '_ {
        self.rows.contents().filter_map(|row| row.downcast().ok())
    }

    fn texts(&self) -> Vec<String> {
        self.entries().map(|entry| entry.text().into()).collect()
    }

    fn update(&self) {
        let entries: Vec<_> = self.entries().collect();
        for (index, entry) in entries.iter().enumerate() {
            entry.update_property(&[Property::Label(&tr!("Value {number}", number = index + 1))]);
        }
        let cut = entries.iter().any(|entry| entry.has_css_class("error"));
        let empty = entries.iter().any(|entry| entry.text().trim().is_empty());
        self.apply.set_sensitive(!cut && !empty);
        self.message.set_text(if cut {
            tr!("A value is too long. Clear it and enter a shorter text.")
        } else if empty {
            tr!("Fill in the empty value or remove it.")
        } else if entries.is_empty() {
            tr!("Apply clears the tag.")
        } else if self.together && entries.len() > 1 {
            tr!(
                "Where the tag holds only one value, Save joins these with a semicolon and a \
                 space."
            )
        } else {
            tr!("Each row is one value. You can undo the edit before saving.")
        });
    }
}
