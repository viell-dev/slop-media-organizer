//! Snapshot pending cells on GTK's thread. Only owned file jobs cross to the worker.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    fmt::Write,
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::{COLUMNS, Column, Records, cell_values},
    grid::{Grid, RecordId},
    tags::{Fields, Metadata, save::Change},
};

use super::{DELIVERY_INTERVAL, Editor, count};

const BATCH_SIZE: usize = 128;

struct WrittenTags {
    data: Metadata,
    irreversible: bool,
}

struct Outcome {
    record: RecordId,
    result: Result<WrittenTags, String>,
    // Save builds the inverse of completed work. Undo keeps only work still to retry.
    next: Option<Job>,
}

pub(super) struct Job {
    record: RecordId,
    path: PathBuf,
    change: Change,
}

/// What Undo Save would restore: the inverse of the session's last save, less what has been
/// undone. The library and each editor share it, so closing an editor keeps it.
#[derive(Clone, Default)]
pub(in crate::ui) struct UndoHistory(Rc<RefCell<Vec<Job>>>);

impl UndoHistory {
    /// Whether there is a save to undo.
    pub(in crate::ui) fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// The files whose earlier values Undo Save would restore.
    pub(in crate::ui) fn paths(&self) -> Vec<PathBuf> {
        self.0.borrow().iter().map(|job| job.path.clone()).collect()
    }
}

impl Editor {
    pub(in crate::ui) fn install_save_actions(
        self: &Rc<Self>,
        window: &gtk::Window,
        header: &gtk::HeaderBar,
    ) {
        let actions = gio::SimpleActionGroup::new();
        for (name, label, undo) in [("save", "Save", false), ("undo", "Undo Save", true)] {
            let action = gio::SimpleAction::new(name, None);
            let editor = Rc::clone(self);
            action.connect_activate(move |_, _| editor.start_save(undo));
            actions.add_action(&action);
            header.pack_end(
                &gtk::Button::builder()
                    .label(label)
                    .action_name(format!("batch.{name}"))
                    .build(),
            );
        }
        window.insert_action_group("batch", Some(&actions));
        let editor = Rc::clone(self);
        window.connect_close_request(move |window| {
            if editor.state.borrow().saving {
                editor
                    .status
                    .set_text("Wait for the current batch to finish before closing");
                return glib::Propagation::Stop;
            }
            editor.canvas.commit_edit();
            if editor.canvas.pending_edits() == 0 {
                editor.closing();
                return glib::Propagation::Proceed;
            }
            let editor = Rc::clone(&editor);
            let window = window.clone();
            glib::spawn_future_local(async move {
                if editor.confirm_discard().await {
                    editor.closing();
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
            let mut rows = BTreeMap::<RecordId, Fields>::new();
            for (cell, text) in grid.changes() {
                if let Column::Tag(field) = COLUMNS[cell.field.0] {
                    let tag = records.metadata(cell.record).expect("editable record").tag;
                    let values = cell_values(tag, field, text);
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

    // Another editor can have other record numbers. Never apply an old result to a new row.
    fn undo_jobs(&self) -> Vec<Job> {
        let mut undo = self.undo.0.borrow_mut();
        if undo.is_empty() {
            return Vec::new();
        }
        self.canvas.with_grid(|grid| {
            let Some(records) = grid.source::<Records>() else {
                return Vec::new();
            };
            let total = records.progress().total;
            let listed = |job: &Job| job.record.0 < total && records.path(job.record) == job.path;
            let mut missing: HashMap<_, _> = undo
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
            let (ready, retry) = undo
                .drain(..)
                .partition(|job| listed(job) && records.metadata(job.record).is_some());
            *undo = retry;
            ready
        })
    }

    fn start_save(self: &Rc<Self>, undo: bool) {
        if self.state.borrow().saving {
            return;
        }
        if self.state.borrow().loading.is_some() {
            self.status.set_text("Wait for the files to finish loading");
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
            if !undo {
                self.canvas.with_grid(Grid::finish_save);
            }
            self.status.set_text(if !undo {
                "No pending edits"
            } else if self.undo.0.borrow().is_empty() {
                "No save to undo"
            } else {
                "The files from the last save are not open here or could not be read. \
                 Close the editor and choose Undo Last Save in the library"
            });
            return;
        }
        self.state.borrow_mut().saving = true;
        content.set_sensitive(false);
        let editor = Rc::clone(self);
        glib::spawn_future_local(async move {
            let rewrites = jobs.iter().filter(|job| job.change.rewrites_id3()).count();
            if rewrites > 0 {
                let dialog = gtk::AlertDialog::builder()
                    .modal(true)
                    .message("Rewrite ID3 tags?")
                    .detail(format!(
                        "{} an ID3v2.2 tag, or an ID3 tag in a WAV or AIFF file. The editor writes \
                         such tags anew. This can lose data it cannot read, and undo restores \
                         editable values only.",
                        count(rewrites, "file has", "files have"),
                    ))
                    .buttons(["Cancel", if undo { "Undo Save" } else { "Save" }])
                    .default_button(0)
                    .cancel_button(0)
                    .build();
                if dialog.choose_future(editor.window().as_ref()).await != Ok(1) {
                    if undo {
                        editor.undo.0.borrow_mut().extend(jobs);
                    }
                    editor.state.borrow_mut().saving = false;
                    editor.status.set_text(if undo {
                        "Undo Save cancelled"
                    } else {
                        "Save cancelled"
                    });
                    content.set_sensitive(true);
                    editor.canvas.grab_focus();
                    return;
                }
            }
            editor.run_batch(jobs, undo).await;
            content.set_sensitive(true);
            editor.canvas.grab_focus();
        });
    }

    async fn run_batch(&self, jobs: Vec<Job>, undo: bool) {
        let missing = if undo { self.undo.0.borrow().len() } else { 0 };
        let total = jobs.len() + missing;
        let (sender, receiver) = mpsc::sync_channel(BATCH_SIZE);
        let worker = gio::spawn_blocking(move || write_jobs(jobs, undo, &sender));
        let mut next = Vec::new();
        let mut done = missing;
        let mut failed = missing;
        let mut unrecoverable = 0;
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
                let data = match result {
                    Ok(WrittenTags { data, irreversible }) => {
                        wrote = true;
                        if irreversible {
                            unrecoverable += 1;
                            message
                                .push_str(". Undo Save cannot restore this file's previous values");
                        }
                        Some(data)
                    }
                    Err(error) => {
                        failed += 1;
                        message = format!("{verb} failed: {error}");
                        None
                    }
                };
                let refresh = data.is_some();
                self.canvas.with_grid(|grid| {
                    grid.update_source(|records: &mut Records| {
                        records.saved(record, message, data, undo);
                    });
                    if refresh {
                        grid.reconcile(record);
                    }
                });
            }
            self.canvas.queue_draw();
        }
        let interrupted = worker.await.is_err() || done != total;
        if !undo {
            self.canvas.with_grid(Grid::finish_save);
        }
        let succeeded = done - failed;
        if undo {
            self.undo.0.borrow_mut().extend(next);
        } else if wrote {
            *self.undo.0.borrow_mut() = next;
        }
        self.state.borrow_mut().saving = false;
        let mut summary = format!("{success} {succeeded} of {total} · {failed} failed");
        append_limits(&mut summary, missing, unrecoverable, interrupted);
        self.status.set_text(&summary);
    }
}

fn append_limits(summary: &mut String, missing: usize, unrecoverable: usize, interrupted: bool) {
    if missing > 0 {
        let files = count(missing, "file is", "files are");
        let _ = write!(
            summary,
            " · {files} not open here or could not be read. Use Undo Last Save in the library"
        );
    }
    if unrecoverable > 0 {
        let _ = write!(summary, " · {unrecoverable} cannot be undone");
    }
    if interrupted {
        summary.push_str(" · Worker stopped early. Reopen the files to check them");
    }
}

fn write_jobs(jobs: Vec<Job>, undo: bool, sender: &mpsc::SyncSender<Outcome>) {
    let mut counts = HashMap::new();
    for job in &jobs {
        *counts.entry(job.change.file_id()).or_insert(0usize) += 1;
    }
    for job in jobs {
        let duplicate = counts[&job.change.file_id()] > 1;
        if sender.send(write_job(job, undo, duplicate)).is_err() {
            break;
        }
    }
}

fn write_job(job: Job, undo: bool, duplicate: bool) -> Outcome {
    let record = job.record;
    let result = if duplicate {
        Err("Multiple edited rows point to this file. Edit only one".into())
    } else {
        std::panic::catch_unwind(|| job.change.save(&job.path))
            .map_err(|_| "Metadata writer panicked".to_owned())
            .and_then(|result| result.map_err(|error| error.to_string()))
    };
    match result {
        Err(error) => Outcome {
            record,
            result: Err(error),
            next: undo.then_some(job),
        },
        Ok((data, inverse)) => Outcome {
            record,
            result: Ok(WrittenTags {
                data,
                irreversible: !undo && inverse.is_none(),
            }),
            next: inverse
                .filter(|_| !undo)
                .map(|change| Job { change, ..job }),
        },
    }
}
