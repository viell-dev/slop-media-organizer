//! The display order of records.

use super::RecordId;

/// A permutation from display rows to records, with its inverse.
///
/// The identity order is implicit, so unsorted grids of any size cost no memory.
#[derive(Clone, Debug, Default)]
pub(super) struct Order {
    permutation: Option<Permutation>,
}

#[derive(Clone, Debug)]
struct Permutation {
    records: Vec<RecordId>,
    rows: Vec<u32>,
}

impl Order {
    /// Use the given records, which must contain each record ID below their count exactly once.
    pub fn from_records(records: Vec<RecordId>) -> Self {
        let mut rows = vec![0; records.len()];
        for (record, row) in records.iter().zip(0..) {
            rows[record.0 as usize] = row;
        }
        Self {
            permutation: Some(Permutation { records, rows }),
        }
    }

    /// Show the records in `added`, which follow the current ones, below the current rows.
    pub fn extend(&mut self, added: std::ops::Range<u32>) {
        if let Some(order) = &mut self.permutation {
            for record in added {
                order
                    .rows
                    .push(u32::try_from(order.records.len()).expect("record count fits u32"));
                order.records.push(RecordId(record));
            }
        }
    }

    /// Return the record displayed at a valid row.
    pub fn record(&self, row: u32) -> RecordId {
        self.permutation
            .as_ref()
            .map_or(RecordId(row), |order| order.records[row as usize])
    }

    /// Return the display row of a valid record.
    pub fn row(&self, record: RecordId) -> u32 {
        self.permutation
            .as_ref()
            .map_or(record.0, |order| order.rows[record.0 as usize])
    }
}
