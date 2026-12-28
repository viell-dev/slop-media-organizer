//! One level of children. The order remains a permutation of all records. Its visible prefix
//! contains parents with their open children, and the rest are the children of closed parents.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

use super::{Grid, RecordId, order::Order};
use crate::reorder::To;

/// The most rows that the canvas can display, including children of open parents.
pub const MAX_ROWS: u32 = 1_000_000;

/// A record and the rows it can show underneath it. Each record belongs to at most one
/// branch, either as the parent or as one of its children.
#[derive(Debug, Clone)]
pub struct Branch {
    /// Stable and unique across refreshes and filters, even when record IDs change.
    pub key: i64,
    /// The record that can be opened.
    pub parent: RecordId,
    /// Records in playback order, each with its original one-based number in the recording.
    pub children: Vec<(RecordId, u32)>,
}

#[derive(Default)]
pub(super) struct Tree {
    /// Index into the source's branches by parent.
    branches: HashMap<RecordId, usize>,
    /// Parent and original number of each child.
    children: HashMap<RecordId, (RecordId, u32)>,
    open: HashSet<i64>,
    /// Sorted positions for numbering the top-level rows without counting children.
    child_rows: Vec<u32>,
    pub(super) hidden: u32,
    largest: u32,
}

impl Tree {
    fn index(&mut self, branches: &[Branch], count: u32) {
        self.branches.clear();
        self.children.clear();
        self.largest = 0;
        let mut keys = HashSet::new();
        for (index, branch) in branches.iter().enumerate() {
            if branch.children.is_empty() {
                continue;
            }
            let parent = branch.parent;
            assert!(keys.insert(branch.key), "each branch needs its own key");
            assert!(parent.0 < count);
            let previous = self.branches.insert(parent, index);
            assert!(previous.is_none(), "a parent has only one branch");
            for &(child, number) in &branch.children {
                assert!(child.0 < count && number > 0);
                let previous = self.children.insert(child, (parent, number));
                assert!(previous.is_none(), "a child belongs to only one branch");
                self.largest = self.largest.max(number);
            }
        }
        assert!(
            self.branches
                .keys()
                .all(|key| !self.children.contains_key(key))
        );
    }

    pub(super) fn place(&self, row: u32) -> u32 {
        let before = self.child_rows.partition_point(|&child| child < row);
        row - u32::try_from(before).expect("children fit the record count")
    }

    /// Keep a full inverse order, including for edits that are currently out of sight.
    pub(super) fn project(&mut self, roots: Vec<RecordId>, branches: &[Branch]) -> Vec<RecordId> {
        self.child_rows.clear();
        self.hidden = 0;
        if self.branches.is_empty() {
            return roots;
        }
        let mut room = (MAX_ROWS as usize).saturating_sub(roots.len());
        let mut records = Vec::with_capacity(roots.len() + self.children.len());
        for parent in roots {
            records.push(parent);
            let Some(&index) = self.branches.get(&parent) else {
                continue;
            };
            let branch = &branches[index];
            if !self.open.contains(&branch.key) {
                continue;
            }
            // A refresh may have added records to a previously full grid.
            if branch.children.len() > room {
                self.open.remove(&branch.key);
                continue;
            }
            room -= branch.children.len();
            for &(child, _) in &branch.children {
                self.child_rows
                    .push(u32::try_from(records.len()).expect("rows fit u32"));
                records.push(child);
            }
        }
        for branch in branches {
            if !self.open.contains(&branch.key) {
                for &(child, _) in &branch.children {
                    records.push(child);
                    self.hidden += 1;
                }
            }
        }
        records
    }
}

impl Grid {
    /// Whether there are records here that can be opened.
    #[must_use]
    pub fn has_branches(&self) -> bool {
        !self.tree.branches.is_empty()
    }

    /// Whether there are more rows that an expansion could show.
    #[must_use]
    pub fn has_closed_branches(&self) -> bool {
        self.tree.hidden > 0
    }

    /// How many records have a number of their own in the gutter.
    #[must_use]
    pub fn top_level_rows(&self) -> u32 {
        self.tree.place(self.rows())
    }

    /// The largest child number, including in closed branches, or zero in a flat grid.
    #[must_use]
    pub fn largest_child_number(&self) -> u32 {
        self.tree.largest
    }

    /// The parent of a child, whether currently visible or not.
    #[must_use]
    pub fn parent(&self, record: RecordId) -> Option<RecordId> {
        self.tree.children.get(&record).map(|p| p.0)
    }

    /// The displayed row of a record. Closed children and unknown records have none.
    #[must_use]
    pub fn visible_row(&self, record: RecordId) -> Option<u32> {
        (record.0 < self.source.records())
            .then(|| self.order.row(record))
            .filter(|&row| row < self.rows())
    }

    /// What to show beside this row. Only the part before the dot changes on sorting.
    #[must_use]
    pub fn row_label(&self, row: u32) -> String {
        let number = self.place(row) + 1;
        if !self.has_branches() {
            return number.to_string();
        }
        match self.tree.children.get(&self.order.record(row)) {
            Some((_, child)) => format!("{number}.{child}"),
            None => number.to_string(),
        }
    }

    /// Whether to draw the value of a valid cell lighter, as it is that of the parent. A pending edit
    /// gives it one of its own, or takes that away.
    #[must_use]
    pub fn subdued(&self, cell: super::CellId) -> bool {
        let whole = self
            .source
            .part(cell.field)
            .map_or(cell.field, |part| part.whole);
        let whole = super::CellId {
            field: whole,
            ..cell
        };
        match self.edits.get(whole) {
            Some(edit) if edit.is_empty() => {
                self.source.inherited(whole.record, whole.field).is_some()
            }
            Some(_) => false,
            None => self.source.subdued(cell.record, cell.field),
        }
    }

    /// The pending edit of the same field of the parent, whose value a cell has.
    pub(super) fn of_parent(&self, cell: super::CellId) -> Option<Cow<'_, str>> {
        let record = self.parent(cell.record)?;
        let edit = self.edits.get(super::CellId { record, ..cell })?;
        Some(Cow::Borrowed(edit))
    }

    fn branch(&self, parent: RecordId) -> Option<&Branch> {
        self.tree
            .branches
            .get(&parent)
            .map(|&i| &self.source.branches()[i])
    }

    /// Whether the record is open, or `None` if it has no children.
    #[must_use]
    pub fn is_expanded(&self, record: RecordId) -> Option<bool> {
        self.branch(record)
            .map(|branch| self.tree.open.contains(&branch.key))
    }

    /// Parents that are open in this view.
    pub fn expanded(&self) -> impl Iterator<Item = RecordId> + '_ {
        self.tree
            .branches
            .keys()
            .copied()
            .filter(|&r| self.is_expanded(r) == Some(true))
    }

    /// Carry expansion across a filter or refresh before restoring the selection. Keep the keys
    /// of open parents temporarily absent from this view as well.
    pub fn restore_expansion(&mut self, previous: &Self) {
        if self.tree.open == previous.tree.open {
            return;
        }
        self.tree.open.clone_from(&previous.tree.open);
        if self.has_branches() {
            self.show_branches();
        }
    }

    /// Open or close a parent, returning whether it changed. Opening never hides another
    /// record to fit [`MAX_ROWS`].
    pub fn set_expanded(&mut self, parent: RecordId, expanded: bool) -> bool {
        let Some(branch) = self.branch(parent) else {
            return false;
        };
        let key = branch.key;
        if expanded && branch.children.len() > MAX_ROWS.saturating_sub(self.rows()) as usize {
            return false;
        }
        let changed = if expanded {
            self.tree.open.insert(key)
        } else {
            self.tree.open.remove(&key)
        };
        if changed {
            self.show_branches();
        }
        changed
    }

    /// Open or close all parents in this view in one pass. If they would not all fit, leave
    /// the view as it is. Return whether the visible rows changed.
    pub fn set_all_expanded(&mut self, expanded: bool) -> bool {
        if expanded && self.source.records() > MAX_ROWS {
            return false;
        }
        let mut changed = false;
        for index in self.tree.branches.values() {
            let key = self.source.branches()[*index].key;
            changed |= if expanded {
                self.tree.open.insert(key)
            } else {
                self.tree.open.remove(&key)
            };
        }
        if changed {
            self.show_branches();
        }
        changed
    }

    /// Rebuild the sparse index after changing which records belong together. Extending the
    /// source does this automatically. An ordinary value or mark update needs no such work.
    pub fn refresh_branches(&mut self) {
        if self.source.branches().is_empty() && !self.has_branches() {
            return;
        }
        self.tree
            .index(self.source.branches(), self.source.records());
        // A former child may now be a root. Until sorted, it belongs in source order,
        // not at the end where closed children are kept.
        let order = if self.active_sort().next().is_none() {
            &self.unsorted
        } else {
            &self.order
        };
        self.display(self.roots(order));
    }

    pub(super) fn roots(&self, order: &Order) -> Vec<RecordId> {
        let records = (0..self.source.records()).map(|i| order.record(i));
        if !self.has_branches() {
            return records.collect();
        }
        records
            .filter(|r| !self.tree.children.contains_key(r))
            .collect()
    }

    fn show_branches(&mut self) {
        let roots = self.roots(&self.order);
        self.display(roots);
    }

    fn display(&mut self, roots: Vec<RecordId>) {
        let records = self.tree.project(roots, self.source.branches());
        let next = Order::from_records(records);
        let visible = self.rows();
        if let Some(rows) = &mut self.rows {
            let hidden = (visible..self.source.records()).map(|row| {
                let child = next.record(row);
                (child, self.tree.children[&child].0)
            });
            rows.hide(hidden);
        } else {
            self.selection
                .project(&self.order, &next, visible, |child| {
                    self.tree.children[&child].0
                });
        }
        self.order = next;
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Moving an editor row moves the whole recording, including children that are out of sight.
    pub(super) fn move_branches(&mut self, to: To) -> bool {
        let roots = self.roots(&self.order);
        let mut moves = vec![false; roots.len()];
        for row in self.touched_rows() {
            let record = self.order.record(row);
            let parent = self.parent(record).unwrap_or(record);
            moves[self.tree.place(self.order.row(parent)) as usize] = true;
        }
        let to = match to {
            To::Gap(gap) => {
                let before = roots.partition_point(|&root| (self.order.row(root) as usize) < gap);
                To::Gap(before)
            }
            other => other,
        };
        let Some(order) = to.order(&moves) else {
            return false;
        };
        self.display(order.into_iter().map(|i| roots[i]).collect());
        self.unsorted = self.order.clone();
        self.sort.clear();
        self.stale = false;
        true
    }
}
