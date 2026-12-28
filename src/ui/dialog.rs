//! Shared construction of modal windows and their controls.

use std::{cell::Cell, rc::Rc};

use gtk::{
    accessible::{Property, Relation},
    gdk, glib,
    prelude::*,
};
#[cfg(windows)]
use {
    gdk4_win32::Win32Surface,
    windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::SetForegroundWindow},
};

use super::{
    TRAILING,
    appearance::{self, Panel},
    close_on_escape,
    icons::Icon,
    show_hand,
};

/// A modal window without a heading.
pub(super) fn modal(parent: &gtk::Window, title: &str, width: i32) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(width)
        .build();
    #[cfg(windows)]
    window.connect_is_active_notify(return_to_parent);
    window
}

/// Have the window behind one that closes come to the front. Once a file dialog has opened from the
/// one that closes, Windows takes that of another program instead.
#[cfg(windows)]
fn return_to_parent(window: &gtk::Window) {
    // It is still visible if the user goes to another window.
    if window.is_active() || window.is_visible() {
        return;
    }
    let Some(parent) = window.transient_for() else {
        return;
    };
    let parent = parent.downgrade();
    // Windows chooses the next window when this one is gone.
    glib::idle_add_local_once(move || {
        let windows = gtk::Window::list_toplevels();
        let mut windows = windows.iter().filter_map(|window| window.downcast_ref());
        if windows.any(gtk::Window::is_active) {
            return;
        }
        let surface = parent.upgrade().and_then(|parent| parent.surface());
        if let Some(surface) = surface.and_downcast::<Win32Surface>() {
            // Presenting the window is not enough while another program is in front.
            #[expect(unsafe_code, reason = "GTK has no call for this")]
            // SAFETY: the window belongs to this process, and is there while it has a surface.
            let _ = unsafe { SetForegroundWindow(HWND(surface.handle().0)) };
        }
    });
}

/// A modal window with the app's own heading, which stays in place and shows the title of the
/// window. It has the colors of the part of the window that `parent` has, if any.
pub(super) fn headed(parent: &gtk::Window, icon: Icon, title: &str, width: i32) -> gtk::Window {
    let window = modal(parent, title, width);
    let (heading, label) = heading(&window, Some(icon), title);
    window.bind_property("title", &label, "label").build();
    window.set_titlebar(Some(&heading));
    for class in parent.css_classes() {
        if appearance::is_region(&class) {
            window.add_css_class(&class);
        }
    }
    window
}

/// A window with a [heading](headed) that Escape closes, and the box for what is below.
pub(super) fn titled(
    parent: &gtk::Window,
    icon: Icon,
    title: &str,
    width: i32,
) -> (gtk::Window, gtk::Box) {
    let window = headed(parent, icon, title, width);
    close_on_escape(&window);
    let content = content(12);
    window.set_child(Some(&content));
    (window, content)
}

/// Have a window be as high as what it shows now, and return that height. `last` is what this has
/// returned before. A window that is higher than that has its height from the user, and keeps it.
pub(super) fn fit_height(window: &gtk::Window, last: i32) -> i32 {
    let (_, height, ..) = window.measure(gtk::Orientation::Vertical, -1);
    if window.default_height() <= last {
        window.set_default_height(-1);
        if cfg!(windows) && height < last && !window.is_maximized() {
            present_after_layout(window);
        }
    }
    height
}

/// Get an open window lower on Windows. Each layout keeps the height that a window has there, if
/// its contents do not need more. Only presenting it takes the height that it needs, and Windows
/// allows that once a layout has set the new limit.
fn present_after_layout(window: &gtk::Window) {
    let Some(surface) = window.surface().and_downcast::<gdk::Toplevel>() else {
        return;
    };
    let layout = gdk::ToplevelLayout::new();
    layout.set_resizable(window.is_resizable());
    after_layout(&surface, move |surface| surface.present(&layout));
}

/// Do something when a surface has its next layout.
pub(super) fn after_layout<S: IsA<gdk::Surface>>(surface: &S, run: impl Fn(&S) + 'static) {
    let handler = Rc::new(Cell::new(None));
    handler.set(Some(surface.connect_layout(glib::clone!(
        #[strong]
        handler,
        move |surface, _, _| {
            if let Some(handler) = handler.take() {
                surface.disconnect(handler);
                run(surface);
            }
        }
    ))));
}

/// Give a dialog and those that open from it the colors of a panel.
pub(super) fn set_panel(window: &gtk::Window, panel: Panel) {
    window.add_css_class(&panel.region());
}

/// The title, also by itself, with its icon and the button that closes the window. The window can be
/// moved by it.
pub(super) fn heading(
    window: &gtk::Window,
    icon: Option<Icon>,
    title: &str,
) -> (gtk::WindowHandle, gtk::Label) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if let Some(icon) = icon {
        row.append(&icon.image());
    }
    let title = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .accessible_role(gtk::AccessibleRole::Heading)
        .css_classes(["dialog-title"])
        .build();
    shorten(&title);
    row.append(&title);
    let close = gtk::Button::builder()
        .child(&Icon::Close.image())
        .tooltip_text("Close")
        .valign(gtk::Align::Center)
        .has_frame(false)
        .build();
    show_hand(&close);
    close.update_property(&[Property::Label("Close")]);
    close_on_click(&close, window);
    row.append(&close);
    let handle = gtk::WindowHandle::builder()
        .child(&row)
        .css_classes(["dialog-heading"])
        .build();
    (handle, title)
}

/// Cut the text of a label off where there is no room for it. A tooltip has all of it then.
pub(super) fn shorten(label: &gtk::Label) {
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_has_tooltip(true);
    label.connect_query_tooltip(|label, _, _, _, tooltip| {
        tooltip.set_text(Some(&label.text()));
        label.layout().is_ellipsized()
    });
}

/// The box for what is below the heading.
pub(super) fn content(spacing: i32) -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(spacing)
        .css_classes(["dialog-content"])
        .build()
}

/// A scrolled list or table, with free space for the scrollbars.
pub(super) fn scrolled(list: &impl IsA<gtk::Widget>) -> gtk::builders::ScrolledWindowBuilder {
    clear_of_bars(list);
    gtk::ScrolledWindow::builder()
        .css_classes(["view"])
        .child(list)
}

/// Add free space for the scrollbars at the right of what is scrolled and below it.
pub(super) fn clear_of_bars(content: &impl IsA<gtk::Widget>) {
    content.set_margin_end(TRAILING);
    // A view that scrolls by itself keeps this space in place, which only makes sense with a bar at
    // the bottom.
    if !content.is::<gtk::Scrollable>() {
        content.set_margin_bottom(TRAILING);
    }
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
    let cancel = button_row(dialog, content, action);
    close_on_click(&cancel, dialog);
    cancel
}

/// Like [`buttons`], for a Cancel button that does more than to close the dialog.
pub(super) fn button_row(
    dialog: &gtk::Window,
    content: &gtk::Box,
    action: &gtk::Button,
) -> gtk::Button {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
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
