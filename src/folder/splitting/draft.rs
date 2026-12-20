//! A split while the user changes it.

use std::mem;

use super::Splitter;
use crate::tags::Split;

/// A name with the text before it, or the text after the last name without one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Row {
    before: String,
    name: String,
    /// The joiner that its replacement has taken the place of.
    replaced: Option<String>,
}

impl Row {
    /// The text before the name.
    #[must_use]
    pub fn before(&self) -> &str {
        &self.before
    }

    /// The name, which is empty for the text after the last one.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// What a draft needs before it is a split.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Missing {
    /// The text between the name of this row and the one before it.
    Joiner(usize),
    /// The name of this row.
    Name(usize),
    /// Another character instead of the one that marks the parts of a split in a file, which is in
    /// this row.
    Mark(usize),
}

/// The rows of a split that is not finished. There is at least one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Draft(Vec<Row>);

impl Draft {
    /// Start with the parts of a split, as a [guess](super::Guess) has them.
    #[must_use]
    pub fn new(parts: &[String]) -> Self {
        let rows = parts.chunks(2).map(|part| Row {
            before: part[0].clone(),
            name: part.get(1).cloned().unwrap_or_default(),
            replaced: None,
        });
        let mut rows: Vec<_> = rows.collect();
        // There is mostly no text after the last name.
        if rows.len() > 1 {
            rows.pop_if(|last| last.before.is_empty() && last.name.is_empty());
        }
        if rows.is_empty() {
            rows.push(Row::default());
        }
        Self(rows)
    }

    /// The rows in their order.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.0
    }

    /// Change the text before a name.
    ///
    /// # Panics
    ///
    /// This and the other methods panic if there is no such row.
    pub fn set_before(&mut self, row: usize, text: &str) {
        let row = &mut self.0[row];
        if row.before != text {
            text.clone_into(&mut row.before);
            row.replaced = None;
        }
    }

    /// Change a name.
    pub fn set_name(&mut self, row: usize, name: &str) {
        name.clone_into(&mut self.0[row].name);
    }

    /// Add an empty row after another one, but before the text after the last name. Returned is
    /// where it is.
    pub fn add(&mut self, after: usize) -> usize {
        let last = self.0.len() - 1;
        let row = if after == last && self.has_end() {
            last
        } else {
            after + 1
        };
        self.0.insert(row, Row::default());
        row
    }

    /// Remove a row if there is another one. The text before the first name stays.
    pub fn remove(&mut self, row: usize) {
        if self.0.len() == 1 {
            return;
        }
        let Row {
            before, replaced, ..
        } = self.0.remove(row);
        if row == 0 {
            self.0[0].before = before;
            self.0[0].replaced = replaced;
        }
    }

    /// Whether the names of two rows can change places.
    #[must_use]
    pub fn can_swap(&self, one: usize, other: usize) -> bool {
        let named = |row: usize| self.0.get(row).is_some_and(|row| !row.name.is_empty());
        one != other && named(one) && named(other)
    }

    /// Let the names of two rows change places. The texts before them stay.
    pub fn swap(&mut self, one: usize, other: usize) {
        let name = mem::take(&mut self.0[one].name);
        let name = mem::replace(&mut self.0[other].name, name);
        self.0[one].name = name;
    }

    /// Make a row a part of the name before it, with the joiner that the tag has.
    pub fn join(&mut self, row: usize) {
        if row > 0 {
            let joined = self.0.remove(row);
            let name = &mut self.0[row - 1].name;
            *name += joined.replaced.as_ref().unwrap_or(&joined.before);
            *name += &joined.name;
        }
    }

    /// Write the replacements of the rules instead of joiners, or again what was there without
    /// any. A joiner that was changed since then stays as it is.
    pub fn replace_joiners(&mut self, splitter: Option<&Splitter<'_>>) {
        let end = self.0.len() - usize::from(self.has_end());
        for row in &mut self.0[..end] {
            if let Some(before) = row.replaced.take() {
                row.before = before;
            }
        }
        let Some(splitter) = splitter else {
            return;
        };
        for row in self.0[..end].iter_mut().skip(1) {
            let name = splitter.name(&row.before);
            if name != row.before {
                let name = name.to_owned();
                row.replaced = Some(mem::replace(&mut row.before, name));
            }
        }
    }

    /// The text of the tag.
    #[must_use]
    pub fn text(&self) -> String {
        self.0
            .iter()
            .flat_map(|row| [&*row.before, &row.name])
            .collect()
    }

    /// The first thing that is missing, if this is no split yet.
    #[must_use]
    pub fn missing(&self) -> Option<Missing> {
        let rows = self.0.iter().enumerate();
        let mut missing = rows.filter_map(|(index, row)| {
            let is_end = index + 1 == self.0.len() && self.has_end();
            if Split::divides(&row.before) || Split::divides(&row.name) {
                Some(Missing::Mark(index))
            } else if index > 0 && row.before.is_empty() {
                Some(Missing::Joiner(index))
            } else if row.name.is_empty() && !is_end {
                Some(Missing::Name(index))
            } else {
                None
            }
        });
        missing.next()
    }

    /// The finished split as it is stored, or the text itself if it is a single name. There is none
    /// while anything is [missing](Self::missing).
    #[must_use]
    pub fn finished(&self) -> Option<String> {
        if self.missing().is_some() {
            return None;
        }
        Some(match &*self.0 {
            [Row { before, name, .. }] if before.is_empty() => name.clone(),
            rows => {
                let parts = rows.iter().flat_map(|row| [&*row.before, &row.name]);
                let mut parts: Vec<_> = parts.collect();
                if self.has_end() {
                    parts.pop();
                } else {
                    parts.push("");
                }
                Split::stored(parts)
            }
        })
    }

    /// Whether the last row is the text after the last name.
    fn has_end(&self) -> bool {
        matches!(&*self.0, [_, .., last] if last.name.is_empty() && !last.before.is_empty())
    }
}
