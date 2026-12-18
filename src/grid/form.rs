use std::{ops::Range, rc::Rc};

use super::{CellId, Command, FieldId, Grid};

/// How the selected rows agree on a field's current value.
#[derive(Debug, Default, PartialEq, Eq)]
pub enum SharedValue {
    /// There are no selected rows.
    #[default]
    Empty,
    /// Every selected row has this value.
    Shared(String),
    /// The selected rows have different values.
    Mixed,
}

/// The value and editability of one form field.
#[derive(Debug, Default)]
pub struct FieldSummary {
    /// Agreement across the selected rows.
    pub value: SharedValue,
    /// Whether at least one selected row accepts edits.
    pub editable: bool,
}

/// An incremental summary. Restart it after the grid changes.
pub struct FormSummary {
    fields: Vec<(FieldId, FieldSummary)>,
    rows: std::iter::Peekable<std::iter::Flatten<std::vec::IntoIter<Range<u32>>>>,
}

impl FormSummary {
    /// Take ownership of the fields collected by a completed summary.
    #[must_use]
    pub fn into_fields(self) -> Vec<(FieldId, FieldSummary)> {
        self.fields
    }

    /// Inspect up to `budget` selected rows, returning the fields when complete.
    pub fn advance(&mut self, grid: &Grid, budget: usize) -> Option<&[(FieldId, FieldSummary)]> {
        for row in self.rows.by_ref().take(budget) {
            let record = grid.order.record(row);
            for (field, summary) in &mut self.fields {
                let cell = CellId {
                    record,
                    field: *field,
                };
                summary.editable = summary.editable || grid.editable(cell);
                match &summary.value {
                    SharedValue::Empty => {
                        summary.value = SharedValue::Shared(grid.value(cell).into_owned());
                    }
                    SharedValue::Shared(value) if grid.value(cell) != value.as_str() => {
                        summary.value = SharedValue::Mixed;
                    }
                    _ => {}
                }
            }
        }
        self.rows.peek().is_none().then_some(&self.fields)
    }
}

impl Grid {
    pub(super) fn selected_rows(&self) -> Vec<Range<u32>> {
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

    /// The tag fields shown in the form, in source order: those whose columns are shown by
    /// default, whether or not they are now, and the others while their column is shown.
    pub fn tag_fields(&self) -> impl Iterator<Item = FieldId> {
        (0..self.source.fields()).map(FieldId).filter(|field| {
            self.source.tag_field(*field)
                && (self.source.shown_by_default(*field) || self.columns.contains(field))
        })
    }

    /// Identify changes to the selection within this grid.
    #[must_use]
    pub fn selection_revision(&self) -> u64 {
        self.selection_revision
    }

    /// Start summarizing the tag values across every selected row.
    #[must_use]
    pub fn form_summary(&self) -> FormSummary {
        FormSummary {
            fields: self
                .tag_fields()
                .map(|field| (field, FieldSummary::default()))
                .collect(),
            rows: self.selected_rows().into_iter().flatten().peekable(),
        }
    }

    /// Replace one tag field across the selected rows in a single undo step.
    pub fn apply_form_field(&mut self, field: FieldId, value: &str) -> usize {
        if field.0 >= self.source.fields() || !self.source.tag_field(field) || value.contains('\0')
        {
            return 0;
        }
        let value: Rc<str> = Rc::from(value);
        let mut command = Command::new();
        for row in self.selected_rows().into_iter().flatten() {
            let cell = CellId {
                record: self.order.record(row),
                field,
            };
            self.change(&mut command, cell, Rc::clone(&value));
        }
        self.record(command)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        borrow::Cow,
        time::{Duration, Instant},
    };

    use crate::{
        grid::{Position, RecordId, Select, Source},
        synthetic::Synthetic,
    };

    use super::*;

    struct Fixture;

    impl Source for Fixture {
        fn records(&self) -> u32 {
            4
        }
        fn fields(&self) -> usize {
            2
        }
        fn title(&self, _: FieldId) -> Cow<'_, str> {
            "".into()
        }
        fn tag_field(&self, _: FieldId) -> bool {
            true
        }
        fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
            if field == FieldId(0) {
                ["d", "c", "b", "a"][record.0 as usize].into()
            } else {
                "shared".into()
            }
        }
        fn editable(&self, cell: CellId) -> bool {
            cell.record != RecordId(2) && cell.field == FieldId(0)
        }
    }

    #[test]
    fn summarizes_and_applies_to_the_union_in_sorted_order() {
        let mut grid = Grid::new(Box::new(Fixture));
        let at = |row, column| Position { row, column };
        grid.sort_by_column(0, false);
        grid.select(at(0, 1), Select::Replace);
        grid.select(at(1, 1), Select::Extend);
        grid.select(at(1, 0), Select::Add);
        grid.select(at(3, 0), Select::Add);
        let mut summary = grid.form_summary();
        assert!(summary.advance(&grid, 1).is_none());
        let fields = summary.advance(&grid, 2).unwrap();
        assert_eq!(fields[0].1.value, SharedValue::Mixed);
        assert!(fields[0].1.editable);
        assert_eq!(fields[1].1.value, SharedValue::Shared("shared".into()));
        assert!(!fields[1].1.editable);

        assert_eq!(grid.apply_form_field(FieldId(0), ""), 2);
        let mut summary = grid.form_summary();
        assert_eq!(
            summary.advance(&grid, 3).unwrap()[0].1.value,
            SharedValue::Mixed
        );
        assert_eq!(grid.text(at(0, 0)), "");
        assert_eq!(grid.text(at(1, 0)), "b");
        assert_eq!(grid.text(at(2, 0)), "c");
        assert_eq!(grid.text(at(3, 0)), "");
        assert_eq!(grid.undo(), 2);
        assert_eq!(grid.text(at(0, 0)), "a");
        assert_eq!(grid.text(at(3, 0)), "d");
        assert_eq!(grid.redo(), 2);
    }

    #[test]
    #[ignore = "reports timing for a million-row form summary"]
    fn million_row_summary() {
        let mut grid = Grid::new(Box::new(Synthetic::new(1_000_000)));
        grid.select_column_at(Position::default(), Select::Replace);
        let start = Instant::now();
        let mut longest = Duration::ZERO;
        let mut summary = grid.form_summary();
        loop {
            let tick = Instant::now();
            let fields = summary.advance(&grid, 4096);
            longest = longest.max(tick.elapsed());
            if let Some(fields) = fields {
                assert_eq!(fields.len(), 10);
                assert_eq!(fields[0].1.value, SharedValue::Mixed);
                assert_eq!(fields[5].1.value, SharedValue::Shared("01".into()));
                break;
            }
        }
        eprintln!(
            "million-row summary: {:?} total, {longest:?} longest batch",
            start.elapsed()
        );
    }
}
