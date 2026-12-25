//! What the GTK tests use to look at windows and to wait for them.

use std::time::{Duration, Instant};

use gtk::{gdk, glib, prelude::*};

use slop_media_organizer::{
    folder::{Column, Columns},
    grid::FieldId,
};

use super::appearance::Panel;

/// Run the main loop until `condition` holds, failing after five seconds.
#[track_caller]
pub(super) fn wait_for(condition: impl Fn() -> bool) {
    let context = glib::MainContext::default();
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "GTK did not update"
        );
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The window titled `title`, once it shows.
#[track_caller]
pub(super) fn opened(title: &str) -> gtk::Window {
    let find = || {
        gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|window| window.downcast::<gtk::Window>().ok())
            .find(|window| window.is_visible() && window.title().as_deref() == Some(title))
    };
    wait_for(|| find().is_some());
    find().unwrap()
}

/// Whether a window has the colors of `panel`, and of no other one.
#[track_caller]
pub(super) fn assert_colored(window: &gtk::Window, panel: Panel) {
    let mut colored = Panel::ALL.into_iter();
    assert!(colored.all(|other| window.has_css_class(&other.region()) == (other == panel)));
}

/// The widgets of one kind in `root`, in the order they show.
pub(super) fn widgets<T: IsA<gtk::Widget>>(root: &impl IsA<gtk::Widget>) -> Vec<T> {
    let mut found = Vec::new();
    let mut pending = vec![root.clone().upcast::<gtk::Widget>()];
    while let Some(widget) = pending.pop() {
        let mut child = widget.last_child();
        while let Some(widget) = child {
            child = widget.prev_sibling();
            pending.push(widget);
        }
        found.extend(widget.downcast::<T>());
    }
    found
}

/// Press a key on `widget`, as its own key controllers see it, until one of them uses the key.
/// Return whether one did.
pub(super) fn press_key(
    widget: &impl IsA<gtk::Widget>,
    key: gdk::Key,
    modifiers: gdk::ModifierType,
) -> bool {
    let controllers = widget.observe_controllers().snapshot().into_iter();
    let mut keys = controllers.filter_map(|item| item.downcast::<gtk::EventControllerKey>().ok());
    keys.any(|keys| keys.emit_by_name("key-pressed", &[&key, &0u32, &modifiers]))
}

pub(super) fn field(column: Column) -> FieldId {
    Columns::default().field(column).unwrap()
}

/// Press the button labelled `label` in the open alert dialog.
pub(super) fn respond(label: &str) {
    let find = || {
        gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|window| window.downcast::<gtk::Window>().ok())
            .filter(gtk::prelude::WidgetExt::is_visible)
            .filter(|window| window.is_modal() && window.transient_for().is_some())
            .find_map(|window| button(window.upcast_ref(), label))
    };
    wait_for(|| find().is_some());
    let button = find().unwrap();
    let dialog = button.root().and_downcast::<gtk::Window>().unwrap();
    button.emit_clicked();
    wait_for(|| !dialog.is_visible());
}

pub(super) fn button(widget: &gtk::Widget, label: &str) -> Option<gtk::Button> {
    widgets::<gtk::Button>(widget)
        .into_iter()
        .find(|button| button.label().as_deref() == Some(label))
}
