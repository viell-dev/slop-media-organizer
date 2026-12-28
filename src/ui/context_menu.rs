//! The context menus of lists that have few commands.

use gtk::{gdk, gio, glib, graphene::Point, prelude::*};

/// A menu with these commands, which belongs to `parent`. That cannot be a `gtk::ListBox`, which
/// never finishes to remove its children if one of them is not a row.
pub(super) fn new(parent: &impl IsA<gtk::Widget>, commands: &[gio::MenuItem]) -> gtk::PopoverMenu {
    let menu = gtk::PopoverMenu::builder()
        .has_arrow(false)
        .halign(gtk::Align::Start)
        .css_classes(["menu", "short"])
        .build();
    menu.set_parent(parent);
    parent.connect_destroy(glib::clone!(
        #[weak]
        menu,
        move |_| menu.unparent()
    ));
    set(&menu, commands);
    menu
}

/// Have the menu offer these commands instead.
pub(super) fn set(menu: &gtk::PopoverMenu, commands: &[gio::MenuItem]) {
    let model = gio::Menu::new();
    for command in commands {
        model.append_item(command);
    }
    menu.set_menu_model(Some(&model));
}

/// Whether a key opens context menus: the Menu key or Shift+F10.
pub(super) fn opens(key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
    let shift = modifiers.contains(gdk::ModifierType::SHIFT_MASK);
    key == gdk::Key::Menu || key == gdk::Key::F10 && shift
}

/// Show no tooltip on a widget while its menu is open. On Windows, it would open over the menu.
pub(super) fn keep_tip_off(widget: &impl IsA<gtk::Widget>, is_open: impl Fn() -> bool + 'static) {
    widget.connect_query_tooltip(move |widget, _, _, _, _| {
        if is_open() {
            widget.stop_signal_emission_by_name("query-tooltip");
        }
        false
    });
}

/// Open the menu with the keyboard for a row.
pub(super) fn open_for(menu: &gtk::PopoverMenu, row: &impl IsA<gtk::Widget>) {
    open(menu, row, 24.0, f64::from(row.height()) / 2.0);
}

/// Open the menu at a point of a widget.
pub(super) fn open(menu: &gtk::PopoverMenu, widget: &impl IsA<gtk::Widget>, x: f64, y: f64) {
    #[expect(clippy::cast_possible_truncation, reason = "graphene uses f32")]
    let point = Point::new(x as f32, y as f32);
    let parent = menu.parent().expect("the menu has a parent");
    let Some(point) = widget.compute_point(&parent, &point) else {
        return;
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "widget positions are small"
    )]
    let place = gdk::Rectangle::new(point.x() as i32, point.y() as i32, 1, 1);
    menu.set_pointing_to(Some(&place));
    menu.popup();
}
