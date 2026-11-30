//! Cell selection, navigation, and the synthetic data source.

use std::{borrow::Cow, collections::HashMap, rc::Rc};

/// Field names in their initial display order.
pub const FIELDS: [&str; 15] = [
    "File name",
    "Title",
    "Artist",
    "Album",
    "Album artist",
    "Track",
    "Disc",
    "Year",
    "Genre",
    "Composer",
    "Comment",
    "Format",
    "Duration",
    "Bitrate",
    "Folder",
];

/// A zero-based location in display order.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub struct Cell {
    /// Display row.
    pub row: u32,
    /// Display column.
    pub column: usize,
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
    first: Cell,
    last: Cell,
    extent: Extent,
}

impl Range {
    fn between(a: Cell, b: Cell, extent: Extent) -> Self {
        let mut first = Cell {
            row: a.row.min(b.row),
            column: a.column.min(b.column),
        };
        let mut last = Cell {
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

    /// Whether a valid grid cell lies within the selection.
    #[must_use]
    pub fn contains(self, cell: Cell) -> bool {
        (self.extent == Extent::Columns || (self.first.row..=self.last.row).contains(&cell.row))
            && (self.extent == Extent::Rows
                || (self.first.column..=self.last.column).contains(&cell.column))
    }

    fn bounds(self, rows: u32) -> (Cell, Cell) {
        let mut last = self.last;
        match self.extent {
            Extent::Cells => {}
            Extent::Rows => last.column = FIELDS.len() - 1,
            Extent::Columns => last.row = rows - 1,
        }
        (self.first, last)
    }
}

/// How a selection gesture combines with the current selection.
#[derive(Clone, Copy)]
pub enum Select {
    /// Start a new selection.
    Replace,
    /// Keep other ranges and move the active edge.
    Extend,
    /// Preserve the active range and start another one.
    Add,
}

/// Keyboard navigation commands independent of the windowing system.
#[derive(Clone, Copy)]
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

/// The view's selection and ordering, with lazily generated data and sparse edits.
pub struct Grid {
    rows: u32,
    row_order: Option<Vec<u32>>,
    columns: [usize; FIELDS.len()],
    sort: Option<(usize, bool)>,
    edits: HashMap<Cell, Rc<str>>,
    anchor: Cell,
    cursor: Cell,
    active: Range,
    extra: Vec<Range>,
}

impl Grid {
    /// Construct a grid with at least one row.
    #[must_use]
    pub fn new(rows: u32) -> Self {
        Self {
            rows: rows.max(1),
            row_order: None,
            columns: std::array::from_fn(|i| i),
            sort: None,
            edits: HashMap::new(),
            anchor: Cell::default(),
            cursor: Cell::default(),
            active: Range::between(Cell::default(), Cell::default(), Extent::Cells),
            extra: Vec::new(),
        }
    }

    /// Return the number of data rows.
    #[must_use]
    pub fn rows(&self) -> u32 {
        self.rows
    }

    /// Return the focused cell.
    #[must_use]
    pub fn cursor(&self) -> Cell {
        self.cursor
    }

    /// Return the currently actionable range.
    #[must_use]
    pub fn active_range(&self) -> Range {
        self.active
    }

    /// Return whether a cell is in any selected range.
    #[must_use]
    pub fn is_selected(&self, cell: Cell) -> bool {
        cell.row < self.rows
            && cell.column < FIELDS.len()
            && (self.active.contains(cell) || self.extra.iter().any(|range| range.contains(cell)))
    }

    /// Return the field index of a valid display column.
    #[must_use]
    pub fn field(&self, column: usize) -> usize {
        self.columns[column]
    }

    /// Return the displayed sort column and whether it is descending.
    ///
    /// # Panics
    ///
    /// Panics if the sorted field is missing from the column order.
    #[must_use]
    pub fn sort_order(&self) -> Option<(usize, bool)> {
        self.sort.map(|(field, descending)| {
            let column = self
                .columns
                .iter()
                .position(|&id| id == field)
                .expect("column order contains every field");
            (column, descending)
        })
    }

    /// Select a cell or extend the active range to it.
    pub fn select(&mut self, cell: Cell, how: Select) {
        let extent = if matches!(how, Select::Extend) {
            self.active.extent
        } else {
            Extent::Cells
        };
        self.select_with_extent(cell, how, extent);
    }

    fn select_with_extent(&mut self, cell: Cell, how: Select, extent: Extent) {
        let cell = Cell {
            row: cell.row.min(self.rows - 1),
            column: cell.column.min(FIELDS.len() - 1),
        };
        match how {
            Select::Replace => self.extra.clear(),
            Select::Add => {
                if !self.extra.contains(&self.active) {
                    self.extra.push(self.active);
                }
            }
            Select::Extend => {}
        }
        if !matches!(how, Select::Extend) {
            self.anchor = cell;
        }
        self.cursor = cell;
        self.active = Range::between(self.anchor, cell, extent);
    }

    /// Select the whole row at a cell.
    pub fn select_row_at(&mut self, cell: Cell, how: Select) {
        self.select_with_extent(cell, how, Extent::Rows);
    }

    /// Select the whole column at a cell.
    pub fn select_column_at(&mut self, cell: Cell, how: Select) {
        self.select_with_extent(cell, how, Extent::Columns);
    }

    /// Move the cursor, clamping to the grid on every edge.
    pub fn navigate(&mut self, movement: Move, how: Select) {
        let Cell {
            mut row,
            mut column,
        } = self.cursor;
        let last = FIELDS.len() - 1;
        match movement {
            Move::Up => row = row.saturating_sub(1),
            Move::Down => row += 1,
            Move::Tab if column == last && row < self.rows - 1 => {
                row += 1;
                column = 0;
            }
            Move::Right | Move::Tab => column += 1,
            Move::BackTab if column == 0 && row > 0 => {
                row -= 1;
                column = last;
            }
            Move::Left | Move::BackTab => column = column.saturating_sub(1),
            Move::Home => column = 0,
            Move::End => column = last,
            Move::Top => row = 0,
            Move::Bottom => row = self.rows - 1,
            Move::First => (row, column) = (0, 0),
            Move::Last => (row, column) = (self.rows - 1, last),
            Move::PageUp(page) => row = row.saturating_sub(page),
            Move::PageDown(page) => row = row.saturating_add(page),
        }
        self.select(Cell { row, column }, how);
    }

    /// Return the text of a valid display cell.
    #[must_use]
    pub fn text(&self, cell: Cell) -> Cow<'_, str> {
        self.record_text(self.record(cell))
    }

    /// Replace the text of a valid display cell.
    pub fn edit(&mut self, cell: Cell, value: &str) {
        self.write(self.record(cell), Rc::from(value));
    }

    /// Copy the top row of the active range down, field by field.
    ///
    /// Returns the number of cells visited below the source row.
    pub fn fill_down(&mut self) -> u64 {
        let (first, last) = self.active.bounds(self.rows);
        let mut visited = 0;
        if first.row == last.row {
            return visited;
        }
        for column in first.column..=last.column {
            let source = self.record(Cell {
                row: first.row,
                column,
            });
            let value =
                self.edits.get(&source).cloned().unwrap_or_else(|| {
                    Rc::from(synthetic_text(source.row, source.column).as_ref())
                });
            for row in first.row + 1..=last.row {
                self.write(self.record(Cell { row, column }), Rc::clone(&value));
                visited += 1;
            }
        }
        visited
    }

    /// Move a display column to another valid position.
    ///
    /// Retain the focused field and start a fresh selection in the new display order.
    ///
    /// # Panics
    ///
    /// Panics on an invalid position or if the column order loses the focused field.
    pub fn move_column(&mut self, from: usize, to: usize) {
        if from == to {
            return;
        }
        let focused_field = self.field(self.cursor.column);
        if from < to {
            self.columns[from..=to].rotate_left(1);
        } else {
            self.columns[to..=from].rotate_right(1);
        }
        let column = self
            .columns
            .iter()
            .position(|&id| id == focused_field)
            .expect("reordering retains the focused field");
        self.select(
            Cell {
                row: self.cursor.row,
                column,
            },
            Select::Replace,
        );
    }

    /// Sort by the displayed text of a valid column, alternating direction.
    ///
    /// Retain the focused record and start a fresh selection in the new display order.
    ///
    /// # Panics
    ///
    /// Panics on an invalid column or if sorting loses the focused record.
    pub fn sort_by_column(&mut self, column: usize) {
        let field = self.field(column);
        let descending = self.sort == Some((field, false));
        let focused = self.record(self.cursor).row;
        let mut order: Vec<_> = (0..self.rows).collect();
        let text = |&row: &u32| self.record_text(Cell { row, column: field });
        // Stable sort preserves record ID order for ties in either direction.
        if descending {
            order.sort_by_cached_key(|row| std::cmp::Reverse(text(row)));
        } else {
            order.sort_by_cached_key(text);
        }
        let row = order
            .iter()
            .zip(0..)
            .find_map(|(&id, row)| (id == focused).then_some(row))
            .expect("sorting retains every record");
        self.row_order = Some(order);
        self.sort = Some((field, descending));
        self.select(
            Cell {
                row,
                column: self.cursor.column,
            },
            Select::Replace,
        );
    }

    fn record(&self, cell: Cell) -> Cell {
        Cell {
            row: self
                .row_order
                .as_ref()
                .map_or(cell.row, |rows| rows[cell.row as usize]),
            column: self.field(cell.column),
        }
    }

    fn record_text(&self, cell: Cell) -> Cow<'_, str> {
        self.edits.get(&cell).map_or_else(
            || synthetic_text(cell.row, cell.column),
            |value| Cow::Borrowed(value.as_ref()),
        )
    }

    fn write(&mut self, cell: Cell, value: Rc<str>) {
        if value.as_ref() == synthetic_text(cell.row, cell.column) {
            self.edits.remove(&cell);
        } else {
            self.edits.insert(cell, value);
        }
    }
}

/// Generate one original cell value from its stable record and field indices.
#[must_use]
pub fn synthetic_text(row: u32, field: usize) -> Cow<'static, str> {
    let n = u64::from(row) + 1;
    match field {
        0 => format!("track-{n:06}.flac").into(),
        1 => format!("Track {n:06}").into(),
        2 | 4 => format!("Artist {:03}", n % 400).into(),
        3 => format!("Album {:04}", n % 2000).into(),
        5 => format!("{:02}", (n - 1) % 12 + 1).into(),
        6 => "01".into(),
        7 => (1980 + n % 47).to_string().into(),
        8 => ["Ambient", "Classical", "Electronic", "Jazz", "Rock"][row as usize % 5].into(),
        9 | 10 => "".into(),
        11 => "FLAC".into(),
        12 => format!("{}:{:02}", 2 + n % 5, n % 60).into(),
        13 => format!("{} kbps", 850 + n % 151).into(),
        _ => format!("Music / {:03}", n % 400).into(),
    }
}

#[cfg(test)]
mod tests;
