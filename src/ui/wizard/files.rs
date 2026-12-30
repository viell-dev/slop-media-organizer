//! The list of the files, for going from one to another.

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::{
    folder::{Column, Records, bpm},
    grid::{CellId, Grid, RecordId},
    tags::Field,
    tr,
};

use crate::ui::{
    cells::{Cells, song},
    dialog,
    icons::Icon,
};

/// The size of the mark of the file that is heard, as in the tables.
const MARK: i32 = 12;

pub(super) struct Files {
    pub(super) widget: gtk::ScrolledWindow,
    pub(super) view: gtk::ListView,
    model: gtk::SingleSelection,
    shown: Rc<Shown>,
    /// Whether the selection changes without the user.
    filling: Cell<bool>,
}

/// What the rows show that are in sight.
struct Shown {
    cells: Cells,
    rows: RefCell<HashMap<u32, Row>>,
    /// The files with an edit.
    changed: RefCell<HashSet<RecordId>>,
}

#[derive(Clone)]
struct Row {
    widget: gtk::Box,
    number: gtk::Label,
    title: gtk::Label,
    /// Marks the file that is heard.
    heard: gtk::Image,
    unsure: gtk::Label,
}

impl Files {
    pub(super) fn new(cells: &Cells) -> Self {
        let shown = Rc::new(Shown {
            cells: cells.clone(),
            rows: RefCell::default(),
            changed: RefCell::default(),
        });
        let model = gtk::SingleSelection::new(None::<gtk::StringList>);
        let view = gtk::ListView::builder()
            .model(&model)
            .factory(&factory(&shown))
            .css_classes(["wizard-files"])
            .build();
        view.update_property(&[Property::Label(tr!("Files"))]);
        let widget = dialog::scrolled(&view)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .width_request(170)
            .build();
        Self {
            widget,
            view,
            model,
            shown,
            filling: Cell::default(),
        }
    }

    /// Call `chosen` with the row that the user goes to.
    pub(super) fn connect_chosen(self: &Rc<Self>, chosen: impl Fn(u32) + 'static) {
        let files = Rc::downgrade(self);
        self.model.connect_selected_notify(move |model| {
            if files.upgrade().is_some_and(|files| !files.filling.get()) {
                chosen(model.selected());
            }
        });
    }

    /// Show the files of the grid, with the row of its cursor selected.
    pub(super) fn show(&self) {
        let grid = self.shown.cells.grid();
        let changed = grid.changes().map(|(cell, _)| cell.record).collect();
        self.shown.changed.replace(changed);
        let (rows, current) = (grid.rows(), grid.cursor().map(|cursor| cursor.row));
        drop(grid);
        self.filling.set(true);
        if self.model.n_items() != rows {
            self.shown.rows.borrow_mut().clear();
            let items = vec![""; rows as usize];
            self.model.set_model(Some(&gtk::StringList::new(&items)));
        }
        if let Some(current) = current.filter(|current| *current != self.model.selected()) {
            self.model.set_selected(current);
            self.view
                .scroll_to(current, gtk::ListScrollFlags::NONE, None);
        }
        self.filling.set(false);
        let rows = self.shown.rows.borrow().clone();
        for (index, row) in rows {
            self.shown.fill(index, &row);
        }
    }
}

impl Shown {
    fn fill(&self, index: u32, row: &Row) {
        let grid = self.cells.grid();
        let named = grid.record_at(index);
        let named = named.and_then(|record| Some((record, name_at(&grid, record)?)));
        let Some((record, title)) = named else {
            return;
        };
        let changed = self.changed.borrow().contains(&record);
        row.number.set_text(&(index + 1).to_string());
        row.title.set_text(&title);
        set_class(&row.widget, "changed", changed);
        let mark = grid.mark(index);
        row.heard.set_visible(mark.is_some());
        let unsure = bpm::unsure(&grid, record);
        row.unsure.set_visible(unsure);
        let mut label = vec![&*title];
        label.extend(mark.map(|mark| mark.meaning));
        if changed {
            // Translators: A file in a list, for screen readers.
            label.push(tr!("changed"));
        }
        if unsure {
            // Translators: A file in a list, for screen readers.
            label.push(tr!("unsure BPM"));
        }
        let label = label.join(", ");
        row.widget.update_property(&[Property::Label(&label)]);
    }
}

/// What a song is called, also if only its number is known.
pub(super) fn name_at(grid: &Grid, record: RecordId) -> Option<String> {
    let columns = grid.source::<Records>()?.columns();
    let field = columns.field(Column::Tag(Field::Title))?;
    let cell = CellId { record, field };
    let number = grid.stand_in(cell).map(Cow::into_owned);
    Some(number.unwrap_or_else(|| song(grid, cell)))
}

pub(super) fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, has: bool) {
    if has {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
    }
}

fn factory(shown: &Rc<Shown>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let number = gtk::Label::builder()
            .width_chars(3)
            .xalign(1.0)
            .css_classes(["dim-label"])
            .build();
        let title = gtk::Label::builder().xalign(0.0).hexpand(true).build();
        dialog::shorten(&title);
        let heard = Icon::Play.image();
        heard.set_pixel_size(MARK);
        heard.set_visible(false);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&number);
        row.append(&title);
        row.append(&heard);
        row.append(
            &gtk::Label::builder()
                .label("?")
                .tooltip_text(tr!("Unsure BPM"))
                .visible(false)
                .build(),
        );
        list_item(item).set_child(Some(&row));
    });
    let filled = Rc::downgrade(shown);
    factory.connect_bind(move |_, item| {
        let item = list_item(item);
        let (Some(shown), Some(row)) = (filled.upgrade(), row(item)) else {
            return;
        };
        shown.fill(item.position(), &row);
        shown.rows.borrow_mut().insert(item.position(), row);
    });
    let emptied = Rc::downgrade(shown);
    factory.connect_unbind(move |_, item| {
        let item = list_item(item);
        if let Some(shown) = emptied.upgrade() {
            let mut rows = shown.rows.borrow_mut();
            // Another widget can show this row by now.
            let gone = |row: &Row| item.child().is_some_and(|child| child == row.widget);
            if rows.get(&item.position()).is_some_and(gone) {
                rows.remove(&item.position());
            }
        }
    });
    factory
}

fn list_item(item: &glib::Object) -> &gtk::ListItem {
    item.downcast_ref().expect("the factory is for a list")
}

fn row(item: &gtk::ListItem) -> Option<Row> {
    let widget = item.child().and_downcast::<gtk::Box>()?;
    let number = widget.first_child()?;
    let title = number.next_sibling()?;
    let heard = title.next_sibling()?;
    let unsure = heard.next_sibling().and_downcast()?;
    Some(Row {
        number: number.downcast().ok()?,
        widget,
        title: title.downcast().ok()?,
        heard: heard.downcast().ok()?,
        unsure,
    })
}
