//! The locks: which tags have the same value in all files, and stay that way.

use std::{borrow::Cow, collections::BTreeMap};

use media_organizer::{
    folder::{
        Records,
        values::{has, same},
    },
    grid::{CellId, FieldId, Grid},
};

use super::files::name_at;
use crate::ui::editor::count;

/// How many files a message names.
const NAMED: usize = 3;

/// The closed locks, each with the cells that share a value. Those of files that cannot take it are
/// not among them.
#[derive(Default)]
pub(super) struct Locks(BTreeMap<FieldId, Vec<CellId>>);

impl Locks {
    pub(super) fn is_closed(&self, field: FieldId) -> bool {
        self.0.contains_key(&field)
    }

    /// The tags with a closed lock.
    pub(super) fn closed(&self) -> impl Iterator<Item = FieldId> + '_ {
        self.0.keys().copied()
    }

    /// Have the files that have the same value as this cell share it.
    pub(super) fn close(&mut self, grid: &Grid, at: CellId) {
        let mut cells = targets(grid, at.field);
        cells.retain(|cell| same(grid, at, *cell));
        self.0.insert(at.field, cells);
    }

    pub(super) fn open(&mut self, field: FieldId) {
        self.0.remove(&field);
    }

    pub(super) fn open_all(&mut self) {
        self.0.clear();
    }

    /// Open the locks of which the values are no longer the same, as after **Undo**.
    pub(super) fn review(&mut self, grid: &Grid) {
        self.0.retain(|_, cells| {
            let first = cells.first();
            first.is_none_or(|first| cells.iter().all(|cell| same(grid, *first, *cell)))
        });
    }
}

/// The cells of a field in all files.
fn all(grid: &Grid, field: FieldId) -> impl Iterator<Item = CellId> {
    (0..grid.rows()).filter_map(move |row| {
        let record = grid.record_at(row)?;
        Some(CellId { record, field })
    })
}

/// Those that can be edited.
pub(super) fn targets(grid: &Grid, field: FieldId) -> Vec<CellId> {
    all(grid, field)
        .filter(|cell| grid.editable(*cell))
        .collect()
}

/// The names of the files that do not have the value of this cell, although all were given it.
pub(super) fn exceptions(grid: &Grid, at: CellId) -> Option<String> {
    let others: Vec<_> = all(grid, at.field)
        .filter(|cell| !same(grid, at, *cell))
        .collect();
    let name = |cell: &CellId| Some(format!("“{}”", name_at(grid, cell.record)?));
    let names: Vec<_> = others.iter().take(NAMED).filter_map(name).collect();
    let more = others.len().saturating_sub(NAMED);
    if more > 0 {
        return Some(format!("{} and {more} more", names.join(", ")));
    }
    let (last, before) = names.split_last()?;
    Some(match before {
        [] => last.clone(),
        before => format!("{} and {last}", before.join(", ")),
    })
}

/// What a lock does when it is closed or opened. `typed` is what is not entered yet.
pub(super) fn explain(grid: &Grid, at: CellId, typed: Option<&str>, closed: bool) -> String {
    let number = |cells: &[CellId]| {
        let cells = u32::try_from(cells.len()).expect("there are no more than rows");
        files(grid, cells)
    };
    let mut others = targets(grid, at.field);
    if closed {
        let targets = match others.len() {
            all if all == grid.rows() as usize => format!("all {}", number(&others)),
            some => format!("{some} of {}", files(grid, grid.rows())),
        };
        return format!(
            "What you enter goes to {targets}. Click to let each have its own value (Ctrl+L)"
        );
    }
    others.retain(|cell| match typed {
        Some(typed) => !has(grid, *cell, at, typed),
        None => !same(grid, at, *cell),
    });
    others.retain(|cell| *cell != at);
    let value = typed.map_or_else(|| grid.carried(at), Cow::Borrowed);
    let (empty, replaced): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|cell| grid.carried(*cell).is_empty());
    let effect = match (&replaced[..], &empty[..]) {
        ([], []) => "All have it already".to_owned(),
        ([], empty) => format!("Fills it in for {}", number(empty)),
        (replaced, _) if value.is_empty() => format!("Clears it in {}", number(replaced)),
        (replaced, _) => format!("Replaces the value of {}", number(replaced)),
    };
    let all = files(grid, grid.rows());
    format!("Same value for all {all}, also as you change it (Ctrl+L)\n{effect}")
}

/// So many of the rows, which are files, subtracks or both.
pub(super) fn files(grid: &Grid, number: u32) -> String {
    let records = grid.source::<Records>();
    let is_song = |row| {
        let record = grid.record_at(row);
        record.is_some_and(|record| records.is_some_and(|records| records.is_song(record)))
    };
    let songs = (0..grid.rows()).filter(|row| is_song(*row)).count();
    match songs {
        0 => count(number, "file", "files"),
        songs if songs == grid.rows() as usize => count(number, "subtrack", "subtracks"),
        _ => count(number, "song", "songs"),
    }
}
