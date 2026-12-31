//! Shared construction of modal windows and their controls.

use std::{cell::Cell, rc::Rc};

use gtk::{
    accessible::{Property, Relation},
    gdk, glib,
    prelude::*,
};
use media_organizer::tr;
#[cfg(windows)]
use {
    gdk4_win32::{Win32Monitor, Win32Surface},
    windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow},
    },
};

use super::{
    TRAILING,
    appearance::{self, Panel},
    close_on_escape,
    icons::Icon,
    show_hand,
};

/// The text size that the lengths here are chosen for, as GTK has it: 96 dots per inch, in parts of
/// 1024.
const USUAL_TEXT: i32 = 96 * 1024;

/// The length of a window's side for text of the usual size, made longer where the desktop has
/// larger text and the screen has room for that. With a scale of 150%, Windows only makes the text
/// of GTK larger, and nothing else. The -1 for the length that a window needs stays.
pub(super) fn for_text(length: i32, side: gtk::Orientation) -> i32 {
    let text = gtk::Settings::default().map_or(USUAL_TEXT, |settings| settings.gtk_xft_dpi());
    if length < 0 || text <= USUAL_TEXT {
        return length;
    }
    let longer = i64::from(length) * i64::from(text) / i64::from(USUAL_TEXT);
    let longer = i32::try_from(longer).unwrap_or(i32::MAX);
    longer.min(room(side)).max(length)
}

/// Most of the smallest screen. GTK would let a window have all of it, but on Windows that is
/// without its shadow, which moves a part of the window off the screen.
fn room(side: gtk::Orientation) -> i32 {
    let screens = gdk::Display::default().map(|display| display.monitors());
    let screens = screens.iter().flat_map(|screens| screens.iter().flatten());
    let lengths = screens.map(|screen: gdk::Monitor| length(&screen.geometry(), side));
    lengths.min().unwrap_or(i32::MAX) / 20 * 17
}

fn length(place: &gdk::Rectangle, side: gtk::Orientation) -> i32 {
    match side {
        gtk::Orientation::Horizontal => place.width(),
        _ => place.height(),
    }
}

/// The longest side of a window that the main screen shows in full, with the taskbar. GTK limits
/// windows to that, but on Windows without their shadow, and has them partly behind the taskbar.
pub(super) fn most(side: gtk::Orientation) -> i32 {
    #[cfg(windows)]
    {
        /// What the shadows at both ends have together, and a little more.
        const SHADOWS: i32 = 32;
        let screens = gdk::Display::default().map(|display| display.monitors());
        let main = screens.and_then(|screens| screens.item(0).and_downcast::<gdk::Monitor>());
        main.map_or(i32::MAX, |main| {
            length(&Win32Monitor::workarea(&main), side) - SHADOWS
        })
    }
    #[cfg(not(windows))]
    {
        let _ = side;
        i32::MAX
    }
}

/// Have a window open at a height that is chosen [for text](for_text) of the usual size.
pub(super) fn set_height(window: &gtk::Window, height: i32) {
    window.set_default_height(for_text(height, gtk::Orientation::Vertical));
}

/// A modal window without a heading. `width` is [for text](for_text) of the usual size.
pub(super) fn modal(parent: &gtk::Window, title: &str, width: i32) -> gtk::Window {
    let window = gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(for_text(width, gtk::Orientation::Horizontal))
        .build();
    // The shortcuts of the application, such as F1 and Ctrl+S, reach only windows that it knows.
    window.set_application(parent.application().as_ref());
    #[cfg(windows)]
    window.connect_realize(return_to_parent);
    fill_when_maximized(&window);
    window
}

/// Have a window fill the screen when Windows maximizes it, such as from the menu that a right-click
/// on its heading opens, and have the size from before when that ends. GTK would leave it as large
/// as it was, or smaller by its shadow if it was maximized from the start.
pub(super) fn fill_when_maximized(window: &impl IsA<gtk::Window>) {
    if cfg!(windows) {
        window.connect_maximized_notify(|window| {
            let (width, height) = window.default_size();
            let window = window.upcast_ref::<gtk::Window>().downgrade();
            // Now GTK is still changing the window, and can crash if it is asked to do that again.
            glib::idle_add_local_once(move || {
                let Some(window) = window.upgrade() else {
                    return;
                };
                if window.is_fullscreen() || is_minimized(&window) {
                    return;
                }
                if window.is_maximized() {
                    window.maximize();
                } else {
                    window.set_default_size(width, height);
                    window.unmaximize();
                }
            });
        });
    }
}

/// Whether a window is minimized. On Windows, it is not maximized meanwhile.
pub(super) fn is_minimized(window: &impl IsA<gtk::Window>) -> bool {
    let window = window.upcast_ref::<gtk::Window>();
    let surface = window.surface().and_downcast::<gdk::Toplevel>();
    surface.is_some_and(|surface| surface.state().contains(gdk::ToplevelState::MINIMIZED))
}

/// Show a window in front of those of other programs, if the system lets it.
pub(super) fn bring_to_front(window: &impl IsA<gtk::Window>) {
    let window = window.upcast_ref::<gtk::Window>();
    window.present();
    // GTK only does this for a window that does not show yet.
    #[cfg(windows)]
    if let Some(surface) = window.surface().and_downcast::<Win32Surface>() {
        #[expect(unsafe_code, reason = "GTK has no call for this")]
        // SAFETY: the window belongs to this process, and is there while it has a surface.
        unsafe {
            let _ = SetForegroundWindow(HWND(surface.handle().0));
        }
    }
}

/// Have the window behind one that closes come to the front before that one is gone. Windows can
/// choose that of another program otherwise, such as after an alert or a file dialog.
#[cfg(windows)]
fn return_to_parent(window: &gtk::Window) {
    let surface = window.surface().and_downcast::<Win32Surface>();
    let surface = surface.expect("the window is realized");
    let window = window.downgrade();
    // GDK tells it just before it hides the window.
    surface.connect_mapped_notify(move |surface| {
        if surface.is_mapped() {
            return;
        }
        let parent = window.upgrade().and_then(|window| window.transient_for());
        let parent = parent.and_then(|parent| parent.surface());
        let Some(parent) = parent.and_downcast::<Win32Surface>() else {
            return;
        };
        // GTK can hear later than this that the window is active again after an alert.
        #[expect(unsafe_code, reason = "GTK has no call for this")]
        // SAFETY: the windows belong to this process, and are there while they have a surface.
        unsafe {
            if GetForegroundWindow() == HWND(surface.handle().0) {
                let _ = SetForegroundWindow(HWND(parent.handle().0));
            }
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
        .tooltip_text(tr!("Close"))
        .valign(gtk::Align::Center)
        .has_frame(false)
        .build();
    show_hand(&close);
    close.update_property(&[Property::Label(tr!("Close"))]);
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
    let cancel = gtk::Button::with_label(tr!("Cancel"));
    buttons.append(&cancel);
    buttons.append(action);
    content.append(&buttons);
    dialog.set_default_widget(Some(action));
    cancel
}

/// Say that something was not done, and why.
pub(super) fn refuse(parent: &gtk::Window, message: &str, reason: &str) {
    gtk::AlertDialog::builder()
        .modal(true)
        .message(message)
        .detail(reason)
        .build()
        .show(Some(parent));
}

/// Ask before something of the user's own is deleted, which has a name.
pub(super) fn ask_to_delete(
    parent: &gtk::Window,
    title: &str,
    name: &str,
    delete: impl Fn() + 'static,
) {
    let (window, content) = titled(parent, Icon::Delete, title, 389);
    content.set_spacing(16);
    content.append(
        &gtk::Label::builder()
            .label(tr!("Are you sure you want to delete “{name}”?", name))
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(40)
            .xalign(0.0)
            .build(),
    );
    let button = gtk::Button::with_label(tr!("Delete"));
    button.add_css_class("destructive-action");
    let cancel = buttons(&window, &content, &button);
    window.set_default_widget(Some(&cancel));
    button.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| {
            delete();
            window.close();
        }
    ));
    window.present();
    cancel.grab_focus();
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
