//! The table with the files or songs and what they become.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gtk::{accessible::Property, glib, pango::EllipsizeMode, prelude::*};

/// The titles of the columns, how many characters wide their texts are, and whether they get the space
/// that is left. A column without a number is as wide as what it shows, which can change its place and
/// that of the others. One with a number stays, and cuts off what is longer.
pub(super) type Columns = &'static [(&'static str, Option<i32>, bool)];

/// The place of a row and of a column.
type Place = (u32, usize);

/// A text in the table.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Cell {
    pub(super) text: String,
    /// The class of a text that is no usual one.
    pub(super) class: Option<&'static str>,
    /// What there is to know besides.
    pub(super) tip: Option<String>,
    /// Whether the end of the text matters most, as that of a path does.
    is_path: bool,
}

impl Cell {
    pub(super) fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    pub(super) fn class(self, class: &'static str) -> Self {
        Self {
            class: Some(class),
            ..self
        }
    }

    pub(super) fn tip(self, tip: impl Into<String>) -> Self {
        Self {
            tip: Some(tip.into()),
            ..self
        }
    }

    pub(super) fn path(self) -> Self {
        Self {
            is_path: true,
            ..self
        }
    }

    fn show_in(&self, label: &gtk::Label) {
        label.set_text(&self.text);
        label.set_ellipsize(if self.is_path {
            EllipsizeMode::Start
        } else {
            EllipsizeMode::End
        });
        let classes: Vec<_> = self.class.into_iter().collect();
        label.set_css_classes(&classes);
    }
}

/// The texts by row, and the labels that show some of them now.
#[derive(Default)]
struct Texts {
    rows: RefCell<Vec<Vec<Cell>>>,
    labels: RefCell<HashMap<Place, gtk::Label>>,
}

impl Texts {
    fn tip(&self, label: &gtk::Label) -> Option<String> {
        let labels = self.labels.borrow();
        let (&(row, column), _) = labels.iter().find(|(_, shown)| *shown == label)?;
        let rows = self.rows.borrow();
        let cell = rows.get(row as usize)?.get(column)?;
        let cut_off = label.layout().is_ellipsized();
        cell.tip
            .clone()
            .or_else(|| cut_off.then(|| cell.text.clone()))
    }
}

pub(super) struct Table {
    pub(super) list: gtk::ColumnView,
    /// It only has the number of rows.
    model: gtk::StringList,
    texts: Rc<Texts>,
    columns: Columns,
}

impl Table {
    /// An empty table, whose name is only read out.
    pub(super) fn new(name: &str, columns: Columns) -> Self {
        let model = gtk::StringList::new(&[]);
        let list = gtk::ColumnView::builder()
            .model(&gtk::NoSelection::new(Some(model.clone())))
            .show_column_separators(true)
            .build();
        list.update_property(&[Property::Label(name)]);
        let texts = Rc::<Texts>::default();
        for (index, (title, width, expand)) in columns.iter().enumerate() {
            let factory = factory(&texts, index, *width);
            let column = gtk::ColumnViewColumn::new(Some(*title), Some(factory));
            column.set_expand(*expand);
            column.set_resizable(true);
            list.append_column(&column);
        }
        Self {
            list,
            model,
            texts,
            columns,
        }
    }

    pub(super) fn fill(&self, rows: Vec<Vec<Cell>>) {
        let names = vec![""; rows.len()];
        self.model.splice(0, self.model.n_items(), &[]);
        self.texts.rows.replace(rows);
        self.model.splice(0, 0, &names);
    }

    /// Change what a row has in some of the last columns.
    pub(super) fn set_last<const COUNT: usize>(&self, row: usize, cells: [Cell; COUNT]) {
        let first = self.columns.len() - COUNT;
        for (cell, column) in cells.into_iter().zip(first..) {
            let place = (u32::try_from(row).unwrap_or(u32::MAX), column);
            if let Some(label) = self.texts.labels.borrow().get(&place) {
                cell.show_in(label);
            }
            if let Some(cells) = self.texts.rows.borrow_mut().get_mut(row) {
                cells[column] = cell;
            }
        }
    }
}

fn factory(texts: &Rc<Texts>, column: usize, width: Option<i32>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    let shown = Rc::downgrade(texts);
    factory.connect_setup(move |_, item| {
        let label = gtk::Label::builder().xalign(0.0).has_tooltip(true).build();
        if let Some(width) = width {
            label.set_width_chars(width);
            label.set_max_width_chars(width);
        }
        let texts = shown.clone();
        label.connect_query_tooltip(move |label, _, _, _, tooltip| {
            let tip = texts.upgrade().and_then(|texts| texts.tip(label));
            tooltip.set_text(tip.as_deref());
            tip.is_some()
        });
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&label));
        }
    });
    let label = move |item: &glib::Object| {
        let item = item.downcast_ref::<gtk::ListItem>()?;
        let label = item.child().and_downcast::<gtk::Label>()?;
        Some(((item.position(), column), label))
    };
    let shown = Rc::downgrade(texts);
    factory.connect_bind(move |_, item| {
        if let Some((place, label)) = label(item)
            && let Some(texts) = shown.upgrade()
        {
            if let Some(cells) = texts.rows.borrow().get(place.0 as usize)
                && let Some(cell) = cells.get(column)
            {
                cell.show_in(&label);
            }
            texts.labels.borrow_mut().insert(place, label);
        }
    });
    let shown = Rc::downgrade(texts);
    factory.connect_unbind(move |_, item| {
        if let Some((_, label)) = label(item)
            && let Some(texts) = shown.upgrade()
        {
            // The item has no position any more.
            texts.labels.borrow_mut().retain(|_, shown| *shown != label);
        }
    });
    factory
}
