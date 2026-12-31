//! Display-independent grid state: records from a data source, their display order, pending
//! edits, and the selection.
//!
//! Records and fields have stable IDs from the [`Source`]. Display positions change when rows are
//! sorted or columns move, so anything that must follow a value, such as a pending edit or an
//! open editor, is keyed by [`CellId`] rather than by [`Position`].
//!
//! A grid selects either cell ranges, for editing, or whole rows by record identity, for views
//! that act on files. See [`Grid::with_row_selection`].

mod bulk;
mod edits;
mod order;
mod rows;
mod selection;
mod tree;

use std::{
    any::Any,
    borrow::Cow,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use crate::{
    lyrics,
    natural::{Natural, padded},
    reorder::To,
    tags::{SEPARATOR, Split},
    tr, tr_count,
};

pub use self::bulk::LetterCase;
pub use self::selection::{Move, Range, Select};
pub use self::tree::{Branch, MAX_ROWS};
use self::{
    edits::Edits,
    order::Order,
    rows::Rows,
    selection::{Selection, Size},
    tree::Tree,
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

/// The text of a cell that stays empty although its parent has a value. Nobody can type it.
pub const NO_VALUE: &str = "\0";

/// A list the user edited as individual values. As with `NO_VALUE`, its prefix cannot be
/// entered as text. Keeping the boundaries in the edit also keeps them through undo and redo.
const LIST: &str = "\0\0";

pub(crate) fn list(text: &str) -> Option<impl Iterator<Item = &str>> {
    Some(text.strip_prefix(LIST)?.split('\0'))
}

/// A list carries its field key between cells. A stored edit needs no key.
fn list_text(key: &str, values: &[String]) -> String {
    if values.is_empty() {
        String::new()
    } else {
        format!("{key}{LIST}{}", values.join("\0"))
    }
}

/// An edit that is no text, such as other pictures. The source has it under the number behind this,
/// and what the cell shows for it follows. Nobody can type this either.
const NUMBERED: &str = "\0n";

/// The number of such an edit, and what its cell shows.
pub(crate) fn numbered(text: &str) -> Option<(usize, &str)> {
    let (number, label) = text.strip_prefix(NUMBERED)?.split_once('\0')?;
    Some((number.parse().ok()?, label))
}

/// What a cell with a text shows of it.
fn plain(text: Cow<'_, str>) -> Cow<'_, str> {
    if text == NO_VALUE {
        return "".into();
    }
    let Some((_, label)) = numbered(&text) else {
        return text;
    };
    let start = text.len() - label.len();
    match text {
        Cow::Borrowed(text) => Cow::Borrowed(&text[start..]),
        Cow::Owned(text) => Cow::Owned(text[start..].to_owned()),
    }
}

/// Original record values shown by a [`Grid`].
///
/// Record IDs run from zero below [`records`](Self::records) and field IDs from zero below
/// [`fields`](Self::fields). Both counts stay fixed while a grid shows the source, except that
/// [`Grid::extend_source`] may add records at the end.
pub trait Source: Any {
    /// Return the number of records.
    fn records(&self) -> u32;

    /// Parents with children, in any order. Flat sources need no index or per-record lookup.
    /// Include the children in [`records`](Self::records), even when their parent is closed.
    fn branches(&self) -> &[Branch] {
        &[]
    }

    /// Whether this value comes from the parent and should be shown lighter.
    fn subdued(&self, _record: RecordId, _field: FieldId) -> bool {
        false
    }

    /// What a valid cell shows once it has no value of its own, if that is the value of the parent.
    fn inherited(&self, _record: RecordId, _field: FieldId) -> Option<Cow<'_, str>> {
        None
    }

    /// Whether a valid cell can stay empty although the parent has a value. Its text is [`NO_VALUE`]
    /// then.
    fn keeps_empty(&self, _record: RecordId, _field: FieldId) -> bool {
        false
    }

    /// Return the number of fields.
    fn fields(&self) -> usize;

    /// Return the display title of a valid field.
    fn title(&self, field: FieldId) -> Cow<'_, str>;

    /// What a valid field is made of, if its texts are computed from others. It is not one that can be
    /// edited then.
    fn formula(&self, _field: FieldId) -> Option<Cow<'_, str>> {
        None
    }

    /// Return the original text of a valid record field. A grid does not ask for that of a field
    /// which shows a [`part`](Self::part) of another one. A text that is split has its [`Split`]
    /// instead, as that is stored, if the field [has splits](Self::has_splits).
    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str>;

    /// What a valid field shows a part of, if it does not show all of its own text.
    fn part(&self, _field: FieldId) -> Option<Part> {
        None
    }

    /// Whether the texts of a valid field can be [split](Split), which no part of another one can.
    fn has_splits(&self, _field: FieldId) -> bool {
        false
    }

    /// What this cell has as individual values. With a source field, return them only if the
    /// cell takes a list from that field.
    fn list_values(&self, _cell: CellId, _text: &str, _from: Option<&str>) -> Option<Vec<String>> {
        None
    }

    /// Return whether the field is a tag, which clearing the visible tags of a row empties.
    fn tag_field(&self, _field: FieldId) -> bool {
        false
    }

    /// Whether this entire field is read-only, independent of which records are loaded.
    fn read_only_field(&self, _field: FieldId) -> bool {
        false
    }

    /// Explain an incompatible edit detectable without accessing the file. `edits` gives the pending
    /// value of any field of the record that has one, which `text` is for the cell.
    fn invalid_reason<'a>(
        &'a self,
        _cell: CellId,
        _text: &'a str,
        _edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<&'static str> {
        None
    }

    /// React to an edit of a record or its replay from the history.
    fn edited(&mut self, _record: RecordId) {}

    /// A valid record has no pending edits any more, and none can come back.
    fn settled(&mut self, _record: RecordId) {}

    /// Return whether a valid cell accepts edits.
    fn editable(&self, cell: CellId) -> bool {
        let _ = cell;
        true
    }

    /// A longer explanation of a valid cell's text, such as the full message behind a short
    /// reason, for a list to show when the pointer rests on the cell.
    fn detail(&self, _record: RecordId, _field: FieldId) -> Option<Cow<'_, str>> {
        None
    }

    /// What a list shows subdued in a valid cell without a text, such as the name of a file that has
    /// no title. It is not a value of the cell.
    fn stand_in(&self, _record: RecordId, _field: FieldId) -> Option<Cow<'_, str>> {
        None
    }

    /// What to know about the value of a valid cell, such as that it is not in the file. `edits`
    /// gives the pending value of any field of the record that has one. The cell gets a mark in its
    /// corner.
    fn remark<'a>(
        &'a self,
        _cell: CellId,
        _edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<Cow<'a, str>> {
        None
    }

    /// A mark for a valid record's row, such as that of the song a playlist is at.
    fn mark(&self, _record: RecordId) -> Option<Mark> {
        None
    }

    /// The place from zero that a valid record has however the rows are sorted, such as that of a
    /// song in a playlist. It is shown instead of the number of the row.
    fn place(&self, _record: RecordId) -> Option<u32> {
        None
    }

    /// The stable key of a valid field in saved column settings, independent of its title and
    /// position. A source gives every field a key or none. Without keys its column layout is
    /// not saved.
    fn field_key(&self, _field: FieldId) -> Option<Cow<'_, str>> {
        None
    }

    /// Whether a field may be shown, independently of the saved column layout.
    fn available(&self, _field: FieldId) -> bool {
        true
    }

    /// What the texts of a valid field are drawn as, if a list does not show the texts themselves.
    fn symbols(&self, _field: FieldId) -> Option<Symbols> {
        None
    }

    /// Whether the texts of a valid field can have many lines, of which a cell only shows the first.
    fn has_lines(&self, _field: FieldId) -> bool {
        false
    }

    /// Whether the texts of a valid field are decimal numbers with up to three decimals.
    fn decimal(&self, _field: FieldId) -> bool {
        false
    }

    /// The longest usual text of a valid field, if a column needs no more room than that at first.
    fn width_sample(&self, _field: FieldId) -> Option<&'static str> {
        None
    }

    /// Whether a valid field has a column until the user chooses otherwise.
    fn shown_by_default(&self, _field: FieldId) -> bool {
        true
    }
}

/// What a text is drawn as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Symbols {
    /// A heart for any text.
    Heart,
    /// The five stars of a [rating](crate::tags::half_stars).
    Stars,
    /// A link to an embedded picture.
    Picture,
}

/// How a field shows a part of a value, such as the month of a date.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    /// The field with the whole value. It keeps the edits of both, so that they have one pending
    /// value and one history. It is the field itself if that shows a part of its own value.
    pub whole: FieldId,
    /// Find the part in a whole value, or return `None` if that has no place for it.
    pub read: fn(&str) -> Option<&str>,
    /// Put another part into a whole value, or return why it cannot be there, as a sentence.
    pub write: fn(&str, &str) -> Result<String, &'static str>,
}

impl Part {
    /// The text of the part in a whole value, which is empty if that has no place for it.
    fn text<'a>(&self, whole: Cow<'a, str>) -> Cow<'a, str> {
        match whole {
            Cow::Borrowed(whole) => Cow::Borrowed((self.read)(whole).unwrap_or_default()),
            Cow::Owned(whole) => Cow::Owned((self.read)(&whole).unwrap_or_default().to_owned()),
        }
    }
}

/// What a mark says about its row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarkKind {
    /// It is the current one.
    Current,
    /// Something went wrong with it.
    Failed,
}

/// A mark that a row shows beside its number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Mark {
    /// What to show.
    pub kind: MarkKind,
    /// What it means, for assistive technologies.
    pub meaning: &'static str,
    /// Whether the whole row stands out as well, unless it is selected.
    pub highlighted: bool,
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
    /// Columns the layout requests, including those temporarily unavailable.
    requested: HashSet<FieldId>,
    order: Order,
    tree: Tree,
    /// The order without a sort: that of the source until the user moves rows.
    unsorted: Order,
    /// Sort fields by priority.
    sort: Vec<SortKey>,
    stale: bool,
    edits: Edits,
    /// The cell selection, which stays empty when rows are selected instead.
    selection: Selection,
    /// Whole-row selection by record identity, when the grid selects rows rather than cells.
    rows: Option<Rows>,
    selection_revision: u64,
    undo: Vec<Command>,
    redo: Vec<Command>,
    /// Cells whose edits became source values, to drop from the history before its next use.
    settled: HashSet<CellId>,
    /// Why a command left cells as they were, until [`refusals`](Self::refusals) returns it.
    refused: Refused,
}

/// What a command left as it was.
#[derive(Clone, Copy, Debug, Default)]
struct Refused {
    /// Why a part of a value could not be changed.
    part: Option<&'static str>,
    /// How many cells are split.
    splits: usize,
}

type Command = Vec<(CellId, Option<Rc<str>>)>;

fn displayed(
    source: &dyn Source,
    order: &[FieldId],
    requested: &mut HashSet<FieldId>,
) -> Vec<FieldId> {
    let available = order
        .iter()
        .copied()
        .filter(|&field| source.available(field));
    let mut visible: Vec<_> = available
        .clone()
        .filter(|f| requested.contains(f))
        .collect();
    if visible.is_empty() {
        visible.extend(available.take(1));
        if requested.is_empty() {
            requested.extend(&visible);
        }
    }
    visible
}

impl Grid {
    /// Show the top-level records in their original order, with a column for each field the
    /// source [shows by default](Source::shown_by_default).
    #[must_use]
    pub fn new(source: Box<dyn Source>) -> Self {
        let column_order: Vec<_> = (0..source.fields()).map(FieldId).collect();
        let mut requested: HashSet<_> = column_order
            .iter()
            .copied()
            .filter(|&field| source.shown_by_default(field))
            .collect();
        let columns = displayed(&*source, &column_order, &mut requested);
        let mut grid = Self {
            source,
            column_order,
            requested,
            columns,
            order: Order::default(),
            tree: Tree::default(),
            unsorted: Order::default(),
            sort: Vec::new(),
            stale: false,
            edits: Edits::default(),
            selection: Selection::default(),
            rows: None,
            selection_revision: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            settled: HashSet::new(),
            refused: Refused::default(),
        };
        grid.refresh_branches();
        grid.selection = Selection::new(grid.size());
        grid
    }

    /// Show a source whose rows are selected whole, as files are in a library.
    ///
    /// The selection is a set of records, so it follows them through sorting, column changes and
    /// [added records](Self::extend_source). Clicks and keyboard movement select the row at a
    /// position, whatever its column. The grid starts with the first row focused and nothing
    /// selected. Cell ranges stay empty, so commands working on them do nothing.
    #[must_use]
    pub fn with_row_selection(source: Box<dyn Source>) -> Self {
        let mut grid = Self::new(source);
        grid.selection = Selection::default();
        grid.rows = Some(Rows::new(grid.record_at(0)));
        grid
    }

    /// Return whether the grid selects whole rows by record rather than cells.
    #[must_use]
    pub const fn selects_rows(&self) -> bool {
        self.rows.is_some()
    }

    /// Return the number of display rows.
    #[must_use]
    pub fn rows(&self) -> u32 {
        self.source.records() - self.tree.hidden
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
        match &self.rows {
            Some(rows) => rows.cursor(&self.order),
            None => self.selection.cursor(),
        }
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

    /// Return whether a position is in any selected range, or in a selected row.
    #[must_use]
    pub fn is_selected(&self, position: Position) -> bool {
        match &self.rows {
            Some(rows) => {
                position.row < self.rows() && rows.contains(self.order.record(position.row))
            }
            None => self.selection.contains(position, self.size()),
        }
    }

    /// Return the selected records in display order. Cell selections have none.
    #[must_use]
    pub fn selected_records(&self) -> Vec<RecordId> {
        let Some(rows) = &self.rows else {
            return Vec::new();
        };
        let mut records: Vec<_> = rows.records().collect();
        records.sort_by_key(|&record| self.order.row(record));
        records
    }

    /// Whether a row selection has a record for which a `test` holds.
    pub fn selects(&self, test: impl FnMut(RecordId) -> bool) -> bool {
        let rows = self.rows.as_ref();
        rows.is_some_and(|rows| rows.records().any(test))
    }

    /// Return whether a valid row is selected from its first cell to the last.
    #[must_use]
    pub fn is_row_selected(&self, row: u32) -> bool {
        if self.selects_rows() {
            return self.is_selected(Position { row, column: 0 });
        }
        self.selected_ranges().any(|(first, last)| {
            (first.row..=last.row).contains(&row)
                && first.column == 0
                && last.column + 1 == self.columns()
        })
    }

    /// Return the number of selected rows. Cell selections have none.
    #[must_use]
    pub fn selected_count(&self) -> u32 {
        self.rows.as_ref().map_or(0, Rows::len)
    }

    /// Return the focused record of a row selection.
    #[must_use]
    pub fn cursor_record(&self) -> Option<RecordId> {
        self.rows.as_ref().and_then(Rows::cursor_record)
    }

    /// Select exactly the given records of a row selection, focusing `cursor` when given.
    ///
    /// Hidden records and those outside the source are ignored.
    pub fn select_records(
        &mut self,
        records: impl IntoIterator<Item = RecordId>,
        cursor: Option<RecordId>,
    ) {
        let total = self.source.records();
        let visible = self.rows();
        let shown = |record: &RecordId| record.0 < total && self.order.row(*record) < visible;
        if let Some(rows) = &mut self.rows {
            rows.set(records.into_iter().filter(shown), cursor.filter(shown));
            self.selection_revision = self.selection_revision.wrapping_add(1);
        }
    }

    /// Clear a row selection, keeping the focus.
    pub fn select_none(&mut self) {
        if let Some(rows) = &mut self.rows {
            rows.clear();
            self.selection_revision = self.selection_revision.wrapping_add(1);
        }
    }

    /// Move the focus of a row selection without changing which rows are selected.
    ///
    /// A cell selection moves its cursor and selects the cell instead.
    pub fn move_focus(&mut self, movement: Move) {
        let (size, cursor) = (self.size(), self.cursor());
        match (&mut self.rows, cursor) {
            // Only the focus moves, so the selection keeps its revision.
            (Some(rows), Some(cursor)) => {
                rows.focus(selection::target(cursor, movement, size), &self.order, size);
            }
            (Some(_), None) => {}
            (None, _) => {
                self.selection.navigate(movement, Select::Replace, size);
                self.selection_revision = self.selection_revision.wrapping_add(1);
            }
        }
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

    /// What a valid field is made of, if its texts are computed from others.
    #[must_use]
    pub fn formula(&self, field: FieldId) -> Option<Cow<'_, str>> {
        self.source.formula(field)
    }

    /// Return the record and field at a valid display position.
    #[must_use]
    pub fn cell(&self, position: Position) -> CellId {
        CellId {
            record: self.order.record(position.row),
            field: self.field(position.column),
        }
    }

    /// Return where a cell is displayed, or `None` when its column or record is hidden.
    #[must_use]
    pub fn position(&self, cell: CellId) -> Option<Position> {
        let column = self.columns.iter().position(|&field| field == cell.field)?;
        Some(Position {
            row: self.visible_row(cell.record)?,
            column,
        })
    }

    /// Return the record shown in a row, if the grid has that row.
    #[must_use]
    pub fn record_at(&self, row: u32) -> Option<RecordId> {
        (row < self.rows()).then(|| self.order.record(row))
    }

    /// Return the row that shows a valid record, or its parent's row when hidden.
    ///
    /// # Panics
    ///
    /// Panics if the record is outside the source.
    #[must_use]
    pub fn row_of(&self, record: RecordId) -> u32 {
        self.visible_row(record).unwrap_or_else(|| {
            self.order
                .row(self.parent(record).expect("record outside the source"))
        })
    }

    /// Return the mark of a valid row, if it has one.
    #[must_use]
    pub fn mark(&self, row: u32) -> Option<Mark> {
        self.source.mark(self.order.record(row))
    }

    /// The zero-based place of this record or its parent. Without a source place, count only
    /// the top-level rows in display order.
    #[must_use]
    pub fn place(&self, row: u32) -> u32 {
        let record = self.order.record(row);
        if !self.has_branches() {
            return self.source.place(record).unwrap_or(row);
        }
        let root = self.parent(record).unwrap_or(record);
        self.source
            .place(root)
            .unwrap_or_else(|| self.tree.place(self.order.row(root)))
    }

    fn active_sort(&self) -> impl DoubleEndedIterator<Item = &SortKey> + Clone {
        self.sort.iter().filter(|key| self.available(key.field))
    }

    /// Return how a valid display column is sorted, if it is.
    #[must_use]
    pub fn sort(&self, column: usize) -> Option<Sort> {
        let field = self.field(column);
        let keys = self.active_sort();
        let (index, key) = keys
            .clone()
            .enumerate()
            .find(|(_, key)| key.field == field)?;
        Some(Sort {
            descending: key.descending,
            rank: (keys.count() > 1).then_some(index + 1),
            stale: self.stale,
        })
    }

    /// Return whether a valid cell accepts edits. A part does if its whole does and has a place
    /// for it.
    #[must_use]
    pub fn editable(&self, cell: CellId) -> bool {
        match self.whole(cell) {
            Some((part, whole)) => {
                self.source.editable(whole) && (part.read)(&self.stored(whole)).is_some()
            }
            None => self.source.editable(cell),
        }
    }

    /// Explain why a valid cell does not accept edits, as a sentence, if that is because its whole
    /// has no place for it.
    #[must_use]
    pub fn no_place(&self, cell: CellId) -> Option<&'static str> {
        let (part, whole) = self.whole(cell)?;
        let value = self.stored(whole);
        let missing = self.source.editable(whole) && (part.read)(&value).is_none();
        missing.then(|| (part.write)(&value, "").err())?
    }

    /// The cell that a valid cell shows a part of.
    fn whole(&self, cell: CellId) -> Option<(Part, CellId)> {
        let part = self.source.part(cell.field)?;
        let field = part.whole;
        Some((part, CellId { field, ..cell }))
    }

    /// Whether a valid cell shows a part of one that a command covers too, and which shows this
    /// part. The command leaves it out then, as it changes along with its whole.
    fn within(&self, cell: CellId, covers: impl FnOnce(Position) -> bool) -> bool {
        let whole = self.whole(cell).filter(|(_, whole)| *whole != cell);
        whole.is_some_and(|(part, whole)| {
            self.position(whole).is_some_and(covers)
                && part.text(self.value(whole)) == self.value(cell)
        })
    }

    /// Display columns in the order in which a command changes them. A part goes into what the
    /// command makes of its whole.
    fn parts_last(&self, columns: std::ops::Range<usize>) -> Vec<usize> {
        let mut columns: Vec<_> = columns.collect();
        columns.sort_by_key(|&column| {
            let field = self.field(column);
            let part = self.source.part(field);
            part.is_some_and(|part| part.whole != field)
        });
        columns
    }

    /// Whether the source's fields have keys, so that the column layout can be saved.
    #[must_use]
    pub fn has_field_keys(&self) -> bool {
        self.source.fields() > 0 && self.source.field_key(FieldId(0)).is_some()
    }

    /// The stable key of a valid field in saved column settings, if the source has keys.
    #[must_use]
    pub fn field_key(&self, field: FieldId) -> Option<Cow<'_, str>> {
        self.source.field_key(field)
    }

    /// The number of fields of the source, shown or hidden.
    #[must_use]
    pub fn fields(&self) -> usize {
        self.source.fields()
    }

    /// Whether this field is read-only for all records.
    #[must_use]
    pub fn read_only_field(&self, field: FieldId) -> bool {
        self.source.read_only_field(field)
    }

    /// Explain an invalid pending value. Unedited source values are left alone. A changed part is
    /// as invalid as its whole.
    #[must_use]
    pub fn invalid_reason(&self, cell: CellId) -> Option<&'static str> {
        let cell = match self.whole(cell) {
            Some((_, whole)) if self.is_pending(cell) => whole,
            Some(_) => return None,
            None => cell,
        };
        let edits = |field| self.edit_of(CellId { field, ..cell });
        self.source.invalid_reason(cell, edits(cell.field)?, &edits)
    }

    /// The pending text of a cell, if it has one.
    fn edit_of(&self, cell: CellId) -> Option<&str> {
        self.edits.get(cell).map(AsRef::as_ref)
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
    /// records and fields. After changing parentage, call [`refresh_branches`](Self::refresh_branches).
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

    /// Change the marks of the source's records in place, if it has type `T`. A sort stays as it
    /// is, as marks decide no order.
    pub fn update_marks<T: Source>(&mut self, update: impl FnOnce(&mut T)) {
        let source: &mut dyn Any = self.source.as_mut();
        if let Some(source) = source.downcast_mut() {
            update(source);
        }
    }

    /// Change the source in place if it has type `T`, allowing it to gain records at the end.
    ///
    /// New top-level records appear below the existing rows. New children join their parent.
    /// A sort becomes stale, as after [`update_source`](Self::update_source).
    ///
    /// # Panics
    ///
    /// Panics if the closure removes records or changes the number of fields.
    pub fn extend_source<T: Source, R>(&mut self, update: impl FnOnce(&mut T) -> R) -> Option<R> {
        let (records, fields) = (self.source.records(), self.source.fields());
        let source: &mut dyn Any = self.source.as_mut();
        let result = update(source.downcast_mut()?);
        let added = self.source.records();
        assert!(
            added >= records && fields == self.source.fields(),
            "a source keeps its records and fields when it grows"
        );
        self.order.extend(records..added);
        self.unsorted.extend(records..added);
        self.refresh_branches();
        let first = self.record_at(0);
        if let Some(rows) = &mut self.rows {
            rows.grow(first);
        } else if records == 0 && added > 0 {
            self.selection = Selection::new(self.size());
        }
        self.stale = true;
        Some(result)
    }

    /// Pending changes by stable identity, independent of display order.
    pub fn changes(&self) -> impl Iterator<Item = (CellId, &str)> {
        self.edits.iter()
    }

    /// The [`changes`](Self::changes) that no column shows. A change of a whole value is seen if the
    /// columns of its parts show all of it.
    pub fn unseen_changes(&self) -> impl Iterator<Item = (CellId, &str)> {
        let shown: HashSet<_> = (0..self.columns())
            .map(|column| self.field(column))
            .collect();
        let mut parts = HashMap::<_, Vec<_>>::new();
        for field in (0..self.source.fields()).map(FieldId) {
            let whole = self.source.part(field).map(|part| part.whole);
            if let Some(whole) = whole.filter(|&whole| whole != field) {
                parts.entry(whole).or_default().push(field);
            }
        }
        self.changes()
            .filter(move |&(CellId { record, field }, edit)| {
                if self.visible_row(record).is_none() {
                    return true;
                }
                if shown.contains(&field) {
                    return false;
                }
                let parts = parts.get(&field).into_iter().flatten();
                let parts = parts.filter(|part| shown.contains(part));
                let mut seen = plain(self.source.text(record, field)).into_owned();
                let edit = &*plain(Cow::Borrowed(edit));
                for part in parts.filter_map(|&part| self.source.part(part)) {
                    let new = part.text(Cow::Borrowed(edit));
                    if part.text(Cow::Borrowed(&seen)) != new
                        && let Ok(whole) = (part.write)(&seen, &new)
                    {
                        seen = whole;
                    }
                }
                seen != edit
            })
    }

    /// Drop the pending edits for a record that was saved, or that is not going to be.
    ///
    /// A dropped edit is part of the source, so undoing or redoing it would no longer change the
    /// cell. Its steps leave the undo history, and commands left empty disappear.
    pub fn mark_saved(&mut self, record: RecordId) {
        for field in (0..self.source.fields()).map(FieldId) {
            let cell = CellId { record, field };
            if self.edits.swap(cell, None).is_some() {
                // Pruning here would scan the whole history once per saved file.
                self.settled.insert(cell);
            }
        }
        self.source.settled(record);
    }

    /// Return the number of pending edits.
    #[must_use]
    pub fn pending_edits(&self) -> usize {
        self.edits.len()
    }

    /// Return whether a cell has an edit that has not been saved. An edit of a whole value counts
    /// for a part that it changes.
    #[must_use]
    pub fn is_pending(&self, cell: CellId) -> bool {
        match self.whole(cell) {
            Some((part, whole)) => self.edits.get(whole).is_some_and(|edit| {
                let original = self.source.text(whole.record, whole.field);
                part.text(plain(Cow::Borrowed(edit))) != part.text(plain(original))
            }),
            None => self.edits.get(cell).is_some(),
        }
    }

    /// Select a cell or extend the active range to it.
    ///
    /// A row selection selects the row at the position instead. [`Select::Add`] toggles that row
    /// and [`Select::Extend`] selects the rows from the anchor to it.
    pub fn select(&mut self, position: Position, how: Select) {
        let size = self.size();
        match &mut self.rows {
            Some(rows) => rows.select(position, how, &self.order, size),
            None => self.selection.select(position, how, size),
        }
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Select the whole row at a position.
    pub fn select_row_at(&mut self, position: Position, how: Select) {
        if self.rows.is_some() {
            self.select(position, how);
            return;
        }
        self.selection.select_rows(position, how, self.size());
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Select the whole column at a position. A row selection has no columns to select.
    pub fn select_column_at(&mut self, position: Position, how: Select) {
        if self.rows.is_some() {
            return;
        }
        self.selection.select_columns(position, how, self.size());
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Select a whole display column, or if the active range is one of whole columns, all from where
    /// that began. A row selection has no columns to select.
    pub fn select_columns_to(&mut self, column: usize) {
        let Some(cursor) = self.cursor() else {
            return;
        };
        let columns = self.active_range().is_some_and(Range::has_whole_columns);
        let how = if columns {
            Select::Extend
        } else {
            Select::Replace
        };
        self.select_column_at(Position { column, ..cursor }, how);
    }

    /// Select every cell or row, leaving the cursor in place.
    pub fn select_all(&mut self) {
        let (size, records) = (self.size(), self.rows());
        match &mut self.rows {
            Some(rows) if self.tree.hidden > 0 => rows.select_visible(&self.order, records),
            Some(rows) => rows.select_all(records),
            None => self.selection.select_all(size),
        }
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Move the cursor, clamping to the grid on every edge.
    ///
    /// In a row selection, a movement within the row only changes the focused column, and the
    /// selection stays as it is.
    pub fn navigate(&mut self, movement: Move, how: Select) {
        let (size, cursor) = (self.size(), self.cursor());
        match (&mut self.rows, cursor) {
            (Some(rows), Some(cursor)) => {
                let target = size.clamp(selection::target(cursor, movement, size));
                if target.row == cursor.row {
                    rows.set_column(target.column);
                    return;
                }
                rows.select(target, how, &self.order, size);
            }
            (Some(_), None) => return,
            (None, _) => self.selection.navigate(movement, how, size),
        }
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }

    /// Return the current text of a valid display position.
    #[must_use]
    pub fn text(&self, position: Position) -> Cow<'_, str> {
        self.value(self.cell(position))
    }

    /// What to show in a valid cell instead of its text, if that is empty.
    #[must_use]
    pub fn stand_in(&self, cell: CellId) -> Option<Cow<'_, str>> {
        let empty = self.value(cell).is_empty();
        let of_source = || self.source.stand_in(cell.record, cell.field);
        empty.then(of_source).flatten()
    }

    /// The text of a valid display position, or [what stands in](Self::stand_in) for it.
    #[must_use]
    pub fn shown(&self, position: Position) -> Cow<'_, str> {
        let cell = self.cell(position);
        self.stand_in(cell).unwrap_or_else(|| self.preview(cell))
    }

    /// The current text of a valid cell, or only its first line if the field [has many
    /// lines](Self::has_lines).
    #[must_use]
    pub fn preview(&self, cell: CellId) -> Cow<'_, str> {
        let text = self.value(cell);
        if self.has_lines(cell.field) {
            lyrics::preview(&text).into()
        } else {
            text
        }
    }

    /// Whether the texts of a valid field can have many lines.
    #[must_use]
    pub fn has_lines(&self, field: FieldId) -> bool {
        self.source.has_lines(field)
    }

    /// Return the source's longer explanation of a valid cell's text, if it has one.
    #[must_use]
    pub fn detail(&self, cell: CellId) -> Option<Cow<'_, str>> {
        self.source.detail(cell.record, cell.field)
    }

    /// What the source has to say about the value of a valid cell.
    #[must_use]
    pub fn remark(&self, cell: CellId) -> Option<Cow<'_, str>> {
        let edits = |field| self.edit_of(CellId { field, ..cell });
        self.source.remark(cell, &edits)
    }

    /// Return the current text of a valid cell, including any pending edit.
    #[must_use]
    pub fn value(&self, cell: CellId) -> Cow<'_, str> {
        if let Some((part, whole)) = self.whole(cell) {
            return part.text(self.stored(whole));
        }
        let split = self.split(cell);
        let text = split.and_then(|split| Some(Split::new(&split)?.text()));
        let text = text.map_or_else(|| self.stored(cell), Cow::Owned);
        if let Some(values) = text.strip_prefix(LIST) {
            return values.replace('\0', SEPARATOR).into();
        }
        text
    }

    /// Whether the texts of a valid field can be divided into names.
    #[must_use]
    pub fn has_splits(&self, field: FieldId) -> bool {
        self.source.has_splits(field)
    }

    /// Whether this can be done to the text of a valid cell.
    #[must_use]
    pub fn can_split(&self, cell: CellId) -> bool {
        self.has_splits(cell.field) && self.editable(cell)
    }

    /// The split of the current text of a valid cell, as it is stored, if it has one.
    #[must_use]
    pub fn split(&self, cell: CellId) -> Option<Cow<'_, str>> {
        let stored = self
            .source
            .has_splits(cell.field)
            .then(|| self.stored(cell));
        stored.filter(|stored| Split::new(stored).is_some())
    }

    /// The current text of a valid cell as another one takes it, with its split.
    #[must_use]
    pub fn carried(&self, cell: CellId) -> Cow<'_, str> {
        self.split(cell).unwrap_or_else(|| self.value(cell))
    }

    /// The editable values of a list, including any boundaries set since the last save.
    fn current_list(&self, cell: CellId) -> Option<Vec<String>> {
        if self.whole(cell).is_some() || self.split(cell).is_some() {
            return None;
        }
        let text = self.stored(cell);
        let values = if let Some(items) = list(&text) {
            items.map(str::to_owned).collect()
        } else {
            self.source.list_values(cell, &text, None)?
        };
        let valid = |value: &String| !value.is_empty() && !value.contains('\0');
        (!values.is_empty() && values.iter().all(valid)).then_some(values)
    }

    /// Keep the field key with a list in transit. Two titles can go to Title, but two genres
    /// go there as a single text.
    fn carried_list(&self, cell: CellId, values: &[String]) -> String {
        let key = self.field_key(cell.field).unwrap_or_default();
        list_text(&key, values)
    }

    /// A separator can be part of a name in one cell and between names in another.
    fn copied(&self, cell: CellId) -> Cow<'_, str> {
        let text = self.carried(cell);
        if text.contains(SEPARATOR)
            && let Some(values) = self.current_list(cell)
        {
            return self.carried_list(cell, &values).into();
        }
        text
    }

    /// What a valid cell shows once this text is entered in it, or `None` if it does not take that.
    /// It can be more than the text, as with a year for a date of which the month is known.
    #[must_use]
    pub fn entered(&self, cell: CellId, text: &str) -> Option<String> {
        let Some((part, whole)) = self.whole(cell) else {
            return self.split(cell).is_none().then(|| text.to_owned());
        };
        let value = (part.write)(&self.stored(whole), text).ok()?;
        Some(part.text(value.into()).into_owned())
    }

    /// Whether a valid cell has no value, not even one that its column does not show.
    #[must_use]
    pub fn is_blank(&self, cell: CellId) -> bool {
        let whole = self.whole(cell).map_or(cell, |(_, whole)| whole);
        self.stored(whole).is_empty()
    }

    /// The current value of a valid cell that is no part of another one, with what its column
    /// does not show.
    fn stored(&self, cell: CellId) -> Cow<'_, str> {
        match self.edits.get(cell) {
            Some(value) if value.is_empty() => self.without_value(cell),
            Some(value) => plain(Cow::Borrowed(value)),
            None => plain(self.without_edit(cell)),
        }
    }

    /// What a valid cell that is no part of another one shows if it has no value of its own.
    fn without_value(&self, cell: CellId) -> Cow<'_, str> {
        let of_parent = self.source.inherited(cell.record, cell.field);
        of_parent.map_or(Cow::Borrowed(""), |text| {
            self.of_parent(cell).unwrap_or(text)
        })
    }

    /// What a valid cell that is no part of another one has as long as nobody edits it.
    fn without_edit(&self, cell: CellId) -> Cow<'_, str> {
        let subdued = self.source.subdued(cell.record, cell.field);
        let of_parent = subdued.then(|| self.of_parent(cell)).flatten();
        // Some values are never those of the parent, such as a rating.
        let follows = |_: &_| self.source.inherited(cell.record, cell.field).is_some();
        let text = || self.source.text(cell.record, cell.field);
        of_parent.filter(follows).unwrap_or_else(text)
    }

    /// Whether a valid cell is empty although it would have the value of the parent.
    #[must_use]
    pub fn is_kept_empty(&self, cell: CellId) -> bool {
        match self.edits.get(cell) {
            Some(edit) => **edit == *NO_VALUE,
            None => self.source.text(cell.record, cell.field) == NO_VALUE,
        }
    }

    /// Whether a valid cell shows a value and can have none at all, not even that of the parent.
    #[must_use]
    pub fn can_keep_empty(&self, cell: CellId) -> bool {
        let whole = self.whole(cell).map_or(cell, |(_, whole)| whole);
        self.editable(whole)
            && self.source.keeps_empty(whole.record, whole.field)
            && !self.stored(whole).is_empty()
    }

    /// Run a command and also return why it left out cells that accept edits, as a sentence. With
    /// several parts of values among them, it is the reason of the last one.
    pub fn refusals<R>(
        &mut self,
        command: impl FnOnce(&mut Self) -> R,
    ) -> (R, Option<Cow<'static, str>>) {
        self.refused = Refused::default();
        let result = command(self);
        let Refused { part, splits } = std::mem::take(&mut self.refused);
        let reason = match splits {
            0 => part.map(Cow::Borrowed),
            1 => Some(
                tr!(
                    // Translators: A split cell has text divided into names and the text between them.
                    "A split cell was skipped"
                )
                .into(),
            ),
            _ => Some(
                tr_count!(
                    // Translators: A split cell has text divided into names and the text between them.
                    "{splits} split cell was skipped",
                    "{splits} split cells were skipped",
                    splits
                )
                .into(),
            ),
        };
        (result, reason)
    }

    /// Replace the text of a valid cell, returning whether the cell accepted the edit.
    pub fn edit(&mut self, cell: CellId, value: &str) -> bool {
        if !self.editable(cell) {
            return false;
        }
        let mut command = Command::new();
        let accepted = self.change(&mut command, cell, Rc::from(value));
        self.record(command);
        accepted
    }

    /// Replace the texts of valid cells, also of those that are split, and return the number
    /// changed. A text can be a [`Split`] as it is stored.
    pub fn resplit(&mut self, texts: impl IntoIterator<Item = (CellId, String)>) -> usize {
        let mut command = Command::new();
        for (cell, text) in texts {
            if self.editable(cell) {
                self.put(&mut command, cell, text.into());
            }
        }
        self.record(command)
    }

    /// The list that the user entered, even if it looks exactly like the previous text.
    pub(crate) fn values_edit(&self, cell: CellId) -> Option<Vec<String>> {
        let stored = self.stored(cell);
        Some(list(&stored)?.map(str::to_owned).collect())
    }

    /// Apply checked lists in one undo step. None restores the original value.
    pub(crate) fn set_lists(&mut self, edits: Vec<(CellId, Option<Vec<String>>)>) -> usize {
        let mut command = Command::new();
        for (cell, values) in edits {
            let text = match values {
                None => self.without_edit(cell).into_owned(),
                Some(values) => list_text("", &values),
            };
            self.put(&mut command, cell, text.into());
        }
        self.record(command)
    }

    /// The number under which the source has the pending edit of a valid cell, if that is no text.
    pub(crate) fn numbered_edit(&self, cell: CellId) -> Option<usize> {
        Some(numbered(self.edits.get(cell)?)?.0)
    }

    /// Give valid cells edits that the source has under these numbers, with what each cell shows
    /// for it, in one undo step. `None` restores the original value. Whether the cells are
    /// [editable](Self::editable) does not matter, as that is about texts.
    pub(crate) fn set_numbered(
        &mut self,
        edits: impl IntoIterator<Item = (CellId, Option<(usize, String)>)>,
    ) -> usize {
        let mut command = Command::new();
        for (cell, edit) in edits {
            let before = self.edits.get(cell).cloned();
            let value = match edit {
                None if before.is_none() => continue,
                None => self.without_edit(cell).into(),
                Some((number, label)) => format!("{NUMBERED}{number}\0{label}").into(),
            };
            command.push((cell, before));
            self.write(cell, value);
        }
        self.record(command)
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
        for column in self.parts_last(first.column..last.column + 1) {
            let source = self.cell(Position {
                row: first.row,
                column,
            });
            if !self.editable(source) {
                continue;
            }
            let value: Rc<str> = self.copied(source).into();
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

    /// The text that a valid field's column is as wide as at first, if its texts are all short.
    #[must_use]
    pub fn width_sample(&self, field: FieldId) -> Option<&'static str> {
        self.source.width_sample(field)
    }

    /// Whether a column is offered in this view.
    #[must_use]
    pub fn available(&self, field: FieldId) -> bool {
        self.source.available(field)
    }

    /// What the texts of a field are drawn as, if they are not shown themselves.
    ///
    /// # Panics
    ///
    /// Panics if the source does not have the field.
    #[must_use]
    pub fn symbols(&self, field: FieldId) -> Option<Symbols> {
        self.source.symbols(field)
    }

    /// All fields in layout order with their requested visibility.
    pub fn column_layout(&self) -> impl Iterator<Item = (FieldId, bool)> + '_ {
        self.column_order
            .iter()
            .map(|&field| (field, self.requested.contains(&field)))
    }

    /// All fields in the order of a layout. An omitted field that shows a part of another one
    /// follows that. The others are appended in source order. With `others`, the source's default
    /// decides whether omitted ones are shown, and else they are hidden.
    #[must_use]
    pub fn complete_layout(
        &self,
        layout: impl IntoIterator<Item = (FieldId, bool)>,
        others: bool,
    ) -> Vec<(FieldId, bool)> {
        let mut order: Vec<(FieldId, bool)> = Vec::new();
        let place = |order: &[(FieldId, bool)], field| order.iter().position(|(f, _)| *f == field);
        for (field, shown) in layout {
            if field.0 < self.source.fields() && place(&order, field).is_none() {
                order.push((field, shown));
            }
        }
        for field in (0..self.source.fields()).map(FieldId) {
            if place(&order, field).is_none() {
                let whole = self.source.part(field).map(|part| part.whole);
                let after = whole.and_then(|whole| place(&order, whole));
                // Parts of the same whole follow it in the source's order.
                let before = |&&(other, _): &&(FieldId, bool)| {
                    other < field && self.source.part(other).map(|part| part.whole) == whole
                };
                let place = after.map_or(order.len(), |after| {
                    after + 1 + order[after + 1..].iter().take_while(before).count()
                });
                order.insert(
                    place,
                    (field, others && self.source.shown_by_default(field)),
                );
            }
        }
        order
    }

    /// Apply a layout and start a fresh selection at the focused cell or its neighbour.
    /// It is [completed](Self::complete_layout) with the source's defaults.
    pub fn set_column_layout(&mut self, layout: impl IntoIterator<Item = (FieldId, bool)>) {
        self.arrange_columns(layout, self.focused_field());
    }

    /// Apply a layout to a grid that is not in use yet, so that the focus is on its first column.
    pub fn start_with_layout(&mut self, layout: impl IntoIterator<Item = (FieldId, bool)>) {
        self.arrange_columns(layout, None);
    }

    fn focused_field(&self) -> Option<FieldId> {
        self.cursor().map(|cursor| self.field(cursor.column))
    }

    /// Order the columns by a layout, and complete it as [`Self::set_column_layout`] says.
    fn arrange_columns(
        &mut self,
        layout: impl IntoIterator<Item = (FieldId, bool)>,
        focused: Option<FieldId>,
    ) {
        let order = self.complete_layout(layout, true);
        let shown = order.iter().filter(|(_, shown)| *shown);
        self.requested = shown.map(|(field, _)| *field).collect();
        let order: Vec<_> = order.into_iter().map(|(field, _)| field).collect();
        self.columns = displayed(&*self.source, &order, &mut self.requested);
        self.column_order = order;
        self.focus_column(focused);
    }

    /// Keep the focus on the same field or its nearest visible neighbor. Only a cell selection
    /// starts again.
    fn focus_column(&mut self, focused: Option<FieldId>) {
        let Some(cursor) = self.cursor() else {
            // An empty row selection still remembers a column, which may be gone.
            if let Some(rows) = &mut self.rows {
                rows.set_column(0);
            }
            return;
        };
        let last = self.columns.len().saturating_sub(1);
        let column = focused
            .and_then(|field| self.columns.iter().position(|&id| id == field))
            .unwrap_or(cursor.column.min(last));
        if let Some(rows) = &mut self.rows {
            rows.set_column(column);
        } else {
            self.select(Position { column, ..cursor }, Select::Replace);
        }
    }

    /// Change which fields the source has, if it has type `T`.
    ///
    /// The closure returns where each previous field is now, or `None` for a field that is gone,
    /// and so does this function. Columns, the sort, pending edits and their undo steps follow their fields, and
    /// those of a removed field are dropped. New fields go after the others in the column
    /// order, shown or hidden as the source's default. Original values may change, so a sort
    /// becomes stale. A cell selection starts afresh at the focused cell.
    ///
    /// # Panics
    ///
    /// Panics if the closure changes the number of records, or its mapping does not cover the
    /// previous fields or names a field the source lacks.
    pub fn reshape_source<T: Source>(
        &mut self,
        update: impl FnOnce(&mut T) -> Vec<Option<FieldId>>,
    ) -> Option<Vec<Option<FieldId>>> {
        let active: Vec<_> = self.active_sort().map(|key| key.field).collect();
        let (records, fields) = (self.source.records(), self.source.fields());
        let focused = self.focused_field();
        let source: &mut dyn Any = self.source.as_mut();
        let mapping = update(source.downcast_mut()?);
        let now = self.source.fields();
        assert!(
            records == self.source.records()
                && mapping.len() == fields
                && mapping.iter().flatten().all(|field| field.0 < now),
            "a reshaped source keeps its records and maps its previous fields"
        );
        let moved = |cell: CellId| {
            let field = mapping[cell.field.0]?;
            Some(CellId { field, ..cell })
        };
        self.edits.retain_map(moved);
        self.settled = self.settled.iter().copied().filter_map(moved).collect();
        let remap = |field: &mut FieldId| {
            let Some(next) = mapping[field.0] else {
                return false;
            };
            *field = next;
            true
        };
        bulk::retain_history(&mut self.undo, &mut self.redo, |cell| {
            remap(&mut cell.field)
        });
        self.sort.retain_mut(|key| remap(&mut key.field));
        let layout: Vec<_> = self
            .column_layout()
            .filter_map(|(field, shown)| Some((mapping[field.0]?, shown)))
            .collect();
        self.arrange_columns(layout, focused.and_then(|field| mapping[field.0]));
        self.stale = true;
        if self
            .active_sort()
            .map(|key| key.field)
            .ne(active.into_iter().filter_map(|f| mapping[f.0]))
        {
            self.arrange();
        }
        Some(mapping)
    }

    /// Show or hide a field, keeping its position in the full order.
    /// Return whether visibility changed. The last visible field cannot be hidden. A cell selection
    /// stays as it is when a column is added, and starts afresh when one is gone.
    pub fn set_column_visible(&mut self, field: FieldId, visible: bool) -> bool {
        if field.0 >= self.source.fields()
            || !self.available(field)
            || self.columns.contains(&field) == visible
            || (!visible && self.columns.len() == 1)
        {
            return false;
        }
        let layout: Vec<_> = self
            .column_layout()
            .map(|(id, shown)| {
                (
                    id,
                    if id == field {
                        visible
                    } else {
                        shown || self.columns.contains(&id)
                    },
                )
            })
            .collect();
        let before = (self.columns.clone(), self.selection.clone());
        self.set_column_layout(layout);
        let (columns, mut selection) = before;
        let place = |field: &FieldId| self.columns.iter().position(|other| other == field);
        let places: Option<Vec<_>> = columns.iter().map(place).collect();
        if let Some(places) = places {
            selection.move_columns(&places);
            self.selection = selection;
        }
        true
    }

    /// Move a display column to another valid position.
    ///
    /// Retain the focused field. A cell selection starts afresh in the new display order; a row
    /// selection keeps its rows.
    ///
    /// # Panics
    ///
    /// Panics on an invalid position.
    pub fn move_column(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        let focused = self.focused_field();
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
        self.focus_column(focused);
    }

    /// Step a valid column through ascending, descending and no sort.
    ///
    /// The column becomes the only sort column, or with `add` joins the others as the last
    /// one. Without sort columns, rows return to the order that they had before.
    ///
    /// When edits have left rows out of order, a sort column first sorts again as it is.
    pub fn sort_by_column(&mut self, column: usize, add: bool) {
        let field = self.field(column);
        let index = self.sort.iter().position(|key| key.field == field);
        let index = index.filter(|_| add || self.active_sort().count() == 1);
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

    /// The sort fields in priority order, each with whether it is descending.
    #[must_use]
    pub fn sorting(&self) -> Vec<(FieldId, bool)> {
        self.sort
            .iter()
            .map(|key| (key.field, key.descending))
            .collect()
    }

    /// Sort by these fields in priority order, as another grid on the same kind of source was.
    /// Fields the source does not have are ignored.
    pub fn set_sorting(&mut self, keys: impl IntoIterator<Item = (FieldId, bool)>) {
        let fields = self.source.fields();
        self.sort = keys
            .into_iter()
            .filter(|(field, _)| field.0 < fields)
            .map(|(field, descending)| SortKey { field, descending })
            .collect();
        self.arrange();
    }

    /// Move the rows with a selected cell. The order that is shown becomes the one that the grid has
    /// without a sort, and the sort ends. Return whether anything moved.
    ///
    /// Whole rows stay, as the order of a list is up to its source.
    pub fn move_rows(&mut self, to: To) -> bool {
        if self.selects_rows() {
            return false;
        }
        if self.has_branches() {
            return self.move_branches(to);
        }
        let mut moves = vec![false; self.rows() as usize];
        for row in self.touched_rows() {
            moves[row as usize] = true;
        }
        let Some(order) = to.order(&moves) else {
            return false;
        };
        let records: Vec<_> = (0..self.rows()).map(|row| self.order.record(row)).collect();
        let mut places = vec![0; records.len()];
        for (place, &row) in (0..).zip(&order) {
            places[row] = place;
        }
        self.order = Order::from_records(order.into_iter().map(|row| records[row]).collect());
        self.unsorted = self.order.clone();
        self.sort.clear();
        self.stale = false;
        self.selection.move_rows(&places);
        self.selection_revision = self.selection_revision.wrapping_add(1);
        true
    }

    /// Give the rows another order without a sort, which names each record once. The rows show it at
    /// once unless they are sorted.
    pub fn rearrange(&mut self, records: Vec<RecordId>) {
        self.unsorted = Order::from_records(records);
        if self.active_sort().next().is_none() {
            self.arrange();
        }
    }

    /// Put rows back in sort order after their values changed.
    pub fn resort(&mut self) {
        if self.stale {
            self.arrange();
        }
    }

    /// Put rows in sort order and return whether any moved. A move keeps the focused cell and
    /// starts a fresh selection.
    fn arrange(&mut self) -> bool {
        let mut records = self.roots(&self.unsorted);
        // Every sort is stable, so later ones keep earlier ones' order for equal values.
        for &SortKey { field, descending } in self.active_sort().rev() {
            let decimal = self.source.decimal(field);
            let text = |&record: &RecordId| {
                let value = self.value(CellId { record, field });
                Natural(if decimal { padded(value) } else { value })
            };
            if descending {
                records.sort_by_cached_key(|record| std::cmp::Reverse(text(record)));
            } else {
                records.sort_by_cached_key(text);
            }
        }
        let records = self.tree.project(records, self.source.branches());
        self.stale = false;
        let moved = (0..)
            .zip(&records)
            .any(|(row, &record)| self.order.record(row) != record);
        if moved {
            let focused = self.cursor().map(|cursor| self.cell(cursor));
            self.order = if !self.has_branches() && self.active_sort().next().is_none() {
                self.unsorted.clone()
            } else {
                Order::from_records(records)
            };
            // A row selection holds records, so it is already where they moved.
            if self.rows.is_none()
                && let Some(position) = focused.and_then(|cell| self.position(cell))
            {
                self.select(position, Select::Replace);
            }
        }
        moved
    }

    /// Edit a cell as a step of a command, if it accepts that and the text is another one. A
    /// changed part edits its whole, which a command can do more than once. Returns `false` if
    /// the part cannot have the text.
    ///
    /// A split cell only takes another split, so that no command loses what the user has said about
    /// its text. Only [`clear`](Self::clear) does.
    fn change(&mut self, command: &mut Command, cell: CellId, value: Rc<str>) -> bool {
        if !self.editable(cell) {
            return true;
        }
        let value = if let Some((from, values)) = value.split_once(LIST) {
            let listed = &value[from.len()..];
            let current = self.edits.get(cell);
            if current.is_some_and(|edit| **edit == *listed) {
                return true;
            }
            let items: Vec<_> = values.split('\0').collect();
            let text = items.join(SEPARATOR);
            let read = self.source.list_values(cell, &text, Some(from));
            // Even a file with room for one value can have a list from Split Cell until saved.
            let pending = current.is_some_and(|edit| edit.starts_with(LIST))
                && self.field_key(cell.field).as_deref() == Some(from);
            if self.split(cell).is_none() && (read.is_some() || pending) {
                // Plain text can also restore the original list, undoing a change of boundaries.
                let plain = read.map_or(items.len() == 1, |read| read == items);
                let new = if plain { text.into() } else { listed.into() };
                self.put(command, cell, new);
                return true;
            }
            text.into()
        } else {
            value
        };
        let value = match Split::new(&value) {
            Some(split) if !self.source.has_splits(cell.field) => split.text().into(),
            _ => value,
        };
        if *value == *self.value(cell) {
            return true;
        }
        if self.split(cell).is_some() && Split::new(&value).is_none() {
            self.refused.splits += 1;
            return false;
        }
        self.enter(command, cell, value)
    }

    /// Take the text of a cell away, also that of a split one, as a step of a command.
    fn clear(&mut self, command: &mut Command, cell: CellId) {
        let whole = self.whole(cell).map_or(cell, |(_, whole)| whole);
        let has_value = !self.value(cell).is_empty() || self.is_kept_empty(whole);
        if self.editable(cell) && has_value {
            self.enter(command, cell, "".into());
        }
    }

    /// Edit an editable cell, or the whole of which it has a part.
    fn enter(&mut self, command: &mut Command, cell: CellId, value: Rc<str>) -> bool {
        let (cell, value) = match self.whole(cell) {
            Some((part, whole)) => match (part.write)(&self.stored(whole), &value) {
                Ok(value) => (whole, value.into()),
                Err(reason) => {
                    self.refused.part = Some(reason);
                    return false;
                }
            },
            None => (cell, value),
        };
        self.put(command, cell, value);
        true
    }

    /// Edit the whole value of a cell as a step of a command, if it is another one.
    fn put(&mut self, command: &mut Command, cell: CellId, value: Rc<str>) {
        let follows = value.is_empty() && self.edits.get(cell).is_none();
        if follows && self.source.subdued(cell.record, cell.field) {
            // It has no value of its own to take away.
            return;
        }
        let same = *value == *self.stored(cell) && !(value.is_empty() && self.is_kept_empty(cell));
        if !same {
            command.push((cell, self.edits.get(cell).cloned()));
            self.write(cell, value);
        }
    }

    fn write(&mut self, cell: CellId, value: Rc<str>) {
        self.edited(cell);
        let follows = value.is_empty() && self.source.subdued(cell.record, cell.field);
        let original: Rc<str> = if follows {
            // It has no value of its own, as before.
            "".into()
        } else {
            self.without_edit(cell).into()
        };
        self.edits.set(cell, value, &original);
    }

    fn edited(&mut self, cell: CellId) {
        let sorted = self.active_sort().any(|key| {
            let part = self.source.part(key.field);
            key.field == cell.field || part.is_some_and(|part| part.whole == cell.field)
        });
        self.stale |= sorted;
        self.source.edited(cell.record);
    }
}

#[cfg(test)]
mod tests;
