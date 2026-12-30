//! Cell ranges, the cursor, and keyboard navigation in display order.

use super::{Position, RecordId, order::Order};

/// The number of display rows and columns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Size {
    pub rows: u32,
    pub columns: usize,
}

impl Size {
    pub(super) const fn is_empty(self) -> bool {
        self.rows == 0 || self.columns == 0
    }

    pub(super) fn clamp(self, position: Position) -> Position {
        Position {
            row: position.row.min(self.rows - 1),
            column: position.column.min(self.columns - 1),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Extent {
    Cells,
    Rows,
    Columns,
}

/// A cell rectangle or a span of whole rows or columns in display order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Range {
    first: Position,
    last: Position,
    extent: Extent,
}

impl Range {
    fn between(a: Position, b: Position, extent: Extent) -> Self {
        let mut first = Position {
            row: a.row.min(b.row),
            column: a.column.min(b.column),
        };
        let mut last = Position {
            row: a.row.max(b.row),
            column: a.column.max(b.column),
        };
        // Normalize the unused axis so identical whole-axis selections compare equal.
        match extent {
            Extent::Cells => {}
            Extent::Rows => (first.column, last.column) = (0, 0),
            Extent::Columns => (first.row, last.row) = (0, 0),
        }
        Self {
            first,
            last,
            extent,
        }
    }

    /// Whether a valid display position lies within the range.
    #[must_use]
    pub fn contains(self, position: Position) -> bool {
        (self.extent == Extent::Columns || (self.first.row..=self.last.row).contains(&position.row))
            && (self.extent == Extent::Rows
                || (self.first.column..=self.last.column).contains(&position.column))
    }

    /// Whether the range is one cell, and not a row or column that has no other cells.
    pub(super) fn is_cell(self) -> bool {
        self.extent == Extent::Cells && self.first == self.last
    }

    /// Whether the range has whole columns.
    pub(super) fn has_whole_columns(self) -> bool {
        self.extent == Extent::Columns
    }

    /// The range where its columns are now, by the new index of each, in as many parts as others have
    /// come between them. There is at least one.
    fn parts(self, places: &[usize]) -> Vec<Self> {
        if self.extent == Extent::Rows {
            return vec![self];
        }
        let columns = &places[self.first.column..=self.last.column];
        let parts = columns.chunk_by(|column, next| column + 1 == *next);
        let part = |columns: &[usize]| {
            let mut part = self;
            part.first.column = columns[0];
            part.last.column = columns[columns.len() - 1];
            part
        };
        parts.map(part).collect()
    }

    /// Return the first and last positions of the range in a non-empty grid.
    pub(super) fn bounds(self, size: Size) -> (Position, Position) {
        let mut last = self.last;
        match self.extent {
            Extent::Cells => {}
            Extent::Rows => last.column = size.columns - 1,
            Extent::Columns => last.row = size.rows - 1,
        }
        (self.first, last)
    }
}

/// How a selection gesture combines with the current selection.
#[derive(Clone, Copy, Debug)]
pub enum Select {
    /// Start a new selection.
    Replace,
    /// Keep other ranges and move the active edge.
    Extend,
    /// Preserve the active range and start another one.
    Add,
}

/// Keyboard navigation commands independent of the windowing system.
#[derive(Clone, Copy, Debug)]
pub enum Move {
    /// Move one row up.
    Up,
    /// Move one row down.
    Down,
    /// Move one column left.
    Left,
    /// Move one column right.
    Right,
    /// Move right, wrapping to the next row.
    Tab,
    /// Move left, wrapping to the previous row.
    BackTab,
    /// Move to the first column.
    Home,
    /// Move to the last column.
    End,
    /// Move to the first row in this column.
    Top,
    /// Move to the last row in this column.
    Bottom,
    /// Move to the first cell.
    First,
    /// Move to the last cell.
    Last,
    /// Move up by the number of visible rows.
    PageUp(u32),
    /// Move down by the number of visible rows.
    PageDown(u32),
}

/// The cursor and selected ranges of a non-empty grid.
#[derive(Clone, Debug)]
struct Focus {
    anchor: Position,
    cursor: Position,
    active: Range,
    extra: Vec<Range>,
}

/// Selection state, which has no cursor while the grid is empty.
#[derive(Clone, Debug, Default)]
pub(super) struct Selection {
    focus: Option<Focus>,
}

impl Selection {
    /// Place the cursor on the first cell, or nowhere in an empty grid.
    pub fn new(size: Size) -> Self {
        let mut selection = Self::default();
        selection.select(Position::default(), Select::Replace, size);
        selection
    }

    pub fn cursor(&self) -> Option<Position> {
        self.focus.as_ref().map(|focus| focus.cursor)
    }

    pub fn active_range(&self) -> Option<Range> {
        self.focus.as_ref().map(|focus| focus.active)
    }

    pub fn ranges(&self) -> impl Iterator<Item = Range> + '_ {
        self.focus
            .iter()
            .flat_map(|focus| std::iter::once(focus.active).chain(focus.extra.iter().copied()))
    }

    pub fn contains(&self, position: Position, size: Size) -> bool {
        position.row < size.rows
            && position.column < size.columns
            && self.focus.as_ref().is_some_and(|focus| {
                focus.active.contains(position)
                    || focus.extra.iter().any(|range| range.contains(position))
            })
    }

    /// Select a cell or extend the active range to it, keeping the active range's extent when
    /// extending.
    pub fn select(&mut self, position: Position, how: Select, size: Size) {
        let extent = match (&self.focus, how) {
            (Some(focus), Select::Extend) => focus.active.extent,
            _ => Extent::Cells,
        };
        self.select_with_extent(position, how, extent, size);
    }

    pub fn select_rows(&mut self, position: Position, how: Select, size: Size) {
        self.select_with_extent(position, how, Extent::Rows, size);
    }

    pub fn select_columns(&mut self, position: Position, how: Select, size: Size) {
        self.select_with_extent(position, how, Extent::Columns, size);
    }

    fn select_with_extent(&mut self, position: Position, how: Select, extent: Extent, size: Size) {
        if size.is_empty() {
            self.focus = None;
            return;
        }
        let cursor = size.clamp(position);
        let Some(focus) = &mut self.focus else {
            self.focus = Some(Focus {
                anchor: cursor,
                cursor,
                active: Range::between(cursor, cursor, extent),
                extra: Vec::new(),
            });
            return;
        };
        match how {
            Select::Replace => focus.extra.clear(),
            Select::Add => {
                if !focus.extra.contains(&focus.active) {
                    focus.extra.push(focus.active);
                }
            }
            Select::Extend => {}
        }
        if !matches!(how, Select::Extend) {
            focus.anchor = cursor;
        }
        focus.cursor = cursor;
        focus.active = Range::between(focus.anchor, cursor, extent);
    }

    /// Follow the columns to where others have come between them, which are not selected in ranges of
    /// cells and columns. `places` has the new index of each column, in the same order as before.
    pub fn move_columns(&mut self, places: &[usize]) {
        let Some(focus) = &mut self.focus else { return };
        for position in [&mut focus.anchor, &mut focus.cursor] {
            position.column = places[position.column];
        }
        let cursor = focus.cursor.column;
        let mut parts = focus.active.parts(places);
        // The active range is the part with the cursor.
        let here = |part: &Range| (part.first.column..=part.last.column).contains(&cursor);
        focus.active = parts.remove(parts.iter().position(here).unwrap_or(0));
        parts.extend(focus.extra.iter().flat_map(|range| range.parts(places)));
        focus.extra = parts;
    }

    /// Follow the rows to their new places. Selected rows that were next to each other still are.
    pub fn move_rows(&mut self, places: &[u32]) {
        let Some(focus) = &mut self.focus else { return };
        let place = |position: &mut Position| position.row = places[position.row as usize];
        place(&mut focus.anchor);
        place(&mut focus.cursor);
        for range in std::iter::once(&mut focus.active).chain(&mut focus.extra) {
            // Whole columns have no rows of their own.
            if range.extent != Extent::Columns {
                place(&mut range.first);
                place(&mut range.last);
            }
        }
    }

    /// Keep the selected cells through a change in the visible records. Newly revealed
    /// children can separate the two halves of a rectangle. Whole columns still span all rows.
    pub fn project(
        &mut self,
        old: &Order,
        new: &Order,
        visible: u32,
        parent: impl Fn(RecordId) -> RecordId,
    ) {
        let Some(focus) = &mut self.focus else { return };
        for at in [&mut focus.cursor, &mut focus.anchor] {
            let record = old.record(at.row);
            at.row = new.row(record);
            if at.row >= visible {
                at.row = new.row(parent(record));
            }
        }
        let mut parts = Vec::new();
        for range in std::iter::once(focus.active).chain(focus.extra.drain(..)) {
            if range.extent == Extent::Columns {
                parts.push(range);
                continue;
            }
            let mut rows: Vec<_> = (range.first.row..=range.last.row)
                .map(|r| new.row(old.record(r)))
                .filter(|&r| r < visible)
                .collect();
            if !rows.is_sorted() {
                rows.sort_unstable();
            }
            for block in rows.chunk_by(|a, b| a + 1 == *b) {
                let mut part = range;
                part.first.row = block[0];
                part.last.row = block[block.len() - 1];
                parts.push(part);
            }
        }
        if parts.is_empty() {
            focus.anchor = focus.cursor;
            focus.active = Range::between(focus.cursor, focus.cursor, focus.active.extent);
        } else {
            let active = parts.iter().position(|part| part.contains(focus.cursor));
            focus.active = parts.remove(active.unwrap_or_default());
            focus.extra = parts;
        }
    }

    /// Select every cell as one range from the first cell, leaving the cursor in place.
    pub fn select_all(&mut self, size: Size) {
        if let Some(focus) = &mut self.focus {
            focus.anchor = Position::default();
            let last = size.clamp(Position {
                row: u32::MAX,
                column: usize::MAX,
            });
            focus.active = Range::between(focus.anchor, last, Extent::Cells);
            focus.extra.clear();
        }
    }

    /// Move the cursor, clamping to the grid on every edge.
    pub fn navigate(&mut self, movement: Move, how: Select, size: Size) {
        if let Some(cursor) = self.cursor() {
            self.select(target(cursor, movement, size), how, size);
        }
    }
}

/// Where a movement from `cursor` lands in a non-empty grid of `size`, before clamping.
pub(super) fn target(cursor: Position, movement: Move, size: Size) -> Position {
    let Position {
        mut row,
        mut column,
    } = cursor;
    let last_row = size.rows.saturating_sub(1);
    let last_column = size.columns.saturating_sub(1);
    match movement {
        Move::Up => row = row.saturating_sub(1),
        Move::Down => row = row.saturating_add(1),
        Move::Tab if column == last_column && row < last_row => {
            row += 1;
            column = 0;
        }
        Move::Right | Move::Tab => column = column.saturating_add(1),
        Move::BackTab if column == 0 && row > 0 => {
            row -= 1;
            column = last_column;
        }
        Move::Left | Move::BackTab => column = column.saturating_sub(1),
        Move::Home => column = 0,
        Move::End => column = last_column,
        Move::Top => row = 0,
        Move::Bottom => row = last_row,
        Move::First => (row, column) = (0, 0),
        Move::Last => (row, column) = (last_row, last_column),
        Move::PageUp(page) => row = row.saturating_sub(page),
        Move::PageDown(page) => row = row.saturating_add(page),
    }
    Position { row, column }
}
