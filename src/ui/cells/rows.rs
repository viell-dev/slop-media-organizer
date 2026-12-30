//! A list of rows with text fields, which the user can add, remove and move.

use std::{
    cell::{Cell, OnceCell},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::tr;

use super::entry_limit;
use crate::ui::{TRAILING, dialog};

pub(super) struct Rows {
    list: gtk::ListBox,
    remove: gtk::Button,
    up: gtk::Button,
    down: gtk::Button,
    events: OnceCell<Events>,
    /// The height of the window that all of this needs.
    height: Cell<i32>,
}

struct Events {
    /// Adds a new row, which comes at this place.
    add: Box<dyn Fn(i32)>,
    changed: Box<dyn Fn()>,
}

impl Rows {
    /// Add the list and its buttons to a dialog, below the titles of its columns if it has any.
    pub(super) fn new(content: &gtk::Box, name: &str, titles: Option<&gtk::Box>) -> Rc<Self> {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .build();
        list.update_property(&[Property::Label(name)]);
        let scrolled = dialog::scrolled(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .min_content_height(100)
            .max_content_height(320)
            .vexpand(true)
            .has_frame(true)
            .build();
        let table = gtk::Box::new(gtk::Orientation::Vertical, 3);
        if let Some(titles) = titles {
            titles.add_css_class("heading");
            titles.set_margin_end(TRAILING);
            table.append(titles);
        }
        table.append(&scrolled);
        content.append(&table);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let button = |label| {
            let button = gtk::Button::with_mnemonic(label);
            buttons.append(&button);
            button
        };
        let add = button(tr!("_Add"));
        let rows = Rc::new(Self {
            list,
            remove: button(tr!("_Remove")),
            up: button(tr!("Move _Up")),
            down: button(tr!("Move _Down")),
            events: OnceCell::new(),
            height: Cell::default(),
        });
        content.append(&buttons);
        rows.list.connect_row_selected(glib::clone!(
            #[weak]
            rows,
            move |_, _| rows.update()
        ));
        add.connect_clicked(glib::clone!(
            #[weak]
            rows,
            move |_| {
                let index = rows.list.selected_row().map_or(0, |row| row.index() + 1);
                if let Some(events) = rows.events.get() {
                    (events.add)(index);
                }
                rows.select(index);
            }
        ));
        for (button, step) in [(&rows.remove, 0), (&rows.up, -1), (&rows.down, 1)] {
            button.connect_clicked(glib::clone!(
                #[weak]
                rows,
                move |_| rows.move_or_remove(step)
            ));
        }
        rows
    }

    /// Have **Add** call `add` with the place for a new row, and any change call `changed`.
    pub(super) fn connect(&self, add: impl Fn(i32) + 'static, changed: impl Fn() + 'static) {
        let events = Events {
            add: Box::new(add),
            changed: Box::new(changed),
        };
        self.events.set(events).unwrap_or_else(|_| unreachable!());
    }

    /// Insert a row with this content, which is a text field or a box with some.
    pub(super) fn insert(&self, index: i32, content: &impl IsA<gtk::Widget>) {
        let row = gtk::ListBoxRow::builder()
            .activatable(false)
            .focusable(false)
            .child(content)
            .build();
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(glib::clone!(
            #[weak(rename_to = list)]
            self.list,
            #[weak]
            row,
            move |_| list.select_row(Some(&row))
        ));
        content.add_controller(focus);
        self.list.insert(&row, index);
    }

    /// A text field for a row, which is marked as wrong once it has lost some of its text.
    pub(super) fn entry(self: &Rc<Self>, text: &str) -> gtk::Entry {
        let entry = gtk::Entry::builder()
            .text(text)
            .activates_default(true)
            .build();
        let cut = entry_limit::watch(&entry);
        entry.connect_changed(glib::clone!(
            #[weak(rename_to = rows)]
            self,
            move |entry| {
                if cut.get() {
                    entry.add_css_class("error");
                } else {
                    entry.remove_css_class("error");
                }
                rows.update();
            }
        ));
        entry
    }

    fn move_or_remove(&self, step: i32) {
        let Some(row) = self.list.selected_row() else {
            return;
        };
        let index = row.index() + step;
        // A removed row can keep its selected state when reinserted, leaving the list
        // without a current row for the next command.
        self.list.unselect_row(&row);
        self.list.remove(&row);
        if step != 0 {
            self.list.insert(&row, index);
        }
        self.select(index);
    }

    /// Select a row, or the one before if there is none, and go to its first text field.
    pub(super) fn select(&self, index: i32) {
        let row = self.list.row_at_index(index);
        let row = row.or_else(|| self.list.row_at_index(index - 1));
        if let Some(row) = row {
            self.list.select_row(Some(&row));
            let content = row.child();
            let within = content.as_ref().and_then(WidgetExt::first_child);
            let within = std::iter::successors(within, WidgetExt::next_sibling);
            let mut fields = content.into_iter().chain(within);
            if let Some(field) = fields.find(ObjectExt::is::<gtk::Entry>) {
                field.grab_focus();
            }
        }
        self.update();
    }

    /// The selected one.
    pub(super) fn selected(&self) -> Option<gtk::Widget> {
        self.list.selected_row()?.child()
    }

    /// What the rows have in them.
    pub(super) fn contents(&self) -> impl Iterator<Item = gtk::Widget> + '_ {
        (0..).map_while(|index| self.list.row_at_index(index)?.child())
    }

    /// Update the buttons, and tell the dialog about a change.
    pub(super) fn update(&self) {
        let selected = self.list.selected_row().map(|row| row.index());
        self.remove.set_sensitive(selected.is_some());
        self.up.set_sensitive(selected.is_some_and(|i| i > 0));
        self.down
            .set_sensitive(selected.is_some_and(|i| self.list.row_at_index(i + 1).is_some()));
        if let Some(events) = self.events.get() {
            (events.changed)();
        }
        self.fit();
    }

    /// Have the window be as high as the rows need, once it shows.
    pub(super) fn fit(&self) {
        let window = self.list.root().and_downcast::<gtk::Window>();
        if let Some(window) = window.filter(WidgetExt::is_visible) {
            let height = dialog::fit_height(&window, self.height.get());
            self.height.set(height);
        }
    }
}
