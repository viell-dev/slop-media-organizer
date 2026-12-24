//! Shared construction of modal windows and their controls.

use gtk::{
    accessible::{Property, Relation},
    glib,
    prelude::*,
};

use super::{appearance::Panel, close_on_escape, icons::Icon};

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

/// A modal window with the app's own heading, which stays in place, and the box for what is below.
/// Escape closes it. It has the colors of the part of the window that `parent` has, if any.
pub(super) fn titled(
    parent: &gtk::Window,
    icon: Option<Icon>,
    title: &str,
    width: i32,
) -> (gtk::Window, gtk::Box) {
    let window = modal(parent, title, width).build();
    window.set_titlebar(Some(&heading(&window, icon, title)));
    for class in parent.css_classes() {
        if class.ends_with(COLORED) {
            window.add_css_class(&class);
        }
    }
    close_on_escape(&window);
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.add_css_class("dialog-content");
    window.set_child(Some(&content));
    (window, content)
}

/// What the style classes of dialogs with the colors of a panel end with.
const COLORED: &str = "-dialog";

/// Give a dialog and those that open from it the colors of a panel.
pub(super) fn set_panel(window: &gtk::Window, panel: Panel) {
    window.add_css_class(&format!("{}{COLORED}", panel.key()));
}

/// The title with its icon and the button that closes the window. The window can be moved by it.
fn heading(window: &gtk::Window, icon: Option<Icon>, title: &str) -> gtk::WindowHandle {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if let Some(icon) = icon {
        row.append(&icon.image());
    }
    let title = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .accessible_role(gtk::AccessibleRole::Heading)
        .css_classes(["dialog-title"])
        .build();
    row.append(&title);
    let close = gtk::Button::builder()
        .child(&Icon::Close.image())
        .tooltip_text("Close")
        .valign(gtk::Align::Center)
        .has_frame(false)
        .build();
    close.update_property(&[Property::Label("Close")]);
    close_on_click(&close, window);
    row.append(&close);
    gtk::WindowHandle::builder()
        .child(&row)
        .css_classes(["dialog-heading"])
        .build()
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

/// End a dialog with Cancel, which is returned, and its default action.
pub(super) fn buttons(
    dialog: &gtk::Window,
    content: &gtk::Box,
    action: &gtk::Button,
) -> gtk::Button {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    close_on_click(&cancel, dialog);
    buttons.append(&cancel);
    buttons.append(action);
    content.append(&buttons);
    dialog.set_default_widget(Some(action));
    cancel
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
