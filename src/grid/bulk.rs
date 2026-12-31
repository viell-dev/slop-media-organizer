use std::{borrow::Cow, collections::BTreeMap, ops::Range, rc::Rc};

use regex::{NoExpand, RegexBuilder};

use super::{CellId, Command, FieldId, Grid, LIST, NO_VALUE, Position, RecordId};
use crate::tags::Split;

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

pub(super) fn retain_history(
    undo: &mut Vec<Command>,
    redo: &mut Vec<Command>,
    keep: impl Fn(&mut CellId) -> bool,
) {
    for stack in [undo, redo] {
        for command in stack.iter_mut() {
            command.retain_mut(|(cell, _)| keep(cell));
        }
        stack.retain(|command| !command.is_empty());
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

    /// Have all commands that `run` consists of be a single step for undo and redo.
    pub fn in_one_step<R>(&mut self, run: impl FnOnce(&mut Self) -> R) -> R {
        self.forget_settled();
        let before = self.undo.len();
        let result = run(self);
        let steps: Command = self.undo.drain(before..).flatten().collect();
        if !steps.is_empty() {
            self.undo.push(steps);
        }
        result
    }

    /// Drop the history steps of cells settled since the history was last used.
    fn forget_settled(&mut self) {
        if self.settled.is_empty() {
            return;
        }
        retain_history(&mut self.undo, &mut self.redo, |cell| {
            !self.settled.contains(cell)
        });
        self.settled.clear();
    }

    /// End a Save command, including a save with no pending edits. A cell changed back
    /// to its original value had no write job. Only edits still pending may be replayed.
    pub fn finish_save(&mut self) {
        retain_history(&mut self.undo, &mut self.redo, |cell| {
            self.edits.get(*cell).is_some()
        });
        self.settled.clear();
    }

    /// Drop a valid field's pending edits and their undo and redo steps, as when the source
    /// comes to store the field's values elsewhere. An edit made for the previous place must
    /// not be saved or replayed to the new one.
    pub fn forget_field(&mut self, field: FieldId) {
        let cells: Vec<_> = self.edits.iter().map(|(cell, _)| cell).collect();
        for cell in cells.into_iter().filter(|cell| cell.field == field) {
            self.edits.swap(cell, None);
            self.edited(cell);
        }
        retain_history(&mut self.undo, &mut self.redo, |cell| cell.field != field);
    }

    /// Exchange the values of a step with the pending ones. A command can change a cell more than
    /// once, so undoing it takes its steps in reverse.
    fn replay<'a>(&mut self, steps: impl Iterator<Item = &'a mut (CellId, Option<Rc<str>>)>) {
        for (cell, pending) in steps {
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
        self.replay(command.iter_mut().rev());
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
        self.replay(command.iter_mut());
        let count = command.len();
        self.undo.push(command);
        count
    }

    /// Identify changes to the selection within this grid.
    #[must_use]
    pub fn selection_revision(&self) -> u64 {
        self.selection_revision
    }

    /// The rows with a selected cell, as separate spans in display order.
    fn selected_rows(&self) -> Vec<Range<u32>> {
        let mut spans: Vec<_> = self
            .selection
            .ranges()
            .map(|range| {
                let (first, last) = range.bounds(self.size());
                first.row..last.row + 1
            })
            .collect();
        spans.sort_unstable_by_key(|span| span.start);
        let mut merged: Vec<Range<u32>> = Vec::new();
        for span in spans {
            if let Some(last) = merged.last_mut()
                && span.start <= last.end
            {
                last.end = last.end.max(span.end);
            } else {
                merged.push(span);
            }
        }
        merged
    }

    /// The rows that are selected or have a selected cell, in display order.
    #[must_use]
    pub fn touched_rows(&self) -> Vec<u32> {
        if self.selects_rows() {
            let records = self.selected_records().into_iter();
            return records.map(|record| self.order.row(record)).collect();
        }
        self.selected_rows().into_iter().flatten().collect()
    }

    /// The records of the rows that are selected or have a selected cell, in display order.
    #[must_use]
    pub fn touched_records(&self) -> Vec<RecordId> {
        let rows = self.touched_rows().into_iter();
        rows.map(|row| self.order.record(row)).collect()
    }

    /// The records of all rows if a single cell is selected, as then nobody has chosen rows, or
    /// those that are [touched](Self::touched_records).
    #[must_use]
    pub fn chosen_records(&self) -> Vec<RecordId> {
        if !self.selects_one_cell() {
            return self.touched_records();
        }
        (0..self.rows()).map(|row| self.order.record(row)).collect()
    }

    /// Whether a single cell is selected, and nothing else.
    #[must_use]
    pub fn selects_one_cell(&self) -> bool {
        let mut ranges = self.selection.ranges();
        !self.selects_rows()
            && ranges.next().is_some_and(super::Range::is_cell)
            && ranges.next().is_none()
    }

    /// Drop pending edits in one undo step. Restore the source itself, even for an edit that
    /// has no text or has the same text as the value just read from the file.
    pub fn discard_edits(&mut self, cells: impl IntoIterator<Item = CellId>) -> usize {
        let mut command = Command::new();
        for cell in cells {
            if let Some(value) = self.edits.swap(cell, None) {
                command.push((cell, Some(value)));
                self.edited(cell);
            }
        }
        self.record(command)
    }

    /// Edit specific cells together, with the same checks as a single edit.
    pub fn edit_cells(
        &mut self,
        cells: &[CellId],
        mut change: impl FnMut(&str) -> Option<String>,
    ) -> usize {
        let mut command = Command::new();
        for &cell in cells {
            if let Some(value) = change(&self.value(cell)) {
                self.change(&mut command, cell, value.into());
            }
        }
        self.record(command)
    }

    /// Enter one text in valid cells as one command, also in place of a split one. It can have a
    /// split itself, as [`carried`](Self::carried) returns it. Returned is the number changed.
    pub fn spread(&mut self, cells: &[CellId], text: &str) -> usize {
        let text = Rc::<str>::from(text);
        let mut command = Command::new();
        for &cell in cells {
            if self.editable(cell) {
                self.enter(&mut command, cell, Rc::clone(&text));
            }
        }
        self.record(command)
    }

    /// Have no value in valid cells, as one command, and return the number changed. Those that would
    /// show the value of the parent then are kept empty. If they cannot be, they stay as they are.
    pub fn empty(&mut self, cells: &[CellId]) -> usize {
        let mut command = Command::new();
        let whole = |grid: &Self, cell| grid.whole(cell).map_or(cell, |(_, whole)| whole);
        let (children, others): (Vec<_>, Vec<_>) = cells.iter().partition(|cell| {
            let whole = whole(self, **cell);
            self.source.inherited(whole.record, whole.field).is_some()
        });
        // What a child shows then depends on its parent, which can be among them.
        for cell in others {
            self.clear(&mut command, cell);
        }
        for cell in children {
            let whole = whole(self, cell);
            if self.is_kept_empty(whole) {
                continue;
            }
            if self.without_value(whole).is_empty() {
                self.clear(&mut command, cell);
            } else if self.can_keep_empty(cell) {
                self.put(&mut command, whole, NO_VALUE.into());
            }
        }
        self.record(command)
    }

    /// Compute field replacements for each of these valid records. Apply valid edits as one
    /// undoable command and return the changed cell count.
    pub fn edit_records(
        &mut self,
        records: &[RecordId],
        mut compute: impl FnMut(&Self, RecordId, &mut BTreeMap<FieldId, Rc<str>>),
    ) -> usize {
        let mut command = Command::new();
        let mut values = BTreeMap::new();
        for &record in records {
            compute(self, record, &mut values);
            while let Some((field, value)) = values.pop_first() {
                self.change(&mut command, CellId { record, field }, value);
            }
        }
        self.record(command)
    }

    /// Replace the texts of selected editable cells, also of those that are split, and return the
    /// number changed. A text can be a [`Split`] as it is stored.
    pub fn resplit_selected(
        &mut self,
        mut text: impl FnMut(&Self, CellId) -> Option<String>,
    ) -> usize {
        let cells = self.selected_cells().filter(|&cell| self.editable(cell));
        let texts: Vec<_> = cells
            .filter_map(|cell| Some((cell, text(self, cell)?)))
            .collect();
        self.resplit(texts)
    }

    /// Each selected cell once, even in overlapping ranges.
    pub(crate) fn selected_cells(&self) -> impl Iterator<Item = CellId> + '_ {
        self.selected_rows()
            .into_iter()
            .flatten()
            .flat_map(move |row| {
                (0..self.columns()).filter_map(move |column| {
                    let position = Position { row, column };
                    self.is_selected(position).then(|| self.cell(position))
                })
            })
    }

    fn transform(
        &mut self,
        whole_grid: bool,
        mut value: impl FnMut(&Self, Position, CellId) -> Option<Rc<str>>,
    ) -> usize {
        self.each_selected(whole_grid, |grid, command, position, cell| {
            if let Some(value) = value(grid, position, cell) {
                grid.change(command, cell, value);
            }
        })
    }

    /// Do something to each selected editable cell, or to all of them, as one command. Returned is
    /// the number changed.
    fn each_selected(
        &mut self,
        whole_grid: bool,
        mut change: impl FnMut(&mut Self, &mut Command, Position, CellId),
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
        let columns = self.parts_last(bounds.1);
        for row in bounds.0 {
            for &column in &columns {
                let position = Position { row, column };
                if whole_grid || self.is_selected(position) {
                    let cell = self.cell(position);
                    let covers = |whole| whole_grid || self.is_selected(whole);
                    if self.editable(cell) && !self.within(cell, covers) {
                        change(self, &mut command, position, cell);
                    }
                }
            }
        }
        self.record(command)
    }

    /// Clear all selected editable cells, also those that are split, and return the number changed.
    pub fn clear_selected(&mut self) -> usize {
        self.each_selected(false, |grid, command, _, cell| grid.clear(command, cell))
    }

    /// Empty the selected cells that would show the value of the parent otherwise, returning the
    /// number changed.
    pub fn keep_empty_selected(&mut self) -> usize {
        self.each_selected(false, |grid, command, _, cell| {
            if grid.can_keep_empty(cell) {
                let whole = grid.whole(cell).map_or(cell, |(_, whole)| whole);
                grid.put(command, whole, NO_VALUE.into());
            }
        })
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
        let mut fields = self.columns.clone();
        fields.retain(|&field| self.source.tag_field(field));
        fields.sort_unstable();
        let mut command = Command::new();
        for record in self.touched_records() {
            for &field in &fields {
                self.clear(&mut command, CellId { record, field });
            }
        }
        self.record(command)
    }

    /// Return the starting row for numbering downwards from a single selected cell.
    /// Explicit ranges instead limit numbering to their selected cells.
    #[must_use]
    pub fn number_from_row(&self) -> Option<u32> {
        let mut ranges = self.selected_ranges();
        let (first, last) = ranges.next()?;
        (first == last && ranges.next().is_none()).then_some(first.row)
    }

    /// Number editable cells in the cursor column in display order. A single cell
    /// numbers from there to the bottom. Otherwise number only selected cells.
    ///
    /// The minimum digit width is capped at 20, and numbering stops at the integer limit.
    pub fn number(&mut self, start: u64, width: usize) -> usize {
        let Some(cursor) = self.cursor() else {
            return 0;
        };
        let column = cursor.column;
        let width = width.min(20);
        let mut number = start;
        let mut command = Command::new();
        let from = self.number_from_row();
        let mut rows = self.selected_rows();
        if from.is_some() {
            rows[0].end = self.rows();
        }
        for row in rows.into_iter().flatten() {
            let position = Position { row, column };
            if from.is_none() && !self.is_selected(position) {
                continue;
            }
            let cell = self.cell(position);
            if self.editable(cell) {
                self.change(&mut command, cell, Rc::from(format!("{number:0width$}")));
                let Some(next) = number.checked_add(1) else {
                    break;
                };
                number = next;
            }
        }
        self.record(command)
    }

    fn transform_text(
        &mut self,
        whole_grid: bool,
        convert: impl Fn(&str) -> Option<String>,
    ) -> usize {
        self.transform(whole_grid, |grid, _, cell| {
            if let Some(mut values) = grid.current_list(cell) {
                let mut changed = false;
                for value in &mut values {
                    if let Some(new) = convert(value) {
                        changed |= *value != new;
                        *value = new;
                    }
                }
                if !changed {
                    return None;
                }
                values.retain(|value| !value.is_empty());
                return Some(grid.carried_list(cell, &values).into());
            }
            let Some(split) = grid.split(cell) else {
                return convert(&grid.value(cell)).map(Rc::from);
            };
            // Each name and what is between two changes on its own, so that they stay apart.
            let parts: Vec<_> = Split::new(&split)?.parts().collect();
            let converted: Vec<_> = parts.iter().map(|part| convert(part)).collect();
            let changed = converted.iter().any(Option::is_some);
            let parts = parts.iter().zip(&converted);
            let parts = parts.map(|(part, new)| new.as_deref().unwrap_or(part));
            changed.then(|| Split::stored(parts).into())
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
        self.tsv(Self::value)
    }

    /// The same with [splits](Split) and lists for [`paste_cells`](Self::paste_cells), or
    /// `None` when the plain text is enough.
    ///
    /// # Errors
    ///
    /// Returns a CSV serialization error if the range cannot be encoded.
    pub fn copy_splits(&self) -> Result<Option<String>, csv::Error> {
        let text = self.tsv(Self::copied)?;
        Ok((text != self.copy()?).then_some(text))
    }

    fn tsv(&self, text: impl Fn(&Self, CellId) -> Cow<'_, str>) -> Result<String, csv::Error> {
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
                let cell = self.cell(Position { row, column });
                record.push_field(text(self, cell).as_bytes());
            }
            writer.write_byte_record(&record)?;
        }
        writer.flush()?;
        let bytes = writer
            .into_inner()
            .map_err(csv::IntoInnerError::into_error)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Clear the editable cells of the active range, which [`copy`](Self::copy) serializes, and
    /// return the number changed.
    pub fn clear_active_range(&mut self) -> usize {
        let Some(range) = self.active_range() else {
            return 0;
        };
        let (first, last) = range.bounds(self.size());
        let mut command = Command::new();
        let columns = self.parts_last(first.column..last.column + 1);
        for row in first.row..=last.row {
            for &column in &columns {
                self.clear(&mut command, self.cell(Position { row, column }));
            }
        }
        self.record(command)
    }

    /// Return the cursor and ranges used as the destination of a paste.
    #[must_use]
    pub fn selection_for_paste(&self) -> (Option<Position>, Vec<super::Range>) {
        (self.cursor(), self.selection.ranges().collect())
    }

    /// Paste TSV at the cursor. A single value fills all selected editable cells, and empty text
    /// changes nothing. A part goes into the whole value that is pasted with it.
    ///
    /// # Errors
    ///
    /// Returns a CSV parsing error without applying any edits if the clipboard cannot be decoded.
    pub fn paste(&mut self, text: &str) -> Result<usize, csv::Error> {
        if text.contains('\0') {
            return Ok(0);
        }
        self.paste_cells(text)
    }

    /// Paste cells copied within the app, including their splits and separate values.
    ///
    /// # Errors
    ///
    /// Returns a CSV parsing error without applying any edits if the clipboard cannot be decoded.
    pub fn paste_cells(&mut self, text: &str) -> Result<usize, csv::Error> {
        let Some(cursor) = self.cursor() else {
            return Ok(0);
        };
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
            // Only a list can have NULs here, never a numbered edit or the empty override.
            if row.iter().any(|text| {
                text.contains('\0')
                    && !text.split_once(LIST).is_some_and(|(key, values)| {
                        !key.contains('\0') && values.split('\0').all(|value| !value.is_empty())
                    })
            }) {
                return Ok(0);
            }
            rows.push(row.clone());
        }
        match rows.as_slice() {
            [] => return Ok(0),
            [row] if row.len() == 1 => return Ok(self.fill(&row[0])),
            _ => {}
        }
        let mut command = Command::new();
        let columns = self.parts_last(cursor.column..self.columns());
        for (row, values) in (cursor.row..self.rows()).zip(rows) {
            for &column in &columns {
                if let Some(value) = values.get(column - cursor.column) {
                    let cell = self.cell(Position { row, column });
                    self.change(&mut command, cell, Rc::from(value));
                }
            }
        }
        Ok(self.record(command))
    }
}
