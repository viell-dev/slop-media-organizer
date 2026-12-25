//! **Calculate `ReplayGain`** measures the files on worker threads. What it finds are edits like
//! any other, until they are saved.

use std::{
    fmt::Write,
    num::NonZeroUsize,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    thread,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::{self, Calculated, Calculation, Measured, Records},
    grid::{Grid, RecordId},
    loudness::Loudness,
};

use super::{DELIVERY_INTERVAL, Editor, count};

/// The name of the commands in the menus.
const TITLE: &str = "Calculate ReplayGain";

/// Decoding takes the processor more than the storage, but over a network share, many files at
/// once are more than it can deliver.
const MOST_THREADS: usize = 8;

/// How a calculation is called in a menu, and as the target of an action.
const fn names(calculation: Calculation) -> (&'static str, &'static str) {
    match calculation {
        Calculation::EachTrack => ("Each Track", "each-track"),
        Calculation::OneTrack => ("Selection as One Track", "one-track"),
        Calculation::OneAlbum => ("Selection as One Album", "one-album"),
    }
}

/// Append the submenu with the calculations to `menu`. They are targets of the action of this name.
pub(in crate::ui) fn append_menu(menu: &gio::Menu, action: &str) {
    let calculations = gio::Menu::new();
    for (label, target) in Calculation::ALL.map(names) {
        calculations.append(Some(label), Some(&format!("{action}::{target}")));
    }
    menu.append_submenu(Some(TITLE), &calculations);
}

/// An action that runs a calculation of the submenu.
pub(in crate::ui) fn action(run: impl Fn(Calculation) + 'static) -> gio::SimpleAction {
    let name = "calculate-replaygain";
    let action = gio::SimpleAction::new(name, Some(&String::static_variant_type()));
    action.connect_activate(move |_, target| {
        let target = target.and_then(glib::Variant::str);
        let mut calculations = Calculation::ALL.into_iter();
        if let Some(calculation) =
            calculations.find(|&calculation| Some(names(calculation).1) == target)
        {
            run(calculation);
        }
    });
    action
}

impl Editor {
    /// Measure the files with a selected cell.
    pub(super) fn calculate_selected(self: &Rc<Self>, calculation: Calculation) {
        self.calculate(calculation, &self.canvas.read_grid(Grid::touched_records));
    }

    /// Measure the files of these records and set their tags.
    pub(super) fn calculate(self: &Rc<Self>, calculation: Calculation, records: &[RecordId]) {
        if records.is_empty() || !self.ready() {
            return;
        }
        let stop = self.begin("calculation");
        let editor = Rc::clone(self);
        let records = records.to_vec();
        glib::spawn_future_local(async move {
            let measured = editor.measure(calculation, &records, &stop).await;
            // Files that count as one get their values once all of them are measured.
            let stopped = stop.load(Ordering::Relaxed);
            let result = if stopped && calculation != Calculation::EachTrack {
                Calculated::default()
            } else {
                editor.canvas.with_grid(|grid| measured.apply(grid))
            };
            let shown = result.files == 0 || editor.canvas.show_tags(&calculation.filled());
            editor.end();
            editor
                .status
                .set_text(&summary(result, records.len(), shown, stopped));
        });
    }

    async fn measure(
        &self,
        calculation: Calculation,
        records: &[RecordId],
        stop: &Arc<AtomicBool>,
    ) -> Measured {
        let paths = self.canvas.read_grid(|grid| {
            let files = grid.source::<Records>().expect("the grid has the files");
            records.iter().map(|&record| files.path(record)).collect()
        });
        let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        let threads = NonZeroUsize::new(threads.min(MOST_THREADS)).expect("it is not zero");
        let (sender, receiver) = mpsc::channel();
        let stopping = [Arc::clone(stop), Arc::clone(stop)];
        let [measuring, delivering] = stopping;
        // The threads end by themselves.
        let _ = folder::load(
            paths,
            threads,
            move |path| Ok(Loudness::measure(path, &measuring)),
            // A file that was being measured when the user stopped it is not done.
            move |loaded| !delivering.load(Ordering::Relaxed) && sender.send(loaded).is_ok(),
        );
        let mut measured = Measured::new(calculation);
        let total = count(records.len(), "file", "files");
        let mut done = 0;
        loop {
            self.status
                .set_text(&format!("Measuring {done} of {total}"));
            glib::timeout_future(DELIVERY_INTERVAL).await;
            let ended = loop {
                match receiver.try_recv() {
                    Ok(loaded) => {
                        let result = loaded.result.map_err(|error| error.to_string());
                        measured.add(records[loaded.record.0 as usize], result.flatten());
                        done += 1;
                    }
                    Err(TryRecvError::Empty) => break false,
                    Err(TryRecvError::Disconnected) => break true,
                }
            };
            if ended || stop.load(Ordering::Relaxed) {
                return measured;
            }
        }
    }
}

/// What the status line says after a calculation for so many files. `shown` says whether its columns
/// are.
fn summary(result: Calculated, total: usize, shown: bool, stopped: bool) -> String {
    let Calculated {
        files,
        library,
        skipped,
    } = result;
    let mut summary = format!("Calculated {files} of {total}");
    if skipped > 0 {
        let _ = write!(summary, " · {skipped} skipped");
    }
    if library > 0 {
        let _ = write!(summary, " · {library} only in the library");
    }
    if !shown {
        summary.push_str(" · Hidden under Tag Mapping");
    }
    if stopped {
        summary.push_str(" · Stopped");
    }
    summary
}

#[cfg(test)]
pub(super) mod tests;
