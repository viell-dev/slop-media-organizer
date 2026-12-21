//! Shared construction of modal windows and their controls.

use gtk::{accessible::Relation, glib, prelude::*};

pub(super) fn modal(
    parent: &gtk::Window,
    title: impl Into<glib::GString>,
    width: i32,
) -> gtk::builders::WindowBuilder {
    gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(width)
}

pub(super) fn content(spacing: i32) -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(spacing)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build()
}

pub(super) fn close_on_click(button: &gtk::Button, dialog: &gtk::Window) {
    button.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| dialog.close()
    ));
}

/// End a dialog with Cancel and its default action.
pub(super) fn buttons(dialog: &gtk::Window, content: &gtk::Box, action: &gtk::Button) {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    close_on_click(&cancel, dialog);
    buttons.append(&cancel);
    buttons.append(action);
    content.append(&buttons);
    dialog.set_default_widget(Some(action));
}

/// Add a check box with its explanation indented below it.
pub(super) fn option(content: &gtk::Box, label: &str, about: &gtk::Label) -> gtk::CheckButton {
    let check = gtk::CheckButton::with_mnemonic(label);
    about.set_margin_start(24);
    check.update_relation(&[Relation::DescribedBy(&[about.upcast_ref()])]);
    let option = gtk::Box::new(gtk::Orientation::Vertical, 2);
    option.append(&check);
    option.append(about);
    content.append(&option);
    check
}
