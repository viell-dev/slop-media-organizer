//! The groups at the top of the navigation tree, in the user's order without the hidden ones.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
};

use gtk::{gio, glib, prelude::*};

use super::{
    Node, Target,
    indexed::{Indexed, update},
    layout::{Group, Layout},
    row_target,
};

/// The top rows.
pub(super) struct Top {
    pub(super) rows: gio::ListStore,
    layout: RefCell<Layout>,
    /// A hidden group that is shown because a command led to it, until a row of another one is
    /// selected.
    revealed: Cell<Option<Group>>,
    /// The rows below the expanded ones while these are moved, by what the row above them shows.
    held: RefCell<HashMap<Target, gio::ListModel>>,
}

/// An expanded row, as it was before it was moved.
struct Expanded {
    target: Target,
    below: Vec<Expanded>,
}

impl Top {
    pub(super) fn new(layout: Layout) -> Self {
        Self {
            rows: gio::ListStore::new::<glib::BoxedAnyObject>(),
            layout: RefCell::new(layout),
            revealed: Cell::default(),
            held: RefCell::default(),
        }
    }

    /// What the rows show now.
    pub(super) fn targets(&self) -> Vec<Target> {
        let rows = self.rows.iter::<glib::BoxedAnyObject>().flatten();
        rows.map(|node| node.borrow::<Node>().target.clone())
            .collect()
    }

    /// The rows below an expanded one that is being moved.
    pub(super) fn held(&self, target: &Target) -> Option<gio::ListModel> {
        self.held.borrow().get(target).cloned()
    }

    pub(super) fn revealed(&self) -> Option<Group> {
        self.revealed.get()
    }

    /// Show `group` if it is hidden. Return whether that changes which rows there are.
    pub(super) fn reveal(&self, group: Group) -> bool {
        !self.layout.borrow().shows(group) && self.revealed.replace(Some(group)) != Some(group)
    }

    /// Hide the revealed group again.
    pub(super) fn conceal(&self) {
        self.revealed.take();
    }

    pub(super) fn set_layout(&self, layout: Layout) {
        let revealed = self.revealed.take();
        self.revealed
            .set(revealed.filter(|group| !layout.shows(*group)));
        self.layout.replace(layout);
    }

    /// Bring the rows up to date with the layout and the groups there are. A row that moves or
    /// changes its name keeps the ones below it that are expanded.
    pub(super) fn update(&self, tree: &gtk::TreeListModel, indexed: &Indexed) {
        let rows = self.nodes(indexed);
        let old: Vec<_> = self
            .rows
            .iter::<glib::BoxedAnyObject>()
            .flatten()
            .map(|node| node.borrow::<Node>().clone())
            .collect();
        let stay = old
            .iter()
            .filter(|old| rows.iter().any(|row| row.target == old.target));
        let remain = rows
            .iter()
            .filter(|row| old.iter().any(|old| old.target == row.target));
        let expanded = if stay.eq(remain) {
            Vec::new()
        } else {
            let rows = (0..self.rows.n_items()).filter_map(|index| tree.child_row(index));
            rows.filter_map(|row| self.hold(&row)).collect()
        };
        update(&self.rows, &rows, &HashSet::new());
        let places = (0..).zip(&rows);
        for (place, row) in places {
            let expanded = expanded
                .iter()
                .find(|row_before| row_before.target == row.target);
            if let Some((expanded, row)) = expanded.zip(tree.child_row(place)) {
                expanded.restore(&row);
            }
        }
        self.held.take();
    }

    /// The rows to show: those in the layout and the revealed one at its place there.
    fn nodes(&self, indexed: &Indexed) -> Vec<Node> {
        let revealed = self.revealed.get();
        let layout = self.layout.borrow();
        let layout = indexed.with_libraries(|libraries| layout.complete(libraries));
        let groups = layout.groups().iter();
        let shown = groups.filter(|(group, shown)| *shown || revealed == Some(*group));
        shown
            .filter_map(|(group, _)| indexed.group(*group))
            .collect()
    }

    /// Note which of a row and the rows below it are expanded, and keep those that they show.
    fn hold(&self, row: &gtk::TreeListRow) -> Option<Expanded> {
        let rows = row.children().filter(|_| row.is_expanded())?;
        let target = row_target(row)?;
        let below = (0..rows.n_items()).filter_map(|index| self.hold(&row.child_row(index)?));
        let below = below.collect();
        self.held.borrow_mut().insert(target.clone(), rows);
        Some(Expanded { target, below })
    }
}

impl Expanded {
    /// Expand `row`, which takes the place of the one this was, and those below it.
    fn restore(&self, row: &gtk::TreeListRow) {
        row.set_expanded(true);
        let Some(rows) = row.children() else {
            return;
        };
        // Both are in the same order.
        let mut index = 0;
        for expanded in &self.below {
            let shows = |index| {
                let node = rows.item(index).and_downcast::<glib::BoxedAnyObject>();
                node.is_some_and(|node| node.borrow::<Node>().target == expanded.target)
            };
            while index < rows.n_items() && !shows(index) {
                index += 1;
            }
            if let Some(row) = row.child_row(index) {
                expanded.restore(&row);
            }
            index += 1;
        }
    }
}
