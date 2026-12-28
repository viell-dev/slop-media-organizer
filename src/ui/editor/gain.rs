//! **Calculate `ReplayGain`** in the tag editor. What it finds are edits like any other, until they
//! are saved.

use std::{fmt::Write, rc::Rc, sync::atomic::Ordering};

use gtk::glib;
use media_organizer::{
    folder::{Calculated, Calculation, Column, Measured, Records},
    grid::Grid,
};

use super::Editor;
use crate::ui::measuring::Measuring;

/// The calculations that the editor offers.
pub(super) static CALCULATIONS: [&[Calculation]; 2] = [&Calculation::BY_TAGS, &Calculation::AS_ONE];

impl Editor {
    /// Measure the files that this is for and set their tags.
    pub(super) fn calculate(self: &Rc<Self>, calculation: Calculation) {
        let records = self.front.chosen();
        if records.is_empty() || !self.ready() {
            return;
        }
        let stop = self.begin("calculation");
        let editor = Rc::clone(self);
        glib::spawn_future_local(async move {
            let (mut measured, measuring) = {
                let grid = editor.cells.grid();
                let measured = Measured::new(calculation, &grid, &records);
                let measuring = Measuring::start(&grid, &measured, &stop);
                (measured, measuring)
            };
            measuring
                .run(
                    &editor.cells,
                    &stop,
                    |text| editor.status.set_text(text),
                    |row, result| measured.add(row, result),
                )
                .await;
            measured.apply(&mut editor.cells.grid_mut());
            let result = measured.result();
            let hidden =
                result.files + result.partly > 0 && hides(&editor.cells.grid(), calculation);
            let stopped = stop.load(Ordering::Relaxed);
            editor.end();
            editor
                .status
                .set_text(&summary(result, records.len(), hidden, stopped));
        });
    }
}

/// Whether a tag that gets a value has no column at the moment.
fn hides(grid: &Grid, calculation: Calculation) -> bool {
    let columns = grid.source::<Records>().map(Records::columns);
    calculation.filled().any(|tag| {
        let field = columns.and_then(|columns| columns.field(Column::Tag(tag)));
        !(0..grid.columns()).any(|column| Some(grid.field(column)) == field)
    })
}

/// What the status line says after a calculation for so many files. `hidden` says that some of the
/// values cannot be seen.
fn summary(result: Calculated, total: usize, hidden: bool, stopped: bool) -> String {
    let Calculated {
        files,
        library,
        partly,
        skipped,
        without_album,
    } = result;
    let mut summary = format!("Calculated {files} of {total}");
    if partly > 0 {
        let _ = write!(summary, " · {partly} partly");
    }
    if skipped > 0 {
        let _ = write!(summary, " · {skipped} skipped");
    }
    if without_album > 0 {
        let _ = write!(summary, " · {without_album} without an album");
    }
    if library > 0 {
        let _ = write!(summary, " · {library} only in the library");
    }
    if hidden {
        summary.push_str(" · Info lists the edits in hidden columns");
    }
    if stopped {
        summary.push_str(" · Stopped");
    }
    summary
}

#[cfg(test)]
pub(super) mod tests;
