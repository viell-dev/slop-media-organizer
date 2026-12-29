//! Files that are being made, which both windows of this kind follow in the same way.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, TryRecvError},
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{
    cd::Progress,
    convert::{Done, Event, Plan, Program, Row, Work, noun},
};

use super::common::Common;
use crate::ui::{
    editor::{DELIVERY_INTERVAL, count},
    library::printable,
    session::Hold,
};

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
        let [one, several] = noun(&self.rows);
        let about = format!("{finished} of {} are done", count(files, one, several));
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

    /// Say what came of it all, given what was done with the files: they were converted, for example.
    pub(super) fn sum_up(&self, what: &str, common: &Common) {
        let [one, several] = noun(&self.rows);
        let files = count(self.done.len(), one, several);
        let verb = if self.done.len() == 1 { "was" } else { "were" };
        let mut text = format!("{files} {verb} {what}.");
        if !self.left().is_empty() {
            text = format!("Stopped. {text}");
        }
        common.note.set_text(&text);
        let failures = self.failed.iter();
        let failures = failures.map(|(row, reason)| format!("{}: {reason}.", self.name(*row)));
        let title = count(self.failed.len(), one, several) + " could not be " + what;
        common.say(&title, "error", &failures.collect::<Vec<_>>());
        let notes = self.notes.iter();
        let notes = notes.map(|(row, notes)| format!("{}: {notes}", self.name(*row)));
        let title =
            count(self.notes.len(), "file lacks", "files lack") + " something of the original";
        common.say(&title, "warning", &notes.collect::<Vec<_>>());
    }

    /// What a row is called, as it is shown.
    pub(super) fn name(&self, row: usize) -> String {
        printable(&self.rows[row].name)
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
