//! What a refresh does with the library folders, at the end of their rows.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use gtk::{accessible::Property, glib, prelude::*};

use super::{super::progress::Work, Target, row_target};
use crate::ui::icons::Icon;

#[derive(Default)]
pub(super) struct Busy {
    work: RefCell<HashMap<Target, Work>>,
    rows: RefCell<Vec<Row>>,
}

/// A row of the list, which shows one item after the other.
struct Row {
    item: glib::WeakRef<gtk::ListItem>,
    /// Turns while something is done.
    spinner: gtk::Spinner,
    waiting: gtk::Image,
    /// What the tooltip shows. Each new text of a usual tooltip would start its delay again, so
    /// that it would never show while the numbers change.
    text: gtk::Label,
    /// Follows whether the row is expanded.
    expanded: Option<(gtk::TreeListRow, glib::SignalHandlerId)>,
}

impl Busy {
    /// Add what shows it to the end of a new row with this content.
    pub(super) fn add_row(&self, item: &gtk::ListItem, content: &gtk::Box) {
        let row = Row {
            item: item.downgrade(),
            spinner: gtk::Spinner::new(),
            waiting: Icon::Waiting.image(),
            text: gtk::Label::new(None),
            expanded: None,
        };
        row.waiting.add_css_class("dim-label");
        for widget in row.widgets() {
            let text = row.text.clone();
            widget.set_has_tooltip(true);
            widget.connect_query_tooltip(move |_, _, _, _, tooltip| {
                tooltip.set_custom(Some(&text));
                true
            });
        }
        row.show(None);
        content.append(&row.spinner);
        content.append(&row.waiting);
        self.rows.borrow_mut().push(row);
    }

    /// Show what is done with the item that a row has got.
    pub(super) fn bind(self: &Rc<Self>, item: &gtk::ListItem) {
        let expanded = item.item().and_downcast::<gtk::TreeListRow>().map(|row| {
            let (busy, item) = (Rc::downgrade(self), item.downgrade());
            let follow = row.connect_expanded_notify(move |_| {
                if let (Some(busy), Some(item)) = (busy.upgrade(), item.upgrade()) {
                    busy.show(&item);
                }
            });
            (row, follow)
        });
        self.with_row(item, |row| row.expanded = expanded);
        self.show(item);
    }

    /// A row has lost its item.
    pub(super) fn unbind(&self, item: &gtk::ListItem) {
        let expanded = self.with_row(item, |row| row.expanded.take());
        if let Some((row, follow)) = expanded.flatten() {
            row.disconnect(follow);
        }
    }

    fn with_row<R>(&self, item: &gtk::ListItem, act: impl FnOnce(&mut Row) -> R) -> Option<R> {
        let mut rows = self.rows.borrow_mut();
        let mut rows = rows.iter_mut();
        let row = rows.find(|row| row.item.upgrade().as_ref() == Some(item));
        row.map(act)
    }

    /// Show what is done with the items that have something to be done.
    pub(super) fn set(&self, work: HashMap<Target, Work>) {
        if *self.work.borrow() == work {
            return;
        }
        self.work.replace(work);
        self.rows.borrow_mut().retain(|row| {
            let item = row.item.upgrade();
            row.show(item.as_ref().and_then(|item| self.of(item)));
            item.is_some()
        });
    }

    fn show(&self, item: &gtk::ListItem) {
        let work = self.of(item);
        self.with_row(item, |row| row.show(work));
    }

    /// What is done with an item. The row of a library shows it only while those of its folders are
    /// not in view.
    fn of(&self, item: &gtk::ListItem) -> Option<Work> {
        let row = item.item().and_downcast::<gtk::TreeListRow>()?;
        let target = row_target(&row)?;
        let in_view = matches!(target, Target::Library(_)) && row.is_expanded();
        let work = self.work.borrow();
        work.get(&target).copied().filter(|_| !in_view)
    }

    /// Whether the spinner of a row turns, and the tooltip, if it shows something.
    #[cfg(test)]
    pub(super) fn shown(&self, row: &gtk::TreeListRow) -> Option<(bool, String)> {
        let rows = self.rows.borrow();
        let row = rows.iter().find(|shown| {
            let item = shown.item.upgrade().and_then(|item| item.item());
            item.and_downcast().as_ref() == Some(row)
        })?;
        let visible = row.widgets().map(WidgetExt::get_visible);
        assert_ne!(visible, [true, true], "one at a time");
        let shows = visible.contains(&true);
        shows.then(|| (row.spinner.is_spinning(), row.text.text().into()))
    }
}

impl Row {
    fn widgets(&self) -> [&gtk::Widget; 2] {
        [self.spinner.upcast_ref(), self.waiting.upcast_ref()]
    }

    fn show(&self, work: Option<Work>) {
        let waits = work == Some(Work::Waiting);
        let works = work.is_some() && !waits;
        self.spinner.set_visible(works);
        self.spinner.set_spinning(works);
        self.waiting.set_visible(waits);
        if let Some(text) = work.map(Work::text) {
            let widget = self.widgets()[usize::from(waits)];
            widget.update_property(&[Property::Label(&text)]);
            self.text.set_text(&text);
        }
    }
}
