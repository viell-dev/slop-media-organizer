//! **Calculate `ReplayGain`** in the tag editor. What it finds are edits like any other, until they
//! are saved.

use std::{fmt::Write, rc::Rc, sync::atomic::Ordering};

use gtk::glib;
use media_organizer::{
    folder::{Calculated, Calculation, Column, Measured, Records},
    grid::Grid,
};

use super::{DELIVERY_INTERVAL, Editor};
use crate::ui::replaygain::{Measuring, count_rows};

/// The calculations that the editor offers.
pub(super) static CALCULATIONS: [&[Calculation]; 2] = [&Calculation::BY_TAGS, &Calculation::AS_ONE];

impl Editor {
    /// Measure the files with a selected cell and set their tags.
    pub(super) fn calculate(self: &Rc<Self>, calculation: Calculation) {
        let records = self.canvas.read_grid(Grid::touched_records);
        if records.is_empty() || !self.ready() {
            return;
        }
        let stop = self.begin("calculation");
        let editor = Rc::clone(self);
        glib::spawn_future_local(async move {
            let (mut measured, mut measuring, total) = editor.canvas.read_grid(|grid| {
                let measured = Measured::new(calculation, grid, &records);
                let measuring = Measuring::start(grid, &measured, &stop);
                let with_songs = grid.source::<Records>().is_some_and(Records::has_songs);
                let total = count_rows(measured.files().len(), with_songs);
                (measured, measuring, total)
            });
            while !measuring.receive(&mut measured) && !stop.load(Ordering::Relaxed) {
                let done = measuring.done;
                editor
                    .status
                    .set_text(&format!("Measuring {done} of {total}"));
                glib::timeout_future(DELIVERY_INTERVAL).await;
            }
            editor.canvas.with_grid(|grid| measured.apply(grid));
            let result = measured.result();
            let hidden = result.files + result.partly > 0
                && editor.canvas.read_grid(|grid| hides(grid, calculation));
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
