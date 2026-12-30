//! Worker threads and progress shared by `ReplayGain` and BPM.

use std::{
    collections::HashMap,
    num::NonZeroUsize,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use gtk::glib;
use media_organizer::{
    folder::{self, Loaded, Measured, Records},
    grid::{Grid, RecordId},
    loudness::Loudness,
    player::Part,
    tags::Version,
    tr_count, tr_mark,
    translation::find,
};

use super::{cells::Cells, editor::DELIVERY_INTERVAL};

/// Decoding takes the processor more than the storage, but over a network share, many files at
/// once are more than it can deliver.
const MOST_THREADS: usize = 8;

const CHANGED: &str = tr_mark!("The file has changed since it was read");

type Measure<T> = fn(&Path, &[Part], &AtomicBool) -> Result<Vec<T>, String>;

/// Files that are being measured.
pub(super) struct Measuring<T> {
    rows: Vec<Vec<RecordId>>,
    receiver: Receiver<Loaded<Result<Vec<T>, String>>>,
    /// How many of them are done.
    pub(super) done: usize,
}

impl Measuring<Loudness> {
    /// Measure the files that a calculation needs, until `stop` is set.
    pub(super) fn start(grid: &Grid, measured: &Measured, stop: &Arc<AtomicBool>) -> Self {
        Self::for_rows(
            grid,
            measured.files(),
            stop,
            MOST_THREADS,
            Loudness::measure_parts,
        )
    }

    pub(super) fn receive(&mut self, measured: &mut Measured) -> bool {
        self.collect(|row, result| measured.add(row, result))
    }
}

impl<T: Send + 'static> Measuring<T> {
    /// Decode each file once, including all requested songs within it.
    pub(super) fn for_rows(
        grid: &Grid,
        selected: &[RecordId],
        stop: &Arc<AtomicBool>,
        limit: usize,
        measure: Measure<T>,
    ) -> Self {
        let mut paths = Vec::new();
        let mut rows = Vec::new();
        let mut files = HashMap::new();
        if let Some(records) = grid.source::<Records>() {
            for &record in selected {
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
        let threads = NonZeroUsize::new(threads.min(limit)).expect("it is not zero");
        let (sender, receiver) = mpsc::channel();
        let [measuring, delivering] = [Arc::clone(stop), Arc::clone(stop)];
        // The threads end by themselves.
        let _ = folder::load(
            paths,
            threads,
            move |path| {
                let (_, read, parts) = &files[path];
                let result = measure(path, parts, &measuring);
                // Another file with its name would count for the album of the one that was read.
                let same = read.is_none_or(|read| Version::at(path).is_ok_and(|now| now == read));
                Ok(result
                    .and_then(|values| same.then_some(values).ok_or_else(|| find(CHANGED).into())))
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

    /// Show progress and collect completed rows until all are done or the user stops.
    pub(super) async fn run(
        mut self,
        cells: &Cells,
        stop: &AtomicBool,
        progress: impl Fn(&str),
        mut add: impl FnMut(RecordId, Result<T, String>),
    ) {
        let songs = cells
            .grid()
            .source::<Records>()
            .is_some_and(Records::has_songs);
        let total = self.rows.iter().map(Vec::len).sum::<usize>();
        while !self.collect(&mut add) && !stop.load(Ordering::Relaxed) {
            let text = if songs {
                tr_count!(
                    "Measuring {done} of {total} track",
                    "Measuring {done} of {total} tracks",
                    total,
                    done = self.done
                )
            } else {
                tr_count!(
                    "Measuring {done} of {total} file",
                    "Measuring {done} of {total} files",
                    total,
                    done = self.done
                )
            };
            progress(&text);
            glib::timeout_future(DELIVERY_INTERVAL).await;
        }
    }

    /// Take what was measured since the last time, and return whether that was all.
    fn collect(&mut self, mut add: impl FnMut(RecordId, Result<T, String>)) -> bool {
        loop {
            match self.receiver.try_recv() {
                Ok(loaded) => {
                    let result = loaded.result.map_err(|error| error.to_string());
                    let rows = &self.rows[loaded.record.0 as usize];
                    match result.flatten() {
                        Ok(parts) => {
                            for (&row, part) in rows.iter().zip(parts) {
                                add(row, Ok(part));
                            }
                        }
                        Err(reason) => {
                            for &row in rows {
                                add(row, Err(reason.clone()));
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
