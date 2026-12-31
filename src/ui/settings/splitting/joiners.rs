//! The list of the texts between two artists.

use std::{cell::Cell, rc::Rc};

use gtk::{
    accessible::{Property, Relation},
    glib, pango,
    prelude::*,
};
use media_organizer::{
    folder::{names::visible, splitting::Joiner},
    tr, tr_in,
};

use super::super::{
    dialog::{Draft, note},
    lists,
};
use crate::ui::{TRAILING, remove_rows, spaces};

/// The height of the list.
const HEIGHT: i32 = 190;

/// The list of joiners, and the fields below it for the selected one.
pub(super) struct Joiners {
    draft: Rc<Draft>,
    list: gtk::ListBox,
    /// The check buttons with the title above them, which are equally wide.
    last_column: gtk::SizeGroup,
    pub(super) fields: gtk::Grid,
    text: gtk::Entry,
    replacement: gtk::Entry,
    /// Whether the fields are being filled, which is no edit.
    filling: Cell<bool>,
}

impl Joiners {
    pub(super) fn new(draft: &Rc<Draft>, title: &gtk::Label) -> Rc<Self> {
        let list = gtk::ListBox::builder()
            // A click selects a row. Its check button, Enter and Space turn the last column on or
            // off.
            .activate_on_single_click(false)
            .build();
        list.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        list.set_placeholder(Some(&note(tr!("No joiners"))));
        list.connect_row_activated(|_, row| {
            if let Some(Columns { check, .. }) = Columns::of(row) {
                check.set_active(!check.is_active());
            }
        });
        let fields = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let entry = |row, name| {
            let entry = spaces::entry();
            lists::field(&fields, row, name, &entry);
            entry
        };
        let text = entry(0, tr!("J_oiner"));
        let replacement = entry(1, tr!("Replace _with"));
        // Translators: In the field Replace with, while it is empty. "It" is the joiner.
        replacement.set_placeholder_text(Some(tr!("It stays as it is")));
        let joiners = Rc::new(Self {
            draft: Rc::clone(draft),
            list,
            last_column: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            fields,
            text,
            replacement,
            filling: Cell::new(false),
        });
        joiners.list.connect_row_selected(glib::clone!(
            #[weak]
            joiners,
            move |_, row| joiners.show_fields(row)
        ));
        for entry in [&joiners.text, &joiners.replacement] {
            entry.connect_changed(glib::clone!(
                #[weak]
                joiners,
                move |_| joiners.edited()
            ));
        }
        joiners
    }

    /// The list with the titles of its columns above it.
    pub(super) fn table(&self) -> gtk::Box {
        let titles = Columns::new();
        for (label, title) in [
            (&titles.text, tr!("Joiner")),
            (&titles.replacement, tr_in!("heading", "Replace with")),
        ] {
            label.set_attributes(None);
            label.set_text(title);
        }
        titles.row.remove(&titles.check);
        // Translators: A column that says whether a joiner also splits the tags that artists are
        // sorted by.
        let last = gtk::Label::new(Some(tr!("In sort orders")));
        self.last_column.add_widget(&last);
        titles.row.append(&last);
        titles.row.add_css_class("heading");
        titles.row.set_margin_end(TRAILING);
        let table = gtk::Box::new(gtk::Orientation::Vertical, 3);
        table.append(&titles.row);
        table.append(&lists::frame(&self.list, HEIGHT));
        table
    }

    /// List the joiners, replacing any rows, and select one.
    pub(super) fn fill(self: &Rc<Self>, selected: usize) {
        remove_rows(&self.list);
        let joiners = self
            .draft
            .read(|settings| settings.splitting.joiners.clone());
        for joiner in &joiners {
            self.list.append(&self.row(joiner));
        }
        let row = lists::select(&self.list, selected, joiners.len());
        self.show_fields(row.as_ref());
    }

    fn row(self: &Rc<Self>, joiner: &Joiner) -> gtk::ListBoxRow {
        let columns = Columns::new();
        columns.check.set_active(joiner.in_sort_orders);
        self.last_column.add_widget(&columns.check);
        let row = gtk::ListBoxRow::builder().child(&columns.row).build();
        columns.describe(&row, joiner);
        columns.check.connect_toggled(glib::clone!(
            #[weak(rename_to = joiners)]
            self,
            #[weak]
            row,
            move |check| {
                joiners.change(&row, |joiner| joiner.in_sort_orders = check.is_active());
            }
        ));
        row
    }

    /// Change the joiner of a row.
    fn change(&self, row: &gtk::ListBoxRow, change: impl FnOnce(&mut Joiner)) {
        let Ok(index) = usize::try_from(row.index()) else {
            return;
        };
        self.draft.change(|settings| {
            if let Some(joiner) = settings.splitting.joiners.get_mut(index) {
                change(joiner);
                if let Some(columns) = Columns::of(row) {
                    columns.describe(row, joiner);
                }
            }
        });
    }

    fn show_fields(&self, row: Option<&gtk::ListBoxRow>) {
        let index = row.and_then(|row| usize::try_from(row.index()).ok());
        let joiner = index.and_then(|index| {
            self.draft
                .read(|settings| settings.splitting.joiners.get(index).cloned())
        });
        self.fields.set_sensitive(joiner.is_some());
        let joiner = joiner.unwrap_or_default();
        self.filling.set(true);
        self.text.set_text(&joiner.text);
        self.replacement.set_text(&joiner.replacement);
        self.filling.set(false);
    }

    /// Take what is in the fields.
    fn edited(&self) {
        let Some(row) = self.list.selected_row().filter(|_| !self.filling.get()) else {
            return;
        };
        self.change(&row, |joiner| {
            joiner.text = self.text.text().into();
            joiner.replacement = self.replacement.text().into();
        });
    }

    pub(super) fn add(self: &Rc<Self>) {
        self.draft.change(|settings| {
            settings.splitting.joiners.push(Joiner {
                in_sort_orders: true,
                ..Joiner::default()
            });
        });
        self.fill(usize::MAX);
        self.text.grab_focus();
    }

    pub(super) fn remove(self: &Rc<Self>) {
        let Some(row) = self.list.selected_row() else {
            return;
        };
        let index = usize::try_from(row.index()).expect("the row is in the list");
        self.draft.change(|settings| {
            settings.splitting.joiners.remove(index);
        });
        self.fill(index);
    }
}

/// The columns of a joiner.
struct Columns {
    row: gtk::Box,
    text: gtk::Label,
    replacement: gtk::Label,
    check: gtk::CheckButton,
}

impl Columns {
    fn new() -> Self {
        let label = || {
            gtk::Label::builder()
                .hexpand(true)
                // Both columns are equally wide, whatever they have.
                .width_chars(1)
                .max_width_chars(1)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .build()
        };
        let (text, replacement) = (label(), label());
        let check = gtk::CheckButton::builder()
            .halign(gtk::Align::Center)
            // The row has the focus and passes activation on.
            .focusable(false)
            .build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&text);
        row.append(&replacement);
        row.append(&check);
        Self {
            row,
            text,
            replacement,
            check,
        }
    }

    fn of(row: &gtk::ListBoxRow) -> Option<Self> {
        let content = row.child().and_downcast::<gtk::Box>()?;
        let text = content.first_child().and_downcast::<gtk::Label>()?;
        let replacement = text.next_sibling().and_downcast::<gtk::Label>()?;
        Some(Self {
            check: replacement.next_sibling().and_downcast()?,
            row: content,
            text,
            replacement,
        })
    }

    /// Show a joiner, and say the same of its row.
    fn describe(&self, row: &gtk::ListBoxRow, joiner: &Joiner) {
        spaces::show(&self.text, &joiner.text);
        spaces::show(&self.replacement, &joiner.replacement);
        let (text, replacement) = (visible(&joiner.text), visible(&joiner.replacement));
        let about = match (joiner.replacement.is_empty(), joiner.in_sort_orders) {
            // Translators: What a screen reader says of a joiner such as “feat.”. Sort orders are
            // the tags that artists are sorted by.
            (true, true) => tr!("{joiner}, also splits sort orders", joiner = text),
            (true, false) => tr!("{joiner}, does not split sort orders", joiner = text),
            (false, true) => tr!(
                "{joiner}, replaced with {replacement}, also splits sort orders",
                joiner = text,
                replacement
            ),
            (false, false) => tr!(
                "{joiner}, replaced with {replacement}, does not split sort orders",
                joiner = text,
                replacement
            ),
        };
        row.update_property(&[Property::Label(&about)]);
    }
}
