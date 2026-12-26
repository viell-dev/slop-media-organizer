//! A button that offers every tag, and what else a name can have, in a list to search.

use std::rc::Rc;

use gtk::{accessible::Property, gdk, glib, prelude::*};
use slop_media_organizer::{rename::Value, tags::Custom};

use crate::ui::dialog;

const HEIGHT: i32 = 320;
const WIDTH: i32 = 230;

/// The button for a choice, which shows its own name or the [chosen](Self::show) value.
pub(super) struct Picker {
    pub(super) button: gtk::MenuButton,
    pub(super) label: gtk::Label,
}

impl Picker {
    /// Offer the values with a button that is called `name`. `chosen` gets the one that the user
    /// chooses.
    pub(super) fn new(name: &str, custom: &Custom, chosen: impl Fn(Value) + 'static) -> Self {
        let tags = Value::tags(custom);
        let about = tags.len();
        let values = tags.iter().chain(Value::about_the_file());
        let values: Rc<[_]> = values
            .map(|value| (*value, value.title(custom).into_owned()))
            .collect();
        let label = gtk::Label::builder()
            .label(name)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let button = gtk::MenuButton::builder()
            .child(&label)
            .always_show_arrow(true)
            .build();
        button.add_css_class("preset-choice");
        button.update_property(&[Property::Label(name)]);
        let list = list(&values, about);
        let search = search(&list, &values);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content.append(&search);
        let rows = dialog::scrolled(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .height_request(HEIGHT)
            .width_request(WIDTH)
            .build();
        content.append(&rows);
        let popover = gtk::Popover::builder().child(&content).build();
        button.set_popover(Some(&popover));

        popover.connect_show(glib::clone!(
            #[weak]
            search,
            #[weak]
            list,
            move |_| {
                search.set_text("");
                list.invalidate_filter();
                search.grab_focus();
            }
        ));
        list.connect_row_activated({
            let (values, popover) = (Rc::clone(&values), popover.downgrade());
            move |_, row| {
                if let Some(popover) = popover.upgrade() {
                    popover.popdown();
                }
                let index = usize::try_from(row.index()).ok();
                if let Some((value, _)) = index.and_then(|index| values.get(index)) {
                    chosen(*value);
                }
            }
        });
        Self { button, label }
    }

    /// Have the button called `name` show the value with this title as the one that is chosen.
    pub(super) fn show(button: &gtk::MenuButton, label: &gtk::Label, name: &str, title: &str) {
        label.set_text(title);
        button.update_property(&[Property::Label(&format!("{name}: {title}"))]);
    }
}

/// The field that searches the list.
fn search(list: &gtk::ListBox, values: &Rc<[(Value, String)]>) -> gtk::SearchEntry {
    let search = gtk::SearchEntry::builder()
        .placeholder_text("Search")
        .build();
    list.set_filter_func({
        let (values, search) = (Rc::clone(values), search.downgrade());
        move |row| {
            let text = search.upgrade().map(|search| search.text().to_lowercase());
            let value = usize::try_from(row.index())
                .ok()
                .and_then(|at| values.get(at));
            let (Some(text), Some((_, title))) = (text, value) else {
                return true;
            };
            let title = title.to_lowercase();
            text.split_whitespace().all(|word| title.contains(word))
        }
    });
    search.connect_search_changed(glib::clone!(
        #[weak]
        list,
        move |_| list.invalidate_filter()
    ));
    // Enter takes the first one that is found, and the arrow leads to the list.
    search.connect_activate(glib::clone!(
        #[weak]
        list,
        move |_| {
            if let Some(row) = first(&list) {
                row.activate();
            }
        }
    ));
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        list,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if !matches!(key, gdk::Key::Down | gdk::Key::KP_Down) {
                return glib::Propagation::Proceed;
            }
            if let Some(row) = first(&list) {
                row.grab_focus();
            }
            glib::Propagation::Stop
        }
    ));
    search.add_controller(keys);
    search
}

/// The first row that is found.
fn first(list: &gtk::ListBox) -> Option<gtk::ListBoxRow> {
    let mut rows = (0..).map_while(|index| list.row_at_index(index));
    rows.find(WidgetExt::is_child_visible)
}

/// The rows, with a heading for the tags and one for those from `about` on.
fn list(values: &[(Value, String)], about: usize) -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["column-list"])
        .build();
    for (_, title) in values {
        let label = gtk::Label::builder().label(title).xalign(0.0).build();
        dialog::shorten(&label);
        list.append(&label);
    }
    let is_about =
        move |row: &gtk::ListBoxRow| usize::try_from(row.index()).is_ok_and(|index| index >= about);
    list.set_header_func(move |row, before| {
        let about = is_about(row);
        let starts = before.is_none_or(|before| is_about(before) != about);
        let heading = starts.then(|| {
            gtk::Label::builder()
                .label(if about { "About the file" } else { "Tags" })
                .xalign(0.0)
                .margin_start(8)
                .margin_top(4)
                .css_classes(["dim-label"])
                .build()
        });
        row.set_header(heading.as_ref());
    });
    list
}
