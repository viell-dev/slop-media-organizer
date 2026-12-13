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

#[derive(Default)]
struct Pending {
    edits: Fields,
    target: Option<PathBuf>,
}

struct WrittenTags {
    data: Metadata,
    irreversible: bool,
}

enum ResultKind {
    Failed(String),
    Tags(WrittenTags),
    Renamed {
        path: PathBuf,
        tags: Option<WrittenTags>,
    },
    Partial {
        tags: WrittenTags,
        error: String,
    },
}

struct Outcome {
    record: RecordId,
    result: ResultKind,
    // Save builds the inverse of completed work. Undo keeps only work still to retry.
    next: Option<Job>,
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
            let mut rows = BTreeMap::<RecordId, Pending>::new();
            for (cell, text) in grid.changes() {
                let row = rows.entry(cell.record).or_default();
                if COLUMNS[cell.field.0] == Column::FileName {
                    row.target = Some(records.path(cell.record).with_file_name(text));
                } else if let Column::Tag(field) = COLUMNS[cell.field.0] {
                    let tag = records.metadata(cell.record).expect("editable record").tag;
                    let values = cell_values(tag, field, text);
                    row.edits.insert(field, values);
                }
            }
            rows.into_iter()
                .map(|(record, Pending { edits, target })| Job {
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
        let mut partial = 0;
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
                    result,
                    next: follow_up,
                } = match receiver.try_recv() {
                    Ok(outcome) => outcome,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.canvas.queue_draw();
                        break 'receive;
                    }
                };
                done += 1;
                next.extend(follow_up);
                let mut message = success.to_owned();
                let mut renamed = None;
                let tags = match result {
                    ResultKind::Failed(error) => {
                        failed += 1;
                        message = format!("{verb} failed: {error}");
                        None
                    }
                    ResultKind::Partial { tags, error } => {
                        partial += 1;
                        let action = if undo { "restored" } else { "saved" };
                        message = format!("Tags {action}. Rename failed: {error}");
                        Some(tags)
                    }
                    ResultKind::Tags(tags) => Some(tags),
                    ResultKind::Renamed { path, tags } => {
                        renamed = Some(path);
                        tags
                    }
                };
                let refresh = tags.is_some() || renamed.is_some();
                wrote |= refresh;
                if tags.as_ref().is_some_and(|tags| tags.irreversible) {
                    irreversible += 1;
                    message.push_str(". Undo Save cannot restore this file's previous values");
                }
                let data = tags.map(|tags| tags.data);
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
        let succeeded = done - failed - partial;
        {
            let mut state = self.state.borrow_mut();
            if undo {
                state.undo.extend(next);
            } else if wrote {
                state.undo = next;
            }
            state.saving = false;
        }
        let mut summary = if partial == 0 {
            format!("{success} {succeeded} of {total} · {failed} failed")
        } else {
            let action = if undo { "restored" } else { "saved" };
            format!(
                "{succeeded} fully {action} · {partial} partial (tags {action}, rename failed) · {failed} failed"
            )
        };
        append_limits(&mut summary, missing, irreversible, interrupted);
        self.status.set_text(&summary);
    }
}

fn append_limits(summary: &mut String, missing: usize, irreversible: usize, interrupted: bool) {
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

fn write_job(job: Job, undo: bool, duplicate: bool, conflict: bool) -> Outcome {
    let record = job.record;
    let failed = |job, error| Outcome {
        record,
        result: ResultKind::Failed(error),
        next: undo.then_some(job),
    };
    if duplicate {
        return failed(
            job,
            "Multiple edited rows point to this file. Edit only one".into(),
        );
    }
    let (tags, inverse) = if job.change.has_edits() {
        let result = std::panic::catch_unwind(|| job.change.save(&job.path))
            .map_err(|_| "Metadata writer panicked".to_owned())
            .and_then(|result| result.map_err(|error| error.to_string()));
        match result {
            Err(error) => return failed(job, error),
            Ok((data, previous)) => (
                Some(WrittenTags {
                    data,
                    irreversible: !undo && previous.is_none(),
                }),
                previous,
            ),
        }
    } else {
        (None, None)
    };
    let undo_tags = |path, inverse: Option<Change>| {
        inverse.map(|change| Job {
            record,
            path,
            change,
            target: None,
        })
    };
    let Some(target) = &job.target else {
        return Outcome {
            record,
            result: ResultKind::Tags(tags.expect("a job changes tags or name")),
            next: if undo {
                None
            } else {
                undo_tags(job.path, inverse)
            },
        };
    };
    // Tag replacement creates a new inode. A retry must use it without rewriting tags.
    let id = tags
        .as_ref()
        .map_or_else(|| job.change.file_id(), |tags| tags.data.file_id);
    let result = if conflict {
        Err("Conflicting names in this batch".into())
    } else {
        slop_media_organizer::folder::rename::move_file(&job.path, target, id)
            .map_err(|e| e.to_string())
    };
    if let Err(error) = result {
        let Some(tags) = tags else {
            return failed(job, error);
        };
        let next = if undo {
            Some(Job {
                change: Change::new(&tags.data, Fields::new()),
                ..job
            })
        } else {
            undo_tags(job.path, inverse)
        };
        return Outcome {
            record,
            result: ResultKind::Partial { tags, error },
            next,
        };
    }
    // An inverse starts at the new name and restores the old one, even if the
    // previous tags cannot be restored.
    let next = (!undo).then(|| Job {
        record,
        path: target.clone(),
        target: Some(job.path),
        change: inverse.unwrap_or_else(|| match &tags {
            Some(tags) => Change::new(&tags.data, Fields::new()),
            None => job.change,
        }),
    });
    Outcome {
        record,
        result: ResultKind::Renamed {
            path: target.clone(),
            tags,
        },
        next,
    }
}

#[cfg(test)]
mod tests;
