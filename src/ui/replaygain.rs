//! **Calculate `ReplayGain`**: its commands and the threads that measure files. In the tag editor, the
//! values are edits like any other. From the list of files, a [dialog] saves them at once.

pub(super) mod dialog;

use std::{
    collections::HashMap,
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    folder::{self, Calculation, Loaded, Measured, Records},
    grid::{Grid, RecordId},
    loudness::Loudness,
    tags::Version,
};

/// The name of the commands in the menus.
const TITLE: &str = "Calculate ReplayGain";

/// Decoding takes the processor more than the storage, but over a network share, many files at
/// once are more than it can deliver.
const MOST_THREADS: usize = 8;

const CHANGED: &str = "The file has changed since it was read";

/// How a calculation is called in a menu, and as the target of an action.
const fn names(calculation: Calculation) -> (&'static str, &'static str) {
    match calculation {
        Calculation::TracksAndAlbums => ("Tracks and Albums", "tracks-and-albums"),
        Calculation::Tracks => ("Tracks", "tracks"),
        Calculation::Albums => ("Albums", "albums"),
        Calculation::OneTrack => ("Selection as One Track", "one-track"),
        Calculation::OneAlbum => ("Selection as One Album", "one-album"),
    }
}

/// Append a submenu with these groups of calculations to `menu`. They are targets of the action of
/// this name.
pub(super) fn append_menu(menu: &gio::Menu, action: &str, groups: &[&[Calculation]]) {
    let calculations = gio::Menu::new();
    for group in groups {
        let section = gio::Menu::new();
        for (label, target) in group.iter().copied().map(names) {
            section.append(Some(label), Some(&format!("{action}::{target}")));
        }
        calculations.append_section(None, &section);
    }
    menu.append_submenu(Some(TITLE), &calculations);
}

/// An action that runs one of these calculations.
pub(super) fn action(
    groups: &'static [&'static [Calculation]],
    run: impl Fn(Calculation) + 'static,
) -> gio::SimpleAction {
    let name = "calculate-replaygain";
    let action = gio::SimpleAction::new(name, Some(&String::static_variant_type()));
    action.connect_activate(move |_, target| {
        let target = target.and_then(glib::Variant::str);
        let mut calculations = groups.iter().copied().flatten();
        if let Some(calculation) =
            calculations.find(|&&calculation| Some(names(calculation).1) == target)
        {
            run(*calculation);
        }
    });
    action
}

/// In the progress and results a track can be a file or one song of a recording.
pub(super) fn count_rows(total: usize, with_songs: bool) -> String {
    if with_songs {
        super::editor::count(total, "track", "tracks")
    } else {
        super::editor::count(total, "file", "files")
    }
}

/// Files that are being measured.
pub(super) struct Measuring {
    rows: Vec<Vec<RecordId>>,
    receiver: Receiver<Loaded<Result<Vec<Loudness>, String>>>,
    /// How many of them are done.
    pub(super) done: usize,
}

impl Measuring {
    /// Measure the files that a calculation needs, until `stop` is set.
    pub(super) fn start(grid: &Grid, measured: &Measured, stop: &Arc<AtomicBool>) -> Self {
        let mut paths = Vec::new();
        let mut rows = Vec::new();
        let mut files = HashMap::new();
        if let Some(records) = grid.source::<Records>() {
            for &record in measured.files() {
                let path = records.path(record);
                let (index, _, parts) = files.entry(path.clone()).or_insert_with(|| {
                    let index = paths.len();
                    paths.push(path);
                    rows.push(Vec::new());
                    let version = records.metadata(record).map(|data| data.version);
                    (index, version, Vec::new())
                });
                rows[*index].push(record);
                parts.push(records.song_part(record).unwrap_or_default());
            }
        }
        let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
        let threads = NonZeroUsize::new(threads.min(MOST_THREADS)).expect("it is not zero");
        let (sender, receiver) = mpsc::channel();
        let [measuring, delivering] = [Arc::clone(stop), Arc::clone(stop)];
        // The threads end by themselves.
        let _ = folder::load(
            paths,
            threads,
            move |path| {
                let (_, read, parts) = &files[path];
                let loudness = Loudness::measure_parts(path, parts, &measuring);
                // Another file with its name would count for the album of the one that was read.
                let same = read.is_none_or(|read| Version::at(path).is_ok_and(|now| now == read));
                Ok(loudness.and_then(|loudness| same.then_some(loudness).ok_or(CHANGED.into())))
            },
            // A file that was being measured when the user stopped it is not done.
            move |loaded| !delivering.load(Ordering::Relaxed) && sender.send(loaded).is_ok(),
        );
        Self {
            rows,
            receiver,
            done: 0,
        }
    }

    /// Take what was measured since the last time, and return whether that was all.
    pub(super) fn receive(&mut self, measured: &mut Measured) -> bool {
        loop {
            match self.receiver.try_recv() {
                Ok(loaded) => {
                    let result = loaded.result.map_err(|error| error.to_string());
                    let rows = &self.rows[loaded.record.0 as usize];
                    match result.flatten() {
                        Ok(parts) => {
                            for (&row, part) in rows.iter().zip(parts) {
                                measured.add(row, Ok(part));
                            }
                        }
                        Err(reason) => {
                            for &row in rows {
                                measured.add(row, Err(reason.clone()));
                            }
                        }
                    }
                    self.done += rows.len();
                }
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => return true,
            }
        }
    }
}
