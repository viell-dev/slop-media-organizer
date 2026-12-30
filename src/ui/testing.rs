//! What the GTK tests use to look at windows and to wait for them.

use std::{
    io::{self, Write},
    panic::Location,
    path::Path,
    time::{Duration, Instant},
};

use gtk::{gdk, gio, glib, prelude::*};

use media_organizer::{
    folder::{Column, Columns},
    grid::FieldId,
};

use super::{TRAILING, appearance::Panel};

/// How long a test waits before it fails. Most waits end at once, but the drive of a busy runner
/// can take seconds for a single flush, and the first opening of a library needs several.
const LIMIT: Duration = Duration::from_secs(30);

/// A wait that takes longer than this is written to the log, although the test goes on.
const LONG: Duration = Duration::from_secs(5);

/// Run the main loop until `condition` holds, failing after [`LIMIT`].
#[track_caller]
pub(super) fn wait_for(condition: impl Fn() -> bool) {
    wait_or_tell(condition, || format!("GTK did not update. {}", shown()));
}

/// The texts in the windows that are open, to tell what a test that failed was waiting for.
fn shown() -> String {
    let windows = gtk::Window::list_toplevels().into_iter();
    let windows = windows.filter(WidgetExt::is_visible);
    let windows = windows.filter_map(|window| window.downcast::<gtk::Window>().ok());
    let texts = windows.map(|window| {
        let labels = widgets::<gtk::Label>(&window).into_iter();
        let labels = labels
            .filter(WidgetExt::is_mapped)
            .map(|label| label.text());
        let labels: Vec<_> = labels.filter(|text| !text.is_empty()).collect();
        format!("“{}” shows {labels:?}", window.title().unwrap_or_default())
    });
    texts.collect::<Vec<_>>().join("\n")
}

/// Run the main loop until `condition` holds, failing after [`LIMIT`] with what `state` tells.
#[track_caller]
pub(super) fn wait_or_tell(condition: impl Fn() -> bool, state: impl Fn() -> String) {
    let context = glib::MainContext::default();
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < LIMIT, "{}", state());
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
    let took = start.elapsed();
    if took > LONG {
        // The log of a test that passes leaves out what `eprintln!` writes.
        let _ = writeln!(io::stderr(), "{} waited {took:.1?}", Location::caller());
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

/// The dialog in front, once there is one.
pub(super) fn front() -> gtk::Window {
    let find = || {
        let windows = gtk::Window::list_toplevels().into_iter();
        let windows = windows.filter_map(|window| window.downcast::<gtk::Window>().ok());
        let windows: Vec<_> = windows.filter(gtk::Window::is_visible).collect();
        let is_behind = |window: &gtk::Window| {
            let mut others = windows.iter().filter_map(gtk::Window::transient_for);
            others.any(|parent| parent == *window)
        };
        let mut dialogs = windows.iter().filter(|window| window.is_modal());
        dialogs.find(|window| !is_behind(window)).cloned()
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

/// Count the texts in the test language and list those without its brackets.
pub(super) fn unmarked(root: &impl IsA<gtk::Widget>) -> (usize, Vec<String>) {
    let mut texts = Vec::new();
    let mut check = |text: &str| texts.push(text.to_owned());
    // GTK moves its only tooltip into the window under the pointer. It keeps the text of the last
    // one while it is hidden, which can be from an earlier window.
    let tooltip = glib::Type::from_name("GtkTooltipWindow");
    for widget in widgets::<gtk::Widget>(root) {
        // A widget counts as its own ancestor for GTK.
        let parent = widget.parent();
        let is_in = |kind| {
            parent
                .as_ref()
                .is_some_and(|at| at.ancestor(kind).is_some())
        };
        // GTK supplies the window controls, what is inside its entry fields, and the search field of
        // a list of choices and what that shows while nothing is chosen.
        let is_empty = |label: &gtk::Label| label.text() == "(None)";
        if tooltip.is_some_and(is_in)
            || is_in(gtk::WindowControls::static_type())
            || is_in(gtk::SearchEntry::static_type())
            || is_in(gtk::DropDown::static_type())
                && (widget.is::<gtk::SearchEntry>()
                    || widget.downcast_ref::<gtk::Label>().is_some_and(is_empty))
        {
            continue;
        }
        if let Some(tip) = widget.tooltip_text() {
            check(&tip);
        }
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            check(&label.text());
        } else if let Some(search) = widget.downcast_ref::<gtk::SearchEntry>() {
            check(&search.placeholder_text().unwrap_or_default());
        } else if let Some(entry) = widget.downcast_ref::<gtk::Entry>() {
            check(&entry.placeholder_text().unwrap_or_default());
        } else if let Some(window) = widget.downcast_ref::<gtk::Window>() {
            check(&window.title().unwrap_or_default());
        } else if let Some(list) = widget.downcast_ref::<gtk::DropDown>() {
            // The others that there are to choose from only have labels while the list is open.
            let choices = list.model().into_iter().flat_map(|model| model.snapshot());
            let choices = choices.filter_map(|choice| choice.downcast::<gtk::StringObject>().ok());
            choices.for_each(|choice| check(&choice.string()));
        }
    }
    sort_out(texts)
}

/// The same for the labels of a menu and those of the menus in it, whether they are open or not.
pub(super) fn unmarked_in_menu(menu: &impl IsA<gio::MenuModel>) -> (usize, Vec<String>) {
    let mut texts = Vec::new();
    let mut menus = vec![menu.clone().upcast::<gio::MenuModel>()];
    while let Some(menu) = menus.pop() {
        for item in 0..menu.n_items() {
            let label = menu.item_attribute_value(item, gio::MENU_ATTRIBUTE_LABEL, None);
            texts.extend(label.and_then(|label| label.get::<String>()));
            let links = [gio::MENU_LINK_SECTION, gio::MENU_LINK_SUBMENU];
            menus.extend(
                links
                    .into_iter()
                    .filter_map(|link| menu.item_link(item, link)),
            );
        }
    }
    sort_out(texts)
}

fn sort_out(texts: Vec<String>) -> (usize, Vec<String>) {
    let is_marked = |text: &String| text.starts_with('⟦') && text.ends_with('⟧');
    let (marked, mut missing): (Vec<_>, Vec<_>) = texts
        .into_iter()
        .filter(|text| !text.is_empty())
        .partition(is_marked);
    missing.sort_unstable();
    missing.dedup();
    (marked.len(), missing)
}

/// Scroll to the end of a list. The scrollbars, which lie over the edges, do not cover its last row
/// then.
#[track_caller]
pub(super) fn assert_clear_of_bars(list: &gtk::ListBox) {
    let scrolled = list
        .ancestor(gtk::ScrolledWindow::static_type())
        .and_downcast::<gtk::ScrolledWindow>()
        .unwrap();
    let rows = (0..).map_while(|index| list.row_at_index(index));
    let end_row = rows.last().unwrap();
    let down = scrolled.vadjustment();
    wait_for(|| {
        down.set_value(down.upper());
        let end = scrolled.width() - TRAILING;
        let bottom = scrolled.height() - TRAILING;
        #[expect(clippy::cast_possible_truncation, reason = "widgets are small")]
        let clear = |at: gtk::graphene::Point| at.x() as i32 <= end && at.y() as i32 <= bottom;
        down.upper() > down.page_size()
            && end_row
                .compute_bounds(&scrolled)
                .is_some_and(|row| clear(row.bottom_right()))
    });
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

/// Write a WAV file with half a second of a tone, with samples up to `level`.
pub(super) fn write_tone(path: &Path, level: f32) {
    write_tones(path, &[level]);
}

/// Tap two beats in the window for that, and apply their tempo.
pub(super) fn tap_tempo(dialog: &gtk::Window) {
    let control = |label| button(dialog.upcast_ref(), label).unwrap();
    let apply = control("Apply");
    control("Tap").emit_clicked();
    assert!(!apply.is_sensitive());
    control("Reset").emit_clicked();
    assert!(press_key(
        dialog,
        gdk::Key::space,
        gdk::ModifierType::empty()
    ));
    assert!(!apply.is_sensitive());
    std::thread::sleep(std::time::Duration::from_millis(150));
    control("Tap").emit_clicked();
    assert!(apply.is_sensitive());
    respond("Apply");
}

/// Half a second of each level, one after another.
pub(super) fn write_tones(path: &Path, levels: &[f32]) {
    let rate: u32 = 8000;
    let samples = rate / 2 * u32::try_from(levels.len()).unwrap();
    let mut file = Vec::new();
    let mut parts = |parts: &[&[u8]]| file.extend(parts.concat());
    let long = |number: u32| number.to_le_bytes();
    parts(&[b"RIFF", &long(36 + samples * 2), b"WAVEfmt ", &long(16)]);
    // One channel with samples of 16 bits.
    parts(&[&[1, 0, 1, 0], &long(rate), &long(rate * 2), &[2, 0, 16, 0]]);
    parts(&[b"data", &long(samples * 2)]);
    for level in levels {
        #[expect(clippy::cast_possible_truncation, reason = "the level is up to 1")]
        let high = (level * 32767.0).round() as i16;
        for index in 0..rate / 2 {
            let sample = if index / 8 % 2 == 0 { high } else { -high };
            file.extend(sample.to_le_bytes());
        }
    }
    std::fs::write(path, file).unwrap();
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
