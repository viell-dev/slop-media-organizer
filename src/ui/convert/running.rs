//! Files that are being made, which both windows of this kind follow in the same way.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, TryRecvError},
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{
    cd::Progress,
    convert::{Done, Event, Plan, Program, Row, Things, Work},
    tr, tr_count,
};

use super::common::Common;
use crate::ui::{editor::DELIVERY_INTERVAL, library::printable, session::Hold};

/// What is going on, and how far it is.
pub(super) struct Running {
    stop: Arc<AtomicBool>,
    /// The files, by the rows of the table.
    pub(super) rows: Vec<Row>,
    /// How much of each is done, from 0 to 1.
    parts: Vec<f64>,
    pub(super) done: Vec<Done>,
    /// Those that failed, with the reason.
    failed: Vec<(usize, String)>,
    /// Those that lack something, with what that is.
    notes: Vec<(usize, String)>,
    _hold: Hold,
}

/// What an event means for the row of its file.
pub(super) enum News<'a> {
    Part(Progress),
    Done(&'a Done),
    Failed(&'a str),
}

impl Running {
    /// What a plan leads to, as long as this is there. Its reason tells the system why not to sign out.
    pub(super) fn new(plan: Plan, window: Option<&gtk::Window>, reason: &'static str) -> Self {
        Self {
            stop: Arc::default(),
            parts: plan.rows.iter().map(|_| 0.0).collect(),
            rows: plan.rows,
            done: Vec::new(),
            failed: Vec::new(),
            notes: Vec::new(),
            _hold: Hold::new(window, reason),
        }
    }

    /// What stops the work once it is set.
    pub(super) fn signal(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Take an event, and have its row told of what is new.
    pub(super) fn take(&mut self, event: Event, tell: impl FnOnce(usize, &Row, News<'_>)) {
        match event {
            Event::Progress(row, progress) => {
                // Its tags are still to be written.
                let part = progress.part.min(0.99);
                self.parts[row] = part;
                tell(
                    row,
                    &self.rows[row],
                    News::Part(Progress { part, ..progress }),
                );
            }
            Event::Done(row, result) => {
                self.parts[row] = 1.0;
                match result {
                    Ok(done) => {
                        tell(row, &self.rows[row], News::Done(&done));
                        if !done.notes.is_empty() {
                            self.notes.push((row, done.notes.join(" ")));
                        }
                        self.done.push(done);
                    }
                    Err(reason) => {
                        tell(row, &self.rows[row], News::Failed(&reason));
                        self.failed.push((row, reason));
                    }
                }
            }
        }
    }

    pub(super) fn show_in(&self, bar: &gtk::ProgressBar) {
        let (mut all, mut done, mut files) = (0.0, 0.0, 0);
        for (row, part) in self.rows.iter().zip(&self.parts) {
            if row.to().is_some() {
                let length = row.sound.as_ref().map(|sound| sound.length);
                let length = length.unwrap_or_default().as_secs_f64().max(1.0);
                all += length;
                done += length * part;
                files += 1;
            }
        }
        bar.set_fraction(if all > 0.0 { done / all } else { 0.0 });
        let finished = self.done.len() + self.failed.len();
        let about = match Things::of(&self.rows) {
            Things::Songs => tr_count!(
                "{finished} of {songs} song is done",
                "{finished} of {songs} songs are done",
                songs = files,
                finished
            ),
            Things::Subtracks => tr_count!(
                "{finished} of {subtracks} subtrack is done",
                "{finished} of {subtracks} subtracks are done",
                subtracks = files,
                finished
            ),
            Things::Files => tr_count!(
                "{finished} of {files} file is done",
                "{finished} of {files} files are done",
                files,
                finished
            ),
        };
        if bar.tooltip_text().as_deref() != Some(&*about) {
            bar.set_tooltip_text(Some(&about));
            bar.update_property(&[Property::Label(&about)]);
        }
    }

    /// The rows that became no file as it was stopped before.
    pub(super) fn left(&self) -> Vec<usize> {
        let rows = self.rows.iter().zip(&self.parts).enumerate();
        let left = rows.filter(|(_, (row, part))| row.to().is_some() && **part < 1.0);
        left.map(|(index, _)| index).collect()
    }

    /// Say what came of it all. Songs of a disc are ripped, and anything else is converted.
    pub(super) fn sum_up(&self, common: &Common) {
        let things = Things::of(&self.rows);
        let mut text = made(things, self.done.len());
        if !self.left().is_empty() {
            text = tr!(
                // Translators: {result} is a sentence such as “2 files were converted.”
                "Stopped. {result}",
                result = text
            );
        }
        common.note.set_text(&text);
        let failures = self.failed.iter();
        let failures = failures.map(|(row, reason)| format!("{}: {reason}.", self.name(*row)));
        let title = not_made(things, self.failed.len());
        common.say(&title, "error", &failures.collect::<Vec<_>>());
        let notes = self.notes.iter();
        let notes = notes.map(|(row, notes)| format!("{}: {notes}", self.name(*row)));
        let title = tr_count!(
            "{files} file lacks something of the original",
            "{files} files lack something of the original",
            files = self.notes.len()
        );
        common.say(&title, "warning", &notes.collect::<Vec<_>>());
    }

    /// What a row is called, as it is shown.
    pub(super) fn name(&self, row: usize) -> String {
        printable(&self.rows[row].name)
    }
}

/// How many files were made.
fn made(things: Things, count: usize) -> String {
    match things {
        Things::Songs => tr_count!(
            "{songs} song was ripped.",
            "{songs} songs were ripped.",
            songs = count
        ),
        Things::Subtracks => tr_count!(
            "{subtracks} subtrack was converted.",
            "{subtracks} subtracks were converted.",
            subtracks = count
        ),
        Things::Files => tr_count!(
            "{files} file was converted.",
            "{files} files were converted.",
            files = count
        ),
    }
}

/// The title of the list of those that were not made.
fn not_made(things: Things, count: usize) -> String {
    match things {
        Things::Songs => tr_count!(
            "{songs} song could not be ripped",
            "{songs} songs could not be ripped",
            songs = count
        ),
        Things::Subtracks => tr_count!(
            "{subtracks} subtrack could not be converted",
            "{subtracks} subtracks could not be converted",
            subtracks = count
        ),
        Things::Files => tr_count!(
            "{files} file could not be converted",
            "{files} files could not be converted",
            files = count
        ),
    }
}

/// Make the files in the background. `tell` gets each event, and nothing whenever there is time to
/// show how far it is.
pub(super) async fn run(
    work: Work,
    program: Program,
    stop: Arc<AtomicBool>,
    mut tell: impl FnMut(Option<Event>),
) {
    let (send, events) = mpsc::channel();
    let job = gio::spawn_blocking(move || {
        work.run(&program, &stop, |event| {
            let _ = send.send(event);
        });
    });
    loop {
        match events.try_recv() {
            Ok(event) => tell(Some(event)),
            Err(TryRecvError::Empty) => {
                tell(None);
                glib::timeout_future(DELIVERY_INTERVAL).await;
            }
            Err(TryRecvError::Disconnected) => break,
        }
    }
    // No program runs after this.
    let _ = job.await;
}
