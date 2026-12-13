//! Snapshot pending cells on GTK's thread. Only owned file jobs cross to the worker.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::{COLUMNS, Column, Records, SEPARATOR},
    grid::RecordId,
    tags::{Fields, Metadata, save::Change},
};

use super::{Browser, DELIVERY_INTERVAL};

struct Outcome {
    job: Job,
    result: Result<(Metadata, Change), String>,
}

pub(super) struct Job {
    record: RecordId,
    path: PathBuf,
    change: Change,
}

impl Browser {
    pub(in crate::ui) fn install_save_actions(
        self: &Rc<Self>,
        window: &gtk::Window,
        header: &gtk::HeaderBar,
    ) {
        let actions = gio::SimpleActionGroup::new();
        for (name, label, undo) in [("save", "Save", false), ("undo", "Undo Save", true)] {
            let action = gio::SimpleAction::new(name, None);
            let browser = Rc::clone(self);
            action.connect_activate(move |_, _| browser.start_save(undo));
            actions.add_action(&action);
            header.pack_end(
                &gtk::Button::builder()
                    .label(label)
                    .action_name(format!("batch.{name}"))
                    .build(),
            );
        }
        window.insert_action_group("batch", Some(&actions));
        let browser = Rc::clone(self);
        window.connect_close_request(move |_| browser.state.borrow().saving.into());
    }

    fn pending(&self) -> Vec<Job> {
        self.canvas.with_grid(|grid| {
            let Some(records) = grid.source::<Records>() else {
                return Vec::new();
            };
            let mut rows = BTreeMap::<RecordId, Fields>::new();
            for (cell, text) in grid.changes() {
                if let Column::Tag(field) = COLUMNS[cell.field.0] {
                    let values = if text.is_empty() {
                        Vec::new()
                    } else {
                        text.split(SEPARATOR).map(str::to_owned).collect()
                    };
                    rows.entry(cell.record).or_default().insert(field, values);
                }
            }
            rows.into_iter()
                .map(|(record, edits)| Job {
                    record,
                    path: records.path(record),
                    change: Change::new(records.metadata(record).expect("editable record"), edits),
                })
                .collect()
        })
    }

    // Reopening a folder can change record numbers. Never apply an old result to a new row.
    fn undo_jobs(&self) -> Option<Vec<Job>> {
        let mut state = self.state.borrow_mut();
        if state.undo.is_empty() {
            return Some(Vec::new());
        }
        self.canvas.with_grid(|grid| {
            grid.source::<Records>().and_then(|records| {
                let mut missing = HashMap::new();
                for job in &mut state.undo {
                    if job.record.0 >= records.progress().total
                        || records.path(job.record) != job.path
                    {
                        missing.insert(&job.path, &mut job.record);
                    }
                }
                for i in 0..records.progress().total {
                    if missing.is_empty() {
                        break;
                    }
                    let record = RecordId(i);
                    if let Some(slot) = missing.remove(&records.path(record)) {
                        *slot = record;
                    }
                }
                if !missing.is_empty()
                    || state
                        .undo
                        .iter()
                        .any(|job| records.metadata(job.record).is_none())
                {
                    return None;
                }
                Some(std::mem::take(&mut state.undo))
            })
        })
    }

    fn start_save(self: &Rc<Self>, undo: bool) {
        if self.state.borrow().saving {
            return;
        }
        if self.state.borrow().loading.is_some() {
            self.status
                .set_text("Wait for the folder to finish loading");
            return;
        }
        self.canvas.commit_edit();
        let jobs = if undo {
            let Some(jobs) = self.undo_jobs() else {
                self.status
                    .set_text("Reopen the folder containing all files from the last save");
                return;
            };
            jobs
        } else {
            self.pending()
        };
        if jobs.is_empty() {
            self.status.set_text(if undo {
                "No save to undo"
            } else {
                "No pending edits"
            });
            return;
        }
        let Some(content) = self.window().and_then(|window| window.child()) else {
            return;
        };
        self.state.borrow_mut().saving = true;
        content.set_sensitive(false);
        let browser = Rc::clone(self);
        glib::spawn_future_local(async move {
            if jobs.iter().any(|job| job.change.is_id3()) {
                let dialog = gtk::AlertDialog::builder()
                    .modal(true)
                    .message("Rewrite ID3 tags?")
                    .detail("Malformed or duplicate frames may be lost and dates normalized. Undo restores edited fields only. Other tags such as ID3v1 may still show old values.")
                    .buttons(["Cancel", if undo { "Undo Save" } else { "Save" }])
                    .default_button(0).cancel_button(0).build();
                if dialog.choose_future(browser.window().as_ref()).await != Ok(1) {
                    let mut state = browser.state.borrow_mut();
                    if undo {
                        state.undo = jobs;
                    }
                    state.saving = false;
                    drop(state);
                    content.set_sensitive(true);
                    browser.canvas.grab_focus();
                    return;
                }
            }
            browser.run_batch(jobs, undo).await;
            content.set_sensitive(true);
            browser.canvas.grab_focus();
        });
    }

    async fn run_batch(&self, jobs: Vec<Job>, undo: bool) {
        let total = jobs.len();
        let (sender, receiver) = mpsc::sync_channel(128);
        let worker = gio::spawn_blocking(move || {
            let mut counts = HashMap::new();
            for job in &jobs {
                *counts.entry(job.change.file_id()).or_insert(0usize) += 1;
            }
            for job in jobs {
                let result = if counts[&job.change.file_id()] > 1 {
                    Err("Multiple edited rows point to this file. Edit only one".into())
                } else {
                    std::panic::catch_unwind(|| job.change.save(&job.path))
                        .map_err(|_| "Metadata writer panicked".to_owned())
                        .and_then(|result| result.map_err(|error| error.to_string()))
                };
                if sender.send(Outcome { job, result }).is_err() {
                    break;
                }
            }
        });
        let mut next = Vec::new();
        let mut done = 0;
        let mut failed = 0;
        let verb = if undo { "Undoing" } else { "Saving" };
        let success = if undo { "Restored" } else { "Saved" };
        while done < total {
            self.status
                .set_text(&format!("{verb} {done} of {total} · {failed} failed"));
            glib::timeout_future(DELIVERY_INTERVAL).await;
            for Outcome { job, result } in receiver.try_iter().take(128) {
                done += 1;
                let record = job.record;
                let (message, data) = match result {
                    Ok((data, change)) => {
                        if !undo {
                            next.push(Job { change, ..job });
                        }
                        (success.to_owned(), Some(data))
                    }
                    Err(error) => {
                        failed += 1;
                        if undo {
                            next.push(job);
                        }
                        (format!("{verb} failed: {error}"), None)
                    }
                };
                self.canvas.with_grid(|grid| {
                    let refresh = data.is_some();
                    grid.update_source(|records: &mut Records| {
                        records.saved(record, message, data);
                    });
                    if refresh {
                        grid.reconcile(record);
                    }
                });
            }
            self.canvas.queue_draw();
        }
        worker.await.expect("save worker");
        {
            let mut state = self.state.borrow_mut();
            if undo || !next.is_empty() {
                state.undo = next;
            }
            state.saving = false;
        }
        self.status.set_text(&format!(
            "{success} {} of {total} · {failed} failed",
            done - failed
        ));
    }
}
