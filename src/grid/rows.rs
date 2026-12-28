//! Whole-row selection by record identity, for views that act on files rather than cells.
//!
//! The selection is a set of records, so it follows them when rows are sorted, columns change
//! or records are added. Ranges are taken in the display order at the time of the gesture.

use super::{Position, RecordId, Select, order::Order, selection::Size};

/// One bit per record ID.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Set {
    words: Vec<u64>,
    len: u32,
}

impl Set {
    fn contains(&self, record: RecordId) -> bool {
        let (word, bit) = locate(record);
        self.words
            .get(word)
            .is_some_and(|value| value & (1 << bit) != 0)
    }

    fn insert(&mut self, record: RecordId) {
        let (word, bit) = locate(record);
        if self.words.len() <= word {
            self.words.resize(word + 1, 0);
        }
        if self.words[word] & (1 << bit) == 0 {
            self.words[word] |= 1 << bit;
            self.len += 1;
        }
    }

    fn remove(&mut self, record: RecordId) {
        let (word, bit) = locate(record);
        if let Some(value) = self.words.get_mut(word)
            && *value & (1 << bit) != 0
        {
            *value &= !(1 << bit);
            self.len -= 1;
        }
    }

    fn all(records: u32) -> Self {
        let mut words = vec![u64::MAX; records.div_ceil(64) as usize];
        if let Some(last) = words.last_mut()
            && !records.is_multiple_of(64)
        {
            *last = (1 << (records % 64)) - 1;
        }
        Self {
            words,
            len: records,
        }
    }

    fn iter(&self) -> impl Iterator<Item = RecordId> + '_ {
        (0..).zip(&self.words).flat_map(|(index, &word)| {
            (0..64)
                .filter(move |bit| word & (1 << bit) != 0)
                .map(move |bit| RecordId(index * 64 + bit))
        })
    }
}

const fn locate(record: RecordId) -> (usize, u32) {
    ((record.0 / 64) as usize, record.0 % 64)
}

/// Selected records, the focused record and the anchor of range gestures.
#[derive(Clone, Debug, Default)]
pub(super) struct Rows {
    selected: Set,
    /// Records selected before the current range began, which extending the range keeps.
    base: Set,
    anchor: Option<RecordId>,
    cursor: Option<RecordId>,
    /// The focused display column, which only scrolls: the selection never depends on it.
    column: usize,
}

impl Rows {
    /// Focus the first row, if any, with nothing selected.
    pub fn new(first: Option<RecordId>) -> Self {
        Self {
            anchor: first,
            cursor: first,
            ..Self::default()
        }
    }

    pub fn cursor(&self, order: &Order) -> Option<Position> {
        self.cursor.map(|record| Position {
            row: order.row(record),
            column: self.column,
        })
    }

    pub fn cursor_record(&self) -> Option<RecordId> {
        self.cursor
    }

    pub fn contains(&self, record: RecordId) -> bool {
        self.selected.contains(record)
    }

    pub fn len(&self) -> u32 {
        self.selected.len
    }

    /// Selected records in record ID order.
    pub fn records(&self) -> impl Iterator<Item = RecordId> + '_ {
        self.selected.iter()
    }

    /// Select the row at `position`, or extend or toggle the selection with it.
    ///
    /// [`Select::Add`] toggles the row and starts a new range there. [`Select::Extend`] selects
    /// the rows between the anchor and `position` in display order, keeping rows selected before
    /// that range began.
    pub fn select(&mut self, position: Position, how: Select, order: &Order, size: Size) {
        if size.is_empty() {
            *self = Self::default();
            return;
        }
        let position = size.clamp(position);
        let record = order.record(position.row);
        self.column = position.column;
        self.cursor = Some(record);
        match how {
            Select::Replace => {
                self.selected = Set::default();
                self.selected.insert(record);
                self.base = Set::default();
                self.anchor = Some(record);
            }
            Select::Add => {
                if self.selected.contains(record) {
                    self.selected.remove(record);
                } else {
                    self.selected.insert(record);
                }
                self.base = self.selected.clone();
                self.anchor = Some(record);
            }
            Select::Extend => {
                let anchor = *self.anchor.get_or_insert(record);
                let (first, last) = minmax(order.row(anchor), position.row);
                self.selected = self.base.clone();
                for row in first..=last {
                    self.selected.insert(order.record(row));
                }
            }
        }
    }

    /// Move the focus without changing the selection.
    pub fn focus(&mut self, position: Position, order: &Order, size: Size) {
        if !size.is_empty() {
            let position = size.clamp(position);
            self.cursor = Some(order.record(position.row));
            self.column = position.column;
        }
    }

    /// Focus another column of the same row, which leaves the selection alone.
    pub fn set_column(&mut self, column: usize) {
        self.column = column;
    }

    pub fn select_all(&mut self, records: u32) {
        self.selected = Set::all(records);
        self.base = Set::default();
    }

    pub fn select_visible(&mut self, order: &Order, count: u32) {
        self.clear();
        for row in 0..count {
            self.selected.insert(order.record(row));
        }
    }

    /// A closed branch must also disappear from the base of the next Shift gesture.
    pub fn hide(&mut self, hidden: impl Iterator<Item = (RecordId, RecordId)>) {
        let mut fallback = None;
        let mut focused_parent = None;
        for (child, parent) in hidden {
            if self.selected.contains(child) {
                fallback.get_or_insert(parent);
                self.selected.remove(child);
            }
            self.base.remove(child);
            if self.cursor == Some(child) {
                self.cursor = Some(parent);
                focused_parent = Some(parent);
            }
            if self.anchor == Some(child) {
                self.anchor = Some(parent);
            }
        }
        if self.len() == 0
            && let Some(parent) = fallback
        {
            self.selected.insert(focused_parent.unwrap_or(parent));
        }
    }

    pub fn clear(&mut self) {
        self.selected = Set::default();
        self.base = Set::default();
    }

    /// Select exactly `records`, focusing `cursor` when given and the anchor of later ranges.
    pub fn set(&mut self, records: impl IntoIterator<Item = RecordId>, cursor: Option<RecordId>) {
        self.clear();
        for record in records {
            self.selected.insert(record);
        }
        if cursor.is_some() {
            self.cursor = cursor;
            self.anchor = cursor;
        }
    }

    /// Make room for records added at the end. They start unselected.
    pub fn grow(&mut self, first: Option<RecordId>) {
        if self.cursor.is_none() {
            self.cursor = first;
            self.anchor = self.cursor;
        }
    }
}

fn minmax(a: u32, b: u32) -> (u32, u32) {
    if a <= b { (a, b) } else { (b, a) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_count_iterate_and_fill_whole_words() {
        let mut set = Set::default();
        for record in [0, 63, 64, 200] {
            set.insert(RecordId(record));
            set.insert(RecordId(record));
        }
        set.remove(RecordId(63));
        set.remove(RecordId(1000));
        assert_eq!(set.len, 3);
        assert_eq!(
            set.iter().collect::<Vec<_>>(),
            [RecordId(0), RecordId(64), RecordId(200)]
        );
        for records in [0, 1, 63, 64, 65, 128] {
            let all = Set::all(records);
            assert_eq!(all.len, records);
            assert_eq!(all.iter().count(), records as usize);
            assert!(!all.contains(RecordId(records)));
        }
    }
}
