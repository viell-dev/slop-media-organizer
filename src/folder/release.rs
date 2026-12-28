//! Choosing words in the release columns of the tag editor.

use std::collections::HashMap;

use super::{Column, Records, SEPARATOR};
use crate::{
    grid::{CellId, FieldId, Grid, Position},
    tags::{
        Field,
        release::{FURTHER, MAIN, MEDIA, STATUS, rank},
    },
};

/// Which tag has a choice of words in this column, if any.
#[must_use]
pub fn tag(grid: &Grid, column: FieldId) -> Option<Field> {
    match grid.source::<Records>()?.columns().get(column) {
        Column::Tag(field @ (Field::ReleaseType | Field::ReleaseStatus | Field::Medium)) => {
            Some(field)
        }
        _ => None,
    }
}

/// What choosing a word does. The empty string means no main type, status or medium.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Replace the main type and keep the further ones.
    Main,
    /// Add or remove one of the further types.
    Further,
    /// Replace the whole value.
    Single,
}

fn same(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        a.eq_ignore_ascii_case(b)
    } else {
        a.to_lowercase() == b.to_lowercase()
    }
}

fn main(word: &str) -> bool {
    MAIN.iter().any(|known| same(word, known))
}

// These are the words in the grid, even where the file stores the whole text as one value.
fn types(text: &str) -> impl Iterator<Item = &str> {
    text.split(SEPARATOR).filter(|_| !text.is_empty())
}

impl Choice {
    fn has(self, text: &str, word: &str) -> Option<bool> {
        let present = match self {
            Self::Single => same(text, word),
            Self::Main if word.is_empty() => !types(text).any(main),
            _ => types(text).any(|value| same(value, word)),
        };
        // A file can already have conflicting main types. Show both as mixed so either
        // can be chosen to settle it, without changing anything just by opening the list.
        let conflict =
            self == Self::Main && present && types(text).filter(|s| main(s)).nth(1).is_some();
        (!conflict).then_some(present)
    }

    fn change(self, text: &str, word: &str, add: bool) -> Option<String> {
        if self.has(text, word) == Some(self != Self::Further || add) {
            return None;
        }
        if self == Self::Single {
            return Some(word.to_owned());
        }
        let mut words: Vec<_> = types(text).collect();
        if self == Self::Main {
            let chosen = words
                .iter()
                .copied()
                .find(|value| same(value, word))
                .unwrap_or(word);
            words.retain(|value| !main(value));
            if !word.is_empty() {
                words.push(chosen);
            }
        } else if add {
            words.push(word);
        } else {
            words.retain(|value| !same(value, word));
        }
        // Stable sort leaves unrecognized words in their original order.
        words.sort_by_key(|value| rank(value));
        Some(words.join(SEPARATOR))
    }

    /// Whether all or none of the cells have this word, or `None` for a mixed choice.
    #[must_use]
    pub fn state(self, grid: &Grid, cells: &[CellId], word: &str) -> Option<bool> {
        let (first, rest) = cells.split_first()?;
        let state = |&cell| self.has(&grid.value(cell), word);
        let first = state(first)?;
        rest.iter()
            .all(|cell| state(cell) == Some(first))
            .then_some(first)
    }

    /// Apply one choice as a single undo step. Only further types take `add`: clear it to
    /// remove the word. Return the number of cells changed. Without a word left, a cell has no
    /// value, as with [`Grid::empty`].
    pub fn apply(self, grid: &mut Grid, cells: &[CellId], word: &str, add: bool) -> usize {
        let change = |text: &str| self.change(text, word, add);
        let is_last =
            |cell: &CellId| change(&grid.value(*cell)).is_some_and(|text| text.is_empty());
        let (last, others): (Vec<_>, Vec<_>) = cells.iter().partition(|cell| is_last(cell));
        grid.in_one_step(|grid| grid.empty(&last) + grid.edit_cells(&others, change))
    }
}

/// Other words for a release tag, counted across open files and the library.
pub struct Words {
    /// The tag these words are for.
    pub field: Field,
    counts: HashMap<String, (String, usize)>,
}

impl Words {
    /// Count the open files, including edits. Return the editable cells to offer the choice for.
    #[must_use]
    pub fn at(grid: &Grid, at: Position) -> Option<(Self, Vec<CellId>)> {
        let cell = grid.cell(at);
        let field = tag(grid, cell.field)?;
        if !grid.editable(cell) {
            return None;
        }
        let mut words = Self {
            field,
            counts: HashMap::new(),
        };
        let mut cells = Vec::new();
        let selected = grid.is_selected(at);
        for row in 0..grid.rows() {
            let position = Position { row, ..at };
            let cell = grid.cell(position);
            words.count(&grid.value(cell));
            if (at == position || selected && grid.is_selected(position)) && grid.editable(cell) {
                cells.push(cell);
            }
        }
        Some((words, cells))
    }

    /// The suggested main types or single values for this tag.
    #[must_use]
    pub fn suggested(&self) -> &'static [&'static str] {
        match self.field {
            Field::ReleaseType => MAIN,
            Field::ReleaseStatus => STATUS,
            Field::Medium => MEDIA,
            _ => &[],
        }
    }

    /// Count the words of one file for this tag.
    pub fn count(&mut self, text: &str) {
        if self.field == Field::ReleaseType {
            for word in types(text) {
                if !FURTHER.iter().any(|known| same(word, known)) {
                    self.count_word(word);
                }
            }
        } else {
            self.count_word(text);
        }
    }

    fn count_word(&mut self, word: &str) {
        if word.is_empty()
            || word.contains('\0')
            || self.suggested().iter().any(|known| same(word, known))
        {
            return;
        }
        self.counts
            .entry(word.to_lowercase())
            .or_insert_with(|| (word.to_owned(), 0))
            .1 += 1;
    }

    /// The most frequent other words, retaining the first spelling seen for each.
    #[must_use]
    pub fn others(self) -> Vec<String> {
        let mut words: Vec<_> = self.counts.into_iter().collect();
        words.sort_unstable_by(|(a, (_, n)), (b, (_, m))| m.cmp(n).then_with(|| a.cmp(b)));
        words
            .into_iter()
            .take(20)
            .map(|(_, (word, _))| word)
            .collect()
    }
}

#[cfg(test)]
mod tests;
