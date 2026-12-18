//! Pending values that differ from the data source.

use std::{collections::HashMap, rc::Rc};

use super::CellId;

/// A sparse overlay of edited values keyed by record and field.
///
/// The overlay holds only values that differ from the original, so restoring an original value
/// releases its entry.
#[derive(Clone, Debug, Default)]
pub(super) struct Edits {
    values: HashMap<CellId, Rc<str>>,
}

impl Edits {
    pub fn get(&self, cell: CellId) -> Option<&Rc<str>> {
        self.values.get(&cell)
    }

    /// Store a value, or release the entry when the value equals the original.
    pub fn set(&mut self, cell: CellId, value: Rc<str>, original: &str) {
        if *value == *original {
            self.values.remove(&cell);
        } else {
            self.values.insert(cell, value);
        }
    }

    pub fn swap(&mut self, cell: CellId, pending: Option<Rc<str>>) -> Option<Rc<str>> {
        match pending {
            Some(value) => self.values.insert(cell, value),
            None => self.values.remove(&cell),
        }
    }

    /// Move each value to the cell `moved` gives, dropping those it gives none for.
    pub fn retain_map(&mut self, moved: impl Fn(CellId) -> Option<CellId>) {
        self.values = std::mem::take(&mut self.values)
            .into_iter()
            .filter_map(|(cell, value)| Some((moved(cell)?, value)))
            .collect();
    }

    pub fn iter(&self) -> impl Iterator<Item = (CellId, &str)> {
        self.values
            .iter()
            .map(|(&cell, text)| (cell, text.as_ref()))
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }
}
