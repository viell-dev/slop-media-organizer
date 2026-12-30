//! A tab of the form with the fields in it.

use std::rc::Rc;

use gtk::{accessible::Property, prelude::*};
use media_organizer::{
    folder::{Records, credits},
    grid::Grid,
    tags, tr,
};

use super::{
    field::{Field, Input, Tempo},
    template::Page,
};
use crate::ui::TRAILING;

pub(super) struct Tab {
    pub(super) page: Page,
    /// The name of the tab, with a mark if the file has an edit in it.
    pub(super) label: gtk::Box,
    mark: gtk::Box,
    pub(super) content: gtk::ScrolledWindow,
    pub(super) fields: Vec<Rc<Field>>,
    /// Opens the list of all people, below the last tag that is a role.
    pub(super) credits: Option<gtk::Button>,
}

impl Tab {
    /// Lay out the tags of a page. With only one file, there is nothing to lock.
    pub(super) fn new(page: Page, grid: &Grid, locks: bool) -> Self {
        let records = grid.source::<Records>();
        let shown = (0..grid.rows()).filter_map(|row| grid.record_at(row));
        let is_file = |record: &_| records.is_some_and(|records| !records.is_song(*record));
        let files = shown.filter(is_file).count();
        let fields = page.fields.iter();
        let fields = fields.map(|(tag, id)| Field::new(*tag, *id, &grid.title(*id), files));
        let fields: Vec<_> = fields.map(Rc::new).collect();
        let rows = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(8)
            .css_classes(["wizard-fields"])
            .margin_end(TRAILING)
            .build();
        let custom = records.map(|records| records.columns().custom());
        let is_role =
            |field: &Rc<Field>| custom.is_some_and(|tags| credits::is_role(tags, field.tag));
        let last_role = fields.iter().rfind(|field| is_role(field));
        let mut credits = None;
        let mut row = 0;
        let mut rest = fields.iter().peekable();
        while let Some(field) = rest.next() {
            if locks && !field.has_pictures() {
                rows.attach(&field.lock, 0, row, 1, 1);
            }
            rows.attach(&field.label, 1, row, 1, 1);
            let line = line(field);
            // Such as the total beside the number that it belongs to.
            while let Some(second) = rest.next_if(|next| goes_beside(field.tag, next.tag)) {
                second.label.set_margin_start(16);
                if locks {
                    second.lock.set_margin_start(16);
                    second.label.set_margin_start(0);
                    line.append(&second.lock);
                }
                line.append(&second.label);
                line.append(&self::line(second));
            }
            rows.attach(&line, 2, row, 1, 1);
            if field.has_lines() || field.has_pictures() {
                field.lock.set_valign(gtk::Align::Start);
                field.label.set_valign(gtk::Align::Start);
                field.label.set_margin_top(4);
                field.lock.set_margin_top(1);
            }
            row += 1;
            if last_role.is_some_and(|last| last.id == field.id) {
                let button = gtk::Button::builder()
                    .label(tr!("Edit Credits"))
                    .tooltip_text(tr!("Show the people of all roles in one list"))
                    .halign(gtk::Align::Start)
                    .focus_on_click(false)
                    .css_classes(["field-more"])
                    .build();
                rows.attach(&button, 2, row, 1, 1);
                credits = Some(button);
                row += 1;
            }
        }
        let mark = gtk::Box::builder()
            .css_classes(["tab-mark"])
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        let label = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        label.append(&gtk::Label::new(Some(page.title())));
        label.append(&mark);
        let content = gtk::ScrolledWindow::builder()
            .child(&rows)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .css_classes(["view"])
            .build();
        Self {
            page,
            label,
            mark,
            content,
            fields,
            credits,
        }
    }

    pub(super) fn set_changed(&self, changed: bool) {
        self.mark.set_visible(changed);
        let title = self.page.title();
        let label = if changed {
            // Translators: The name of a tab with an edit in it, for screen readers.
            tr!("{title}, changed", title)
        } else {
            title.to_owned()
        };
        self.label.update_property(&[Property::Label(&label)]);
    }
}

/// Whether the second tag has room beside the first one.
fn goes_beside(first: tags::Field, second: tags::Field) -> bool {
    second.number() == Some(first)
        || (first, second) == (tags::Field::Rating, tags::Field::Favorite)
}

/// The value with the button beside it.
fn line(field: &Field) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let widget = &field.widget;
    match (field.width(), &field.input) {
        (Some(width), Input::Line(entry) | Input::Stars(entry, _)) => {
            entry.set_width_chars(width);
            entry.set_max_width_chars(width);
        }
        (Some(_), _) => {}
        (None, _) => widget.set_hexpand(true),
    }
    line.append(widget);
    if let Some((button, _)) = &field.more {
        line.append(button);
    }
    for widget in field.tempo.iter().flat_map(Tempo::widgets) {
        line.append(widget);
    }
    line
}
