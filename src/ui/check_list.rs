//! Lists of choices in Manage Columns and Settings.

use gtk::{accessible::Relation, prelude::*};

use super::dialog::shorten;

/// A click selects the row. Enter and Space toggle its check button.
pub(super) fn new() -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        .activate_on_single_click(false)
        .build();
    list.connect_row_activated(|_, row| {
        if let Some(check) = check_of(row).filter(WidgetExt::is_sensitive) {
            check.set_active(!check.is_active());
        }
    });
    list
}

/// The row keeps keyboard focus and names the check button by its label.
pub(super) fn content(label: &gtk::Label, active: bool) -> (gtk::Box, gtk::CheckButton) {
    let check = gtk::CheckButton::builder()
        .active(active)
        .focusable(false)
        .build();
    label.set_hexpand(true);
    label.set_xalign(0.0);
    shorten(label);
    check.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    content.append(&check);
    content.append(label);
    (content, check)
}

pub(super) fn check_of(row: &gtk::ListBoxRow) -> Option<gtk::CheckButton> {
    row.child()?.first_child().and_downcast()
}

pub(super) fn label_of(row: &gtk::ListBoxRow) -> Option<gtk::Label> {
    check_of(row)?.next_sibling().and_downcast()
}
