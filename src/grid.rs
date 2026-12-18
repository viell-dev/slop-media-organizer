//! Display-independent grid state: records from a data source, their display order, pending
//! edits, and the cell selection.
//!
//! Records and fields have stable IDs from the [`Source`]. Display positions change when rows are
//! sorted or columns move, so anything that must follow a value, such as a pending edit or an
//! open editor, is keyed by [`CellId`] rather than by [`Position`].

mod bulk;
mod edits;
mod form;
mod order;
mod selection;

use std::{any::Any, borrow::Cow, collections::HashSet, rc::Rc};

use crate::natural::Natural;

pub use self::bulk::LetterCase;
pub use self::form::{FieldSummary, FormSummary, SharedValue};
pub use self::selection::{Move, Range, Select};
use self::{
    edits::Edits,
    order::Order,
    selection::{Selection, Size},
};

/// The stable identity of a record in a [`Source`], independent of display order.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RecordId(pub u32);

/// The stable identity of a field in a [`Source`], independent of column order.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FieldId(pub usize);

/// The value of one field of one record.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CellId {
    /// The record holding the value.
    pub record: RecordId,
    /// The field of the record.
    pub field: FieldId,
}

/// A zero-based location in display order.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Position {
    /// Display row.
    pub row: u32,
    /// Display column.
    pub column: usize,
}

/// Original record values shown by a [`Grid`].
///
/// Record IDs run from zero below [`records`](Self::records) and field IDs from zero below
/// [`fields`](Self::fields). Both counts stay fixed while a grid shows the source.
pub trait Source: Any {
    /// Return the number of records.
    fn records(&self) -> u32;

    /// Return the number of fields.
    fn fields(&self) -> usize;

    /// Return the display title of a valid field.
    fn title(&self, field: FieldId) -> Cow<'_, str>;

    /// Return the original text of a valid record field.
    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str>;

    /// Return whether the field is a tag shown in the form.
    fn tag_field(&self, _field: FieldId) -> bool {
        false
    }

    /// Whether this entire field is read-only, independent of which records are loaded.
    fn read_only_field(&self, _field: FieldId) -> bool {
        false
    }

    /// Explain an incompatible edit detectable without accessing the file.
    fn invalid_reason(&self, _cell: CellId, _text: &str) -> Option<&'static str> {
        None
    }

    /// React to an edit or history replay. Return any additional field changed.
    fn edited(&mut self, _record: RecordId) -> Option<FieldId> {
        None
    }

    /// Return whether a valid cell accepts edits.
    fn editable(&self, cell: CellId) -> bool {
        let _ = cell;
        true
    }
}

/// How one column takes part in the sort.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Sort {
    /// Whether the order is descending.
    pub descending: bool,
    /// The column's place among several sort columns, from one.
    pub rank: Option<usize>,
    /// Whether an edit or a source update may have left rows out of order.
    ///
    /// Rows stay in place after a change, so a value being edited does not jump away.
    pub stale: bool,
}

#[derive(Clone, Copy, Debug)]
struct SortKey {
    field: FieldId,
    descending: bool,
}

/// Records from a source in display order, with pending edits and a cell selection.
pub struct Grid {
    source: Box<dyn Source>,
    columns: Vec<FieldId>,
    column_order: Vec<FieldId>,
    order: Order,
    /// Sort fields by priority. Without any, records keep the source's order.
    sort: Vec<SortKey>,
    stale: bool,
    edits: Edits,
    selection: Selection,
    selection_revision: u64,
    undo: Vec<Command>,
    redo: Vec<Command>,
    /// Cells whose edits became source values, to drop from the history before its next use.
    settled: HashSet<CellId>,
}

type Command = Vec<(CellId, Option<Rc<str>>)>;

impl Grid {
    /// Show every record and field of a source in its original order.
    #[must_use]
    pub fn new(source: Box<dyn Source>) -> Self {
        let columns: Vec<_> = (0..source.fields()).map(FieldId).collect();
        let mut grid = Self {
            source,
            column_order: columns.clone(),
            columns,
            order: Order::default(),
            sort: Vec::new(),
            stale: false,
            edits: Edits::default(),
            selection: Selection::default(),
            selection_revision: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            settled: HashSet::new(),
        };
        grid.selection = Selection::new(grid.size());
        grid
    }

    /// Return the number of display rows.
    #[must_use]
    pub fn rows(&self) -> u32 {
        self.source.records()
    }

    /// Return the number of display columns.
    #[must_use]
    pub fn columns(&self) -> usize {
        self.columns.len()
    }

    fn size(&self) -> Size {
        Size {
            rows: self.rows(),
            columns: self.columns(),
        }
    }

    /// Return the focused position, or `None` when the grid has no cells.
    #[must_use]
    pub fn cursor(&self) -> Option<Position> {
        self.selection.cursor()
    }

    /// Return the currently actionable range, or `None` when the grid has no cells.
    #[must_use]
    pub fn active_range(&self) -> Option<Range> {
        self.selection.active_range()
    }

    /// Inclusive corners of each selected rectangle in display order, active range first.
    pub fn selected_ranges(&self) -> impl Iterator<Item = (Position, Position)> + '_ {
        self.selection
            .ranges()
            .map(|range| range.bounds(self.size()))
    }

    /// Return whether a position is in any selected range.
    #[must_use]
    pub fn is_selected(&self, position: Position) -> bool {
        self.selection.contains(position, self.size())
    }

    /// Return the field shown in a valid display column.
    #[must_use]
    pub fn field(&self, column: usize) -> FieldId {
        self.columns[column]
    }

    /// Return the display title of a valid field.
    #[must_use]
    pub fn title(&self, field: FieldId) -> Cow<'_, str> {
        self.source.title(field)
    }

    /// Return the record and field at a valid display position.
    #[must_use]
    pub fn cell(&self, position: Position) -> CellId {
        CellId {
            record: self.order.record(position.row),
            field: self.field(position.column),
        }
    }

    /// Return where a cell is displayed, or `None` when its field has no column.
    #[must_use]
    pub fn position(&self, cell: CellId) -> Option<Position> {
        let column = self.columns.iter().position(|&field| field == cell.field)?;
        (cell.record.0 < self.rows()).then(|| Position {
            row: self.order.row(cell.record),
            column,
        })
    }

    /// Return how a valid display column is sorted, if it is.
    #[must_use]
    pub fn sort(&self, column: usize) -> Option<Sort> {
        let field = self.field(column);
        let index = self.sort.iter().position(|key| key.field == field)?;
        Some(Sort {
            descending: self.sort[index].descending,
            rank: (self.sort.len() > 1).then_some(index + 1),
            stale: self.stale,
        })
    }

    /// Return whether a valid cell accepts edits.
    #[must_use]
    pub fn editable(&self, cell: CellId) -> bool {
        self.source.editable(cell)
    }

    /// Whether this field is read-only for all records.
    #[must_use]
    pub fn read_only_field(&self, field: FieldId) -> bool {
        self.source.read_only_field(field)
    }

    /// Explain an invalid pending value. Unedited source values are left alone.
    #[must_use]
    pub fn invalid_reason(&self, cell: CellId) -> Option<&'static str> {
        self.source.invalid_reason(cell, self.edits.get(cell)?)
    }

    /// Read the source without marking the sort stale.
    #[must_use]
    pub fn source<T: Source>(&self) -> Option<&T> {
        let source: &dyn Any = self.source.as_ref();
        source.downcast_ref()
    }

    /// Change the source in place if it has type `T`, and return the closure's result.
    ///
    /// Original values may change, so a sort becomes stale. The closure must keep the numbers of
    /// records and fields.
    ///
    /// # Panics
    ///
    /// Panics if the closure changes the number of records or fields.
    pub fn update_source<T: Source, R>(&mut self, update: impl FnOnce(&mut T) -> R) -> Option<R> {
        let (records, fields) = (self.source.records(), self.source.fields());
        let source: &mut dyn Any = self.source.as_mut();
        let result = update(source.downcast_mut()?);
        assert_eq!(
            (records, fields),
            (self.source.records(), self.source.fields()),
            "a source update keeps its shape"
        );
        self.stale = true;
        Some(result)
    }

    /// Pending changes by stable identity, independent of display order.
    pub fn changes(&self) -> impl Iterator<Item = (CellId, &str)> {
        self.edits.iter()
    }

    /// Drop edits now matching a refreshed record. Other pending values survive save undo.
    ///
    /// A dropped edit is part of the source, so undoing or redoing it would no longer change the
    /// cell. Its steps leave the undo history, and commands left empty disappear.
    pub fn reconcile(&mut self, record: RecordId) {
        for field in (0..self.source.fields()).map(FieldId) {
            let cell = CellId { record, field };
            if self
                .edits
                .get(cell)
                .is_some_and(|value| value.as_ref() == self.source.text(record, field))
            {
                self.edits.swap(cell, None);
                // Pruning here would scan the whole history once per saved file.
                self.settled.insert(cell);
            }
        }
    }

    /// Return the number of pending edits.
    #[must_use]
    pub fn pending_edits(&self) -> usize {
        self.edits.len()
    }

    /// Return whether a cell has an edit that has not been saved.
    #[must_use]
    pub fn is_pending(&self, cell: CellId) -> bool {
        self.edits.get(cell).is_some()
    }

    /// Select a cell or extend the active range to it.
    pub fn select(&mut self, position: Position, how: Select) {
        self.selection.select(position, how, self.size());
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Select the whole row at a position.
    pub fn select_row_at(&mut self, position: Position, how: Select) {
        self.selection.select_rows(position, how, self.size());
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Select the whole column at a position.
    pub fn select_column_at(&mut self, position: Position, how: Select) {
        self.selection.select_columns(position, how, self.size());
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Select every cell, leaving the cursor in place.
    pub fn select_all(&mut self) {
        self.selection.select_all(self.size());
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Move the cursor, clamping to the grid on every edge.
    pub fn navigate(&mut self, movement: Move, how: Select) {
        self.selection.navigate(movement, how, self.size());
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Return the current text of a valid display position.
    #[must_use]
    pub fn text(&self, position: Position) -> Cow<'_, str> {
        self.value(self.cell(position))
    }

    /// Return the current text of a valid cell, including any pending edit.
    #[must_use]
    pub fn value(&self, cell: CellId) -> Cow<'_, str> {
        self.edits.get(cell).map_or_else(
            || self.source.text(cell.record, cell.field),
            |value| Cow::Borrowed(value),
        )
    }

    /// Replace the text of a valid cell, returning whether the cell accepted the edit.
    pub fn edit(&mut self, cell: CellId, value: &str) -> bool {
        if !self.editable(cell) {
            return false;
        }
        let mut command = Command::new();
        self.change(&mut command, cell, Rc::from(value));
        self.record(command);
        true
    }

    /// Copy the top row of the active range down, field by field, skipping read-only cells.
    ///
    /// A range with a single row fills every row below it.
    ///
    /// A column whose top cell is read-only is skipped entirely: its text may stand for a value
    /// that is missing, such as a file that has not loaded, rather than an empty one.
    ///
    /// Returns the number of cells changed below the source row.
    pub fn fill_down(&mut self) -> usize {
        let Some(range) = self.active_range() else {
            return 0;
        };
        let (first, mut last) = range.bounds(self.size());
        if first.row == last.row {
            last.row = self.rows() - 1;
        }
        let mut command = Command::new();
        for column in first.column..=last.column {
            let source = self.cell(Position {
                row: first.row,
                column,
            });
            if !self.editable(source) {
                continue;
            }
            let value: Rc<str> = self.value(source).into();
            for row in first.row + 1..=last.row {
                self.change(
                    &mut command,
                    self.cell(Position { row, column }),
                    Rc::clone(&value),
                );
            }
        }
        self.record(command)
    }

    /// All fields in layout order with their visibility.
    pub fn column_layout(&self) -> impl Iterator<Item = (FieldId, bool)> + '_ {
        self.column_order
            .iter()
            .map(|&field| (field, self.columns.contains(&field)))
    }

    /// Apply a layout and start a fresh selection at the focused cell or its neighbour.
    /// Omitted fields are appended, visible, in source order.
    pub fn set_column_layout(&mut self, layout: impl IntoIterator<Item = (FieldId, bool)>) {
        let focused = self.cursor().map(|cursor| (cursor, self.cell(cursor)));
        let mut order = Vec::new();
        let mut visible = Vec::new();
        for (field, shown) in layout {
            if field.0 < self.source.fields() && !order.contains(&field) {
                order.push(field);
                if shown {
                    visible.push(field);
                }
            }
        }
        for field in (0..self.source.fields()).map(FieldId) {
            if !order.contains(&field) {
                order.push(field);
                visible.push(field);
            }
        }
        if visible.is_empty()
            && let Some(&first) = order.first()
        {
            visible.push(first);
        }
        self.columns = visible;
        self.column_order = order;
        if let Some((cursor, cell)) = focused {
            let position = self.position(cell).unwrap_or(Position {
                column: cursor.column.min(self.columns.len().saturating_sub(1)),
                ..cursor
            });
            self.select(position, Select::Replace);
        }
    }

    /// Show or hide a field, keeping its position in the full order.
    /// Return whether visibility changed. The last visible field cannot be hidden.
    pub fn set_column_visible(&mut self, field: FieldId, visible: bool) -> bool {
        if field.0 >= self.source.fields()
            || self.columns.contains(&field) == visible
            || (!visible && self.columns.len() == 1)
        {
            return false;
        }
        let layout: Vec<_> = self
            .column_layout()
            .map(|(id, shown)| (id, if id == field { visible } else { shown }))
            .collect();
        self.set_column_layout(layout);
        true
    }

    /// Move a display column to another valid position.
    ///
    /// Retain the focused field and start a fresh selection in the new display order.
    ///
    /// # Panics
    ///
    /// Panics on an invalid position.
    pub fn move_column(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        let focused = self.cursor().map(|cursor| self.cell(cursor));
        if from < to {
            self.columns[from..=to].rotate_left(1);
        } else {
            self.columns[to..=from].rotate_right(1);
        }
        let mut remaining = self.columns.iter().copied();
        for field in &mut self.column_order {
            if self.columns.contains(field) {
                *field = remaining.next().expect("one field per visible slot");
            }
        }
        self.focus(focused);
    }

    /// Step a valid column through ascending, descending and no sort.
    ///
    /// The column becomes the only sort column, or with `add` joins the others as the last
    /// one. Without sort columns, rows return to the source's order.
    ///
    /// When edits have left rows out of order, a sort column first sorts again as it is.
    pub fn sort_by_column(&mut self, column: usize, add: bool) {
        let field = self.field(column);
        let index = self.sort.iter().position(|key| key.field == field);
        let index = index.filter(|_| add || self.sort.len() == 1);
        if index.is_some() && self.stale && self.arrange() {
            return;
        }
        match index {
            Some(index) if self.sort[index].descending => {
                self.sort.remove(index);
            }
            Some(index) => self.sort[index].descending = true,
            None => {
                if !add {
                    self.sort.clear();
                }
                self.sort.push(SortKey {
                    field,
                    descending: false,
                });
            }
        }
        self.arrange();
    }

    /// Put rows in sort order and return whether any moved. A move keeps the focused cell and
    /// starts a fresh selection.
    fn arrange(&mut self) -> bool {
        let mut records: Vec<_> = (0..self.rows()).map(RecordId).collect();
        // Every sort is stable, so later ones keep earlier ones' order for equal values.
        for &SortKey { field, descending } in self.sort.iter().rev() {
            let text = |&record: &RecordId| Natural(self.value(CellId { record, field }));
            if descending {
                records.sort_by_cached_key(|record| std::cmp::Reverse(text(record)));
            } else {
                records.sort_by_cached_key(text);
            }
        }
        self.stale = false;
        let moved = (0..)
            .zip(&records)
            .any(|(row, &record)| self.order.record(row) != record);
        if moved {
            let focused = self.cursor().map(|cursor| self.cell(cursor));
            self.order = if self.sort.is_empty() {
                Order::default()
            } else {
                Order::from_records(records)
            };
            self.focus(focused);
        }
        moved
    }

    /// Select the current position of a cell, if any, as a fresh selection.
    fn focus(&mut self, cell: Option<CellId>) {
        if let Some(position) = cell.and_then(|cell| self.position(cell)) {
            self.select(position, Select::Replace);
        }
    }

    fn change(&mut self, command: &mut Command, cell: CellId, value: Rc<str>) {
        if self.editable(cell) && *value != *self.value(cell) {
            command.push((cell, self.edits.get(cell).cloned()));
            self.write(cell, value);
        }
    }

    fn write(&mut self, cell: CellId, value: Rc<str>) {
        self.edited(cell);
        let original = self.source.text(cell.record, cell.field);
        self.edits.set(cell, value, &original);
    }

    fn edited(&mut self, cell: CellId) {
        self.invalidate_sort(cell);
        if let Some(field) = self.source.edited(cell.record) {
            self.invalidate_sort(CellId { field, ..cell });
        }
    }

    fn invalidate_sort(&mut self, cell: CellId) {
        self.stale |= self.sort.iter().any(|key| key.field == cell.field);
    }
}

#[cfg(test)]
mod tests;
