use std::{collections::BTreeMap, rc::Rc};

use regex::{NoExpand, RegexBuilder};

use super::{CellId, Command, FieldId, Grid, Position, RecordId};

/// Letter case to apply to selected values.
#[derive(Clone, Copy, Debug)]
pub enum LetterCase {
    /// Uppercase every letter.
    Upper,
    /// Lowercase every letter.
    Lower,
    /// Uppercase the first letter of each word. Apostrophes belong to the word, so `don't`
    /// becomes `Don't`.
    Title,
    /// Uppercase the first letter and the first letter after sentence punctuation.
    Sentence,
}

impl LetterCase {
    fn convert(self, text: &str) -> String {
        match self {
            Self::Upper => text.to_uppercase(),
            Self::Lower => text.to_lowercase(),
            Self::Title | Self::Sentence => {
                let mut capitalize = true;
                let mut result = String::with_capacity(text.len());
                for letter in text.to_lowercase().chars() {
                    if capitalize && letter.is_alphabetic() {
                        result.extend(letter.to_uppercase());
                    } else {
                        result.push(letter);
                    }
                    // A digit starts a word too, so `2nd` stays lower case.
                    if letter.is_alphanumeric() {
                        capitalize = false;
                    } else if match self {
                        Self::Title => !matches!(letter, '\'' | '’'),
                        _ => matches!(letter, '.' | '!' | '?'),
                    } {
                        capitalize = true;
                    }
                }
                result
            }
        }
    }
}

impl Grid {
    pub(super) fn record(&mut self, command: Command) -> usize {
        self.forget_settled();
        let count = command.len();
        if count != 0 {
            self.undo.push(command);
            self.redo.clear();
        }
        count
    }

    /// Drop the history steps of cells settled since the history was last used.
    fn forget_settled(&mut self) {
        if self.settled.is_empty() {
            return;
        }
        for stack in [&mut self.undo, &mut self.redo] {
            for command in stack.iter_mut() {
                command.retain(|(cell, _)| !self.settled.contains(cell));
            }
            stack.retain(|command| !command.is_empty());
        }
        self.settled.clear();
    }

    fn replay(&mut self, command: &mut Command) {
        for (cell, pending) in command {
            *pending = self.edits.swap(*cell, pending.take());
            self.edited(*cell);
        }
    }

    /// Undo one command, returning the number of affected cells.
    pub fn undo(&mut self) -> usize {
        self.forget_settled();
        let Some(mut command) = self.undo.pop() else {
            return 0;
        };
        self.replay(&mut command);
        let count = command.len();
        self.redo.push(command);
        count
    }

    /// Redo one command, returning the number of affected cells.
    pub fn redo(&mut self) -> usize {
        self.forget_settled();
        let Some(mut command) = self.redo.pop() else {
            return 0;
        };
        self.replay(&mut command);
        let count = command.len();
        self.undo.push(command);
        count
    }

    /// Compute field replacements for each selected row in display order. Apply
    /// valid edits as one undoable command and return the changed cell count.
    pub fn edit_selected_rows(
        &mut self,
        mut compute: impl FnMut(&Self, RecordId, &mut BTreeMap<FieldId, Rc<str>>),
    ) -> usize {
        let mut command = Command::new();
        let mut values = BTreeMap::new();
        for row in self.selected_rows().into_iter().flatten() {
            let record = self.order.record(row);
            compute(self, record, &mut values);
            while let Some((field, value)) = values.pop_first() {
                self.change(&mut command, CellId { record, field }, value);
            }
        }
        self.record(command)
    }

    fn transform(
        &mut self,
        whole_grid: bool,
        mut value: impl FnMut(&Self, Position, CellId) -> Option<Rc<str>>,
    ) -> usize {
        let size = self.size();
        let bounds = if whole_grid {
            (0..self.rows(), 0..self.columns())
        } else {
            let Some((first, last)) = self
                .selection
                .ranges()
                .map(|range| range.bounds(size))
                .reduce(|(a, b), (c, d)| {
                    (
                        Position {
                            row: a.row.min(c.row),
                            column: a.column.min(c.column),
                        },
                        Position {
                            row: b.row.max(d.row),
                            column: b.column.max(d.column),
                        },
                    )
                })
            else {
                return 0;
            };
            (first.row..last.row + 1, first.column..last.column + 1)
        };
        let mut command = Command::new();
        for row in bounds.0 {
            for column in bounds.1.clone() {
                let position = Position { row, column };
                if whole_grid || self.is_selected(position) {
                    let cell = self.cell(position);
                    if self.editable(cell)
                        && let Some(value) = value(self, position, cell)
                    {
                        self.change(&mut command, cell, value);
                    }
                }
            }
        }
        self.record(command)
    }

    /// Fill all selected editable cells, returning the number changed.
    pub fn fill(&mut self, value: &str) -> usize {
        let value = Rc::from(value);
        self.transform(false, |_, _, _| Some(Rc::clone(&value)))
    }

    /// Clear every tag field that has a column, in each selected row. Return the number of cells
    /// changed.
    ///
    /// Hidden fields keep their values, so a command never removes a value the user cannot see.
    pub fn clear_visible_tags(&mut self) -> usize {
        let empty: Rc<str> = Rc::from("");
        let cleared: BTreeMap<_, _> = self
            .columns
            .iter()
            .filter(|&&field| self.source.tag_field(field))
            .map(|&field| (field, Rc::clone(&empty)))
            .collect();
        self.edit_selected_rows(|_, _, values| values.clone_from(&cleared))
    }

    /// Number selected editable cells in the cursor column in display order.
    ///
    /// The minimum digit width is capped at 20, and numbering stops at the integer limit.
    pub fn number(&mut self, start: u64, width: usize) -> usize {
        let column = self.cursor().map(|cursor| cursor.column);
        let width = width.min(20);
        let mut next = Some(start);
        self.transform(false, |_, position, _| {
            if Some(position.column) != column {
                return None;
            }
            let number = next?;
            next = number.checked_add(1);
            Some(Rc::from(format!("{number:0width$}")))
        })
    }

    fn transform_text(
        &mut self,
        whole_grid: bool,
        convert: impl Fn(&str) -> Option<String>,
    ) -> usize {
        self.transform(whole_grid, |grid, _, cell| {
            convert(&grid.value(cell)).map(Rc::from)
        })
    }

    /// Convert selected editable values to the given case, returning the number changed.
    pub fn convert_case(&mut self, case: LetterCase) -> usize {
        self.transform_text(false, |text| Some(case.convert(text)))
    }

    /// Replace all matches in editable cells. Regex replacements expand `$1` and `${name}`.
    ///
    /// An empty search changes nothing.
    ///
    /// # Errors
    ///
    /// Returns a regex error if the search pattern cannot be compiled.
    pub fn replace(
        &mut self,
        pattern: &str,
        replacement: &str,
        regex: bool,
        case_sensitive: bool,
        whole_grid: bool,
    ) -> Result<usize, regex::Error> {
        if pattern.is_empty() {
            return Ok(0);
        }
        let pattern = if regex {
            pattern.into()
        } else {
            regex::escape(pattern)
        };
        let matcher = RegexBuilder::new(&pattern)
            .case_insensitive(!case_sensitive)
            .build()?;
        Ok(self.transform_text(whole_grid, |value| {
            let replaced = if regex {
                matcher.replace_all(value, replacement)
            } else {
                matcher.replace_all(value, NoExpand(replacement))
            };
            (replaced != value).then(|| replaced.into_owned())
        }))
    }

    /// Serialize the active range as spreadsheet TSV, quoting embedded delimiters and newlines.
    ///
    /// # Errors
    ///
    /// Returns a CSV serialization error if the range cannot be encoded.
    pub fn copy(&self) -> Result<String, csv::Error> {
        let Some(range) = self.active_range() else {
            return Ok(String::new());
        };
        let (first, last) = range.bounds(self.size());
        let mut writer = csv::WriterBuilder::new()
            .delimiter(b'\t')
            .from_writer(Vec::new());
        let mut record = csv::ByteRecord::new();
        for row in first.row..=last.row {
            record.clear();
            for column in first.column..=last.column {
                record.push_field(self.text(Position { row, column }).as_bytes());
            }
            writer.write_byte_record(&record)?;
        }
        writer.flush()?;
        let bytes = writer
            .into_inner()
            .map_err(csv::IntoInnerError::into_error)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Return the cursor and ranges used as the destination of a paste.
    #[must_use]
    pub fn selection_for_paste(&self) -> (Option<Position>, Vec<super::Range>) {
        (self.cursor(), self.selection.ranges().collect())
    }

    /// Paste TSV at the cursor. A single value fills all selected editable cells, and empty text
    /// changes nothing.
    ///
    /// # Errors
    ///
    /// Returns a CSV parsing error without applying any edits if the clipboard cannot be decoded.
    pub fn paste(&mut self, text: &str) -> Result<usize, csv::Error> {
        let Some(cursor) = self.cursor() else {
            return Ok(0);
        };
        if text.contains('\0') {
            return Ok(0);
        }
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(b'\t')
            .has_headers(false)
            .flexible(true)
            .from_reader(text.as_bytes());
        let mut rows = Vec::new();
        let mut row = csv::StringRecord::new();
        loop {
            let start = usize::try_from(reader.position().byte()).unwrap_or(text.len());
            let found = reader.read_record(&mut row)?;
            let end = usize::try_from(reader.position().byte()).unwrap_or(text.len());
            // The CSV reader skips empty lines. In a spreadsheet they are empty cells,
            // so restore the blank records consumed before each parsed row.
            let mut prefix = &text[start..end];
            if start != 0 && text.as_bytes()[start - 1] == b'\r' {
                prefix = prefix.strip_prefix('\n').unwrap_or(prefix);
            }
            while let Some(rest) = prefix
                .strip_prefix("\r\n")
                .or_else(|| prefix.strip_prefix(['\r', '\n']))
            {
                rows.push(csv::StringRecord::from(vec![""]));
                prefix = rest;
            }
            if !found {
                break;
            }
            rows.push(row.clone());
        }
        match rows.as_slice() {
            [] => return Ok(0),
            [row] if row.len() == 1 => return Ok(self.fill(&row[0])),
            _ => {}
        }
        let mut command = Command::new();
        for (row, values) in (cursor.row..self.rows()).zip(rows) {
            for (column, value) in (cursor.column..self.columns()).zip(&values) {
                self.change(
                    &mut command,
                    self.cell(Position { row, column }),
                    Rc::from(value),
                );
            }
        }
        Ok(self.record(command))
    }
}
