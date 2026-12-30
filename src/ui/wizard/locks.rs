//! The locks: which tags have the same value in all files, and stay that way.

use std::{borrow::Cow, collections::BTreeMap};

use media_organizer::{
    folder::{
        Records,
        values::{has, same},
    },
    grid::{CellId, FieldId, Grid},
    tr, tr_count,
    translation::quoted,
};

use super::files::name_at;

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
    let name = |cell: &CellId| Some(quoted(&name_at(grid, cell.record)?));
    let names: Vec<_> = others.iter().take(NAMED).filter_map(name).collect();
    let more = others.len().saturating_sub(NAMED);
    if names.is_empty() {
        return None;
    }
    let names = names.join(", ");
    Some(if more > 0 {
        tr_count!(
            // Translators: {names} are the names of files. {more} counts the others.
            "{names} and {more} more",
            "{names} and {more} more",
            more,
            names
        )
    } else {
        names
    })
}

/// What a lock does when it is closed or opened. `typed` is what is not entered yet.
pub(super) fn explain(grid: &Grid, at: CellId, typed: Option<&str>, closed: bool) -> String {
    let number = |cells: &[CellId]| {
        let cells = u32::try_from(cells.len()).expect("there are no more than rows");
        files(grid, cells)
    };
    let all = files(grid, grid.rows());
    let mut others = targets(grid, at.field);
    if closed {
        return if others.len() == grid.rows() as usize {
            tr!(
                // Translators: {files} is a text such as “3 files” or “3 subtracks”.
                "What you enter goes to all {files}. Click to let each have its own value (Ctrl+L)",
                files = all
            )
        } else {
            tr!(
                // Translators: {files} is a text such as “3 files” or “3 subtracks”.
                "What you enter goes to {some} of {files}. Click to let each have its own value \
                 (Ctrl+L)",
                some = others.len(),
                files = all
            )
        };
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
        ([], []) => tr!("All have it already").to_owned(),
        // Translators: What a click on a lock does. {files} is a text such as “3 files”.
        ([], empty) => tr!("Fills in the value: {files}", files = number(empty)),
        (replaced, _) if value.is_empty() => {
            // Translators: What a click on a lock does. {files} is a text such as “3 files”.
            tr!("Clears the value: {files}", files = number(replaced))
        }
        // Translators: What a click on a lock does. {files} is a text such as “3 files”.
        (replaced, _) => tr!("Replaces the value: {files}", files = number(replaced)),
    };
    let what = tr!(
        // Translators: {files} is a text such as “3 files” or “3 subtracks”.
        "Same value for all {files}, also as you change it (Ctrl+L)",
        files = all
    );
    format!("{what}\n{effect}")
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
        0 => tr_count!("{files} file", "{files} files", files = number),
        songs if songs == grid.rows() as usize => {
            tr_count!(
                "{subtracks} subtrack",
                "{subtracks} subtracks",
                subtracks = number
            )
        }
        // Translators: Files and subtracks together.
        _ => tr_count!("{songs} song", "{songs} songs", songs = number),
    }
}
