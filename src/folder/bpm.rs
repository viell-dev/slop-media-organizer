//! Tempo edits. A level belongs to the calculated number, never to the tag in the file.

use std::{borrow::Cow, collections::HashMap};

use super::{Column, Records};
use crate::{
    grid::{CellId, Grid, RecordId},
    tags::Field,
    tempo::{Level, Tempo},
    tr,
};

/// The BPM cell of a record, whether or not its column is shown.
#[must_use]
pub fn cell(grid: &Grid, record: RecordId) -> Option<CellId> {
    let field = grid
        .source::<Records>()?
        .columns()
        .field(Column::Tag(Field::Bpm))?;
    Some(CellId { record, field })
}

/// A manual change hides the level. Undoing that change shows it again.
#[must_use]
pub fn level(grid: &Grid, cell: CellId) -> Option<Level> {
    let records = grid.source::<Records>()?;
    if records.columns().get(cell.field) != Column::Tag(Field::Bpm) {
        return None;
    }
    let tempo = records.tempos.get(&cell.record)?;
    (grid.value(cell) == tempo.bpm.to_string()).then_some(tempo.level)
}

/// Whether to mark the row, even when the BPM column is out of sight.
#[must_use]
pub fn unsure(grid: &Grid, record: RecordId) -> bool {
    let Some(records) = grid.source::<Records>() else {
        return false;
    };
    records.tempos.contains_key(&record)
        && cell(grid, record).and_then(|cell| level(grid, cell)) == Some(Level::Unsure)
}

/// What can be calculated and what has come back from the workers so far.
#[derive(Default)]
pub struct Tempos {
    files: Vec<RecordId>,
    found: HashMap<RecordId, Tempo>,
    skipped: HashMap<RecordId, Cow<'static, str>>,
}

impl Tempos {
    /// Leave existing values alone unless the user asked to replace them.
    #[must_use]
    pub fn new(grid: &Grid, records: &[RecordId], replace: bool) -> Self {
        let mut tempos = Self::default();
        for &record in records {
            if let Some(cell) = cell(grid, record) {
                if !replace && !grid.value(cell).is_empty() {
                    continue;
                }
                if grid.editable(cell) {
                    tempos.files.push(record);
                    continue;
                }
            }
            tempos
                .skipped
                .insert(record, tr!("BPM is read-only").into());
        }
        tempos
    }

    /// The rows to measure.
    #[must_use]
    pub fn files(&self) -> &[RecordId] {
        &self.files
    }

    /// Add one result. A failure leaves any previous number alone.
    pub fn add(&mut self, record: RecordId, result: Result<Option<Tempo>, String>) {
        let reason = match result {
            Ok(Some(tempo)) => {
                self.found.insert(record, tempo);
                return;
            }
            Ok(None) => tr!("Could not find a beat").into(),
            Err(reason) => Cow::Owned(reason),
        };
        self.skipped.insert(record, reason);
    }

    /// Set all completed values in one step. Return how many were consistent, unsure and skipped.
    pub fn apply(self, grid: &mut Grid) -> (usize, usize, usize) {
        let unsure = self
            .found
            .values()
            .filter(|t| t.level == Level::Unsure)
            .count();
        let consistent = self.found.len() - unsure;
        let skipped = self.skipped.len();
        let changes: Vec<_> = self
            .found
            .iter()
            .filter_map(|(&record, tempo)| Some((cell(grid, record)?, tempo.bpm.to_string())))
            .collect();
        grid.resplit(changes);
        grid.update_marks(|records: &mut Records| {
            records.tempos.extend(self.found);
            records.report_skipped(self.skipped);
        });
        (consistent, unsure, skipped)
    }
}

/// Correct the rate at which beats were counted. Leave empty and nonnumeric cells alone.
pub fn scale(grid: &mut Grid, records: &[RecordId], double: bool) -> usize {
    let cells: Vec<_> = records
        .iter()
        .filter_map(|&record| cell(grid, record))
        .collect();
    grid.edit_cells(&cells, |text| {
        let bpm: f64 = text.trim().parse().ok()?;
        let value = if double { bpm * 2.0 } else { bpm / 2.0 };
        (value.is_finite() && value > 0.0).then(|| value.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::{self, Custom};

    #[test]
    fn replace_only_on_request_and_keep_the_marks_out_of_the_edits() {
        let fixture =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
        let files = vec![fixture.clone(); 4];
        let mut source = Records::new(fixture.parent().unwrap().into(), files, Custom::default());
        let rows = [0, 1, 2, 3].map(RecordId);
        for record in rows {
            source.set(record, tags::read(&fixture, &Custom::default()));
        }
        let mut grid = Grid::new(Box::new(source));
        let [a, b, c, d] = rows.map(|row| cell(&grid, row).unwrap());
        grid.resplit([(c, "121".to_owned()), (d, "Fast".to_owned())]);
        assert!(!grid.source::<Records>().unwrap().has_tempos());
        let mut tempos = Tempos::new(&grid, &rows, false);
        assert_eq!(tempos.files(), &rows[..2]);
        tempos.add(
            a.record,
            Ok(Some(Tempo {
                bpm: 115,
                level: Level::Unsure,
            })),
        );
        tempos.add(
            b.record,
            Ok(Some(Tempo {
                bpm: 130,
                level: Level::Consistent,
            })),
        );
        assert_eq!(tempos.apply(&mut grid), (1, 1, 0));
        assert!(grid.source::<Records>().unwrap().has_tempos());
        assert_eq!(grid.value(a), "115");
        assert_eq!(level(&grid, a), Some(Level::Unsure));
        assert_eq!(level(&grid, b), Some(Level::Consistent));
        assert_eq!(level(&grid, c), None);
        assert_eq!(scale(&mut grid, &rows, false), 3);
        assert_eq!(grid.value(c), "60.5");
        assert_eq!(grid.value(d), "Fast");
        assert_eq!(level(&grid, a), None);
        assert_eq!(grid.undo(), 3);
        assert_eq!(level(&grid, a), Some(Level::Unsure));
        assert_eq!(grid.undo(), 2);
        assert_eq!(level(&grid, a), None);
        assert!(grid.source::<Records>().unwrap().has_tempos());
        assert_eq!(grid.redo(), 2);
        assert_eq!(scale(&mut grid, &rows, true), 3);
        assert_eq!(grid.value(a), "230");
        let mut tempos = Tempos::new(&grid, &rows, true);
        assert_eq!(tempos.files(), &rows);
        tempos.add(c.record, Ok(None));
        tempos.add(d.record, Err("Unreadable".into()));
        assert_eq!(tempos.apply(&mut grid), (0, 0, 2));
        assert_eq!(grid.value(c), "242");
        assert_eq!(grid.value(d), "Fast");
    }
}
