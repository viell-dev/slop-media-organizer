//! Snapshot pending cells on GTK's thread. Only owned file jobs cross to the worker.

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::{COLUMNS, Column, Records, cell_values},
    grid::RecordId,
    tags::{Fields, Metadata, save::Change},
};

use super::{Browser, DELIVERY_INTERVAL};

mod rename;

const BATCH_SIZE: usize = 128;

struct Outcome {
    record: RecordId,
    data: Option<Metadata>,
    renamed: Option<PathBuf>,
    error: Option<String>,
    next: Option<Job>,
    irreversible: bool,
}

pub(super) struct Job {
    record: RecordId,
    path: PathBuf,
    change: Change,
    target: Option<PathBuf>,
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
        window.connect_close_request(move |window| {
            if browser.state.borrow().saving {
                browser
                    .status
                    .set_text("Wait for the current batch to finish before closing");
                return glib::Propagation::Stop;
            }
            browser.canvas.commit_edit();
            if browser.canvas.pending_edits() == 0 {
                return glib::Propagation::Proceed;
            }
            let browser = Rc::clone(&browser);
            let window = window.clone();
            glib::spawn_future_local(async move {
                if browser.confirm_discard().await {
                    window.destroy();
                }
            });
            glib::Propagation::Stop
        });
    }

    fn pending(&self) -> Vec<Job> {
        self.canvas.with_grid(|grid| {
            let Some(records) = grid.source::<Records>() else {
                return Vec::new();
            };
            let mut rows = BTreeMap::<RecordId, (Fields, Option<PathBuf>)>::new();
            for (cell, text) in grid.changes() {
                let row = rows.entry(cell.record).or_default();
                if COLUMNS[cell.field.0] == Column::FileName {
                    row.1 = Some(records.path(cell.record).with_file_name(text));
                } else if let Column::Tag(field) = COLUMNS[cell.field.0] {
                    let tag = records.metadata(cell.record).expect("editable record").tag;
                    let values = cell_values(tag, field, text);
                    row.0.insert(field, values);
                }
            }
            rows.into_iter()
                .map(|(record, (edits, target))| Job {
                    target,
                    record,
                    path: records.path(record),
                    change: Change::new(records.metadata(record).expect("editable record"), edits),
                })
                .collect()
        })
    }

    // Reopening a folder can change record numbers. Never apply an old result to a new row.
    fn undo_jobs(&self) -> Vec<Job> {
        let mut state = self.state.borrow_mut();
        if state.undo.is_empty() {
            return Vec::new();
        }
        self.canvas.with_grid(|grid| {
            let Some(records) = grid.source::<Records>() else {
                return Vec::new();
            };
            let total = records.progress().total;
            let listed = |job: &Job| job.record.0 < total && records.path(job.record) == job.path;
            let mut missing: HashMap<_, _> = state
                .undo
                .iter_mut()
                .filter(|job| !listed(job))
                .map(|job| (&job.path, &mut job.record))
                .collect();
            for i in 0..total {
                if missing.is_empty() {
                    break;
                }
                let record = RecordId(i);
                if let Some(slot) = missing.remove(&records.path(record)) {
                    *slot = record;
                }
            }
            let (ready, retry) = state
                .undo
                .drain(..)
                .partition(|job| listed(job) && records.metadata(job.record).is_some());
            state.undo = retry;
            ready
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
        let Some(content) = self.window().and_then(|window| window.child()) else {
            return;
        };
        let jobs = if undo {
            self.undo_jobs()
        } else {
            self.pending()
        };
        if jobs.is_empty() {
            self.status.set_text(if !undo {
                "No pending edits"
            } else if self.state.borrow().undo.is_empty() {
                "No save to undo"
            } else {
                "Undo failed. Reopen the folder containing the missing or unreadable files"
            });
            return;
        }
        self.state.borrow_mut().saving = true;
        content.set_sensitive(false);
        let browser = Rc::clone(self);
        glib::spawn_future_local(async move {
            if jobs
                .iter()
                .any(|job| job.change.has_edits() && job.change.is_id3())
            {
                let dialog = gtk::AlertDialog::builder()
                    .modal(true)
                    .message("Rewrite ID3 tags?")
                    .detail(concat!(
                        "Malformed or duplicate frames may be lost and dates may lose precision. ",
                        "Undo restores editable values only. Other tags such as ID3v1 ",
                        "may still show old values."
                    ))
                    .buttons(["Cancel", if undo { "Undo Save" } else { "Save" }])
                    .default_button(0)
                    .cancel_button(0)
                    .build();
                if dialog.choose_future(browser.window().as_ref()).await != Ok(1) {
                    let mut state = browser.state.borrow_mut();
                    if undo {
                        state.undo.extend(jobs);
                    }
                    state.saving = false;
                    drop(state);
                    browser.status.set_text(if undo {
                        "Undo Save cancelled"
                    } else {
                        "Save cancelled"
                    });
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
        let missing = if undo {
            self.state.borrow().undo.len()
        } else {
            0
        };
        let total = jobs.len() + missing;
        let (sender, receiver) = mpsc::sync_channel(BATCH_SIZE);
        let worker = gio::spawn_blocking(move || write_jobs(jobs, undo, &sender));
        let mut next = Vec::new();
        let mut done = missing;
        let mut failed = missing;
        let mut irreversible = 0;
        let mut wrote = false;
        let verb = if undo { "Undoing" } else { "Saving" };
        let success = if undo { "Restored" } else { "Saved" };
        'receive: while done < total {
            self.status
                .set_text(&format!("{verb} {done} of {total} · {failed} failed"));
            glib::timeout_future(DELIVERY_INTERVAL).await;
            for _ in 0..BATCH_SIZE {
                let Outcome {
                    record,
                    data,
                    renamed,
                    error,
                    next: follow_up,
                    irreversible: lost,
                } = match receiver.try_recv() {
                    Ok(outcome) => outcome,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.canvas.queue_draw();
                        break 'receive;
                    }
                };
                done += 1;
                let refresh = data.is_some() || renamed.is_some();
                wrote |= refresh;
                next.extend(follow_up);
                let mut message = if let Some(error) = error {
                    failed += 1;
                    if data.is_some() {
                        let tags = if undo { "restored" } else { "saved" };
                        format!("Tags {tags}. Rename failed: {error}")
                    } else {
                        format!("{verb} failed: {error}")
                    }
                } else {
                    success.to_owned()
                };
                if lost {
                    irreversible += 1;
                    message.push_str(". Undo Save cannot restore this file's previous values");
                }
                self.canvas.with_grid(|grid| {
                    grid.update_source(|records: &mut Records| {
                        if let Some(path) = renamed {
                            records.renamed(record, &path);
                        }
                        records.saved(record, message, data);
                    });
                    if refresh {
                        grid.reconcile(record);
                    }
                });
            }
            self.canvas.queue_draw();
        }
        let interrupted = worker.await.is_err() || done != total;
        let succeeded = done - failed;
        {
            let mut state = self.state.borrow_mut();
            if undo {
                state.undo.extend(next);
            } else if wrote {
                state.undo = next;
            }
            state.saving = false;
        }
        let mut summary = format!("{success} {succeeded} of {total} · {failed} failed");
        if missing > 0 {
            let files = super::count(
                missing,
                "missing or unreadable file",
                "missing or unreadable files",
            );
            let _ = write!(summary, " · Reopen the folder for {files}");
        }
        if irreversible > 0 {
            let _ = write!(summary, " · {irreversible} cannot be undone");
        }
        if interrupted {
            summary.push_str(" · Worker stopped early. Reopen the folder to check files");
        }
        self.status.set_text(&summary);
    }
}

fn write_jobs(jobs: Vec<Job>, undo: bool, sender: &mpsc::SyncSender<Outcome>) {
    let mut counts = HashMap::new();
    for job in &jobs {
        *counts.entry(job.change.file_id()).or_insert(0usize) += 1;
    }
    let conflicts = rename::conflicts(&jobs);
    for job in jobs {
        let duplicate = counts[&job.change.file_id()] > 1;
        let conflict = conflicts.contains(&job.record);
        if sender
            .send(write_job(job, undo, duplicate, conflict))
            .is_err()
        {
            break;
        }
    }
}

fn write_job(mut job: Job, undo: bool, duplicate: bool, conflict: bool) -> Outcome {
    let mut outcome = Outcome {
        record: job.record,
        data: None,
        renamed: None,
        error: None,
        next: None,
        irreversible: false,
    };
    if duplicate {
        outcome.error = Some("Multiple edited rows point to this file. Edit only one".into());
        outcome.next = undo.then_some(job);
        return outcome;
    }

    // After replacement, even a rename-only retry must use the new inode.
    let mut inverse = None;
    if job.change.has_edits() {
        let result = std::panic::catch_unwind(|| job.change.save(&job.path))
            .map_err(|_| "Metadata writer panicked".to_owned())
            .and_then(|result| result.map_err(|error| error.to_string()));
        match result {
            Err(error) => {
                outcome.error = Some(error);
                outcome.next = undo.then_some(job);
                return outcome;
            }
            Ok((data, previous)) => {
                if job.target.is_some() {
                    job.change = Change::new(&data, Fields::new());
                }
                outcome.data = Some(data);
                outcome.irreversible = !undo && previous.is_none();
                inverse = previous;
            }
        }
    }
    if let Some(target) = &mut job.target {
        let result = if conflict {
            Err("Conflicting names in this batch".into())
        } else {
            slop_media_organizer::folder::rename::move_file(&job.path, target, job.change.file_id())
                .map_err(|e| e.to_string())
        };
        match result {
            Ok(()) => {
                outcome.renamed = Some(target.clone());
                std::mem::swap(&mut job.path, target);
            }
            Err(error) => {
                outcome.error = Some(error);
                if undo {
                    outcome.next = Some(job);
                    return outcome;
                }
                job.target = None;
            }
        }
    }
    if !undo && (inverse.is_some() || job.target.is_some()) {
        if let Some(change) = inverse {
            job.change = change;
        }
        outcome.next = Some(job);
    }
    outcome
}

#[cfg(test)]
mod tests;
