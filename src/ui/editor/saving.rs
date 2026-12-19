//! Snapshot pending cells on GTK's thread. Only owned file jobs cross to the worker.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::{Column, Records, cell_values},
    grid::{Grid, RecordId},
    tags::{self, Custom, Field, Fields, Metadata, Replaced, TagKind, save::Change},
};

use super::{
    DELIVERY_INTERVAL, Editor,
    conflicts::{self, Entry},
    count,
};

const BATCH_SIZE: usize = 128;

struct Outcome {
    record: RecordId,
    result: Result<Metadata, String>,
}

struct Job {
    record: RecordId,
    path: PathBuf,
    change: Change,
}

/// What to ask about before a save.
#[derive(Default)]
struct Losses {
    differs: Vec<Entry>,
    short: Vec<Entry>,
}

/// Add fields of other tags, with the names of those.
fn add_others<'a>(
    fields: &mut BTreeMap<Field, Vec<Replaced>>,
    others: impl Iterator<Item = (TagKind, Field, &'a Replaced)>,
) {
    for (kind, field, replaced) in others {
        let mut replaced = replaced.clone();
        replaced.key = format!("{} {}", kind.name(), replaced.key);
        fields.entry(field).or_default().push(replaced);
    }
}

impl Editor {
    pub(in crate::ui) fn install_save_actions(
        self: &Rc<Self>,
        window: &gtk::Window,
        header: &gtk::HeaderBar,
    ) {
        let actions = gio::SimpleActionGroup::new();
        let save = gio::SimpleAction::new("save", None);
        let editor = Rc::clone(self);
        save.connect_activate(move |_, _| editor.start_save());
        actions.add_action(&save);
        window.insert_action_group("batch", Some(&actions));
        header.pack_end(
            &gtk::Button::builder()
                .label("Save")
                .action_name("batch.save")
                .build(),
        );
        let cancel = gtk::Button::with_label("Cancel");
        cancel.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| window.close()
        ));
        header.pack_start(&cancel);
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
                if let Column::Tag(field) = records.columns().get(cell.field) {
                    let tag = records.metadata(cell.record).expect("editable record").tag;
                    let values = cell_values(tag, field, text, records.columns().custom());
                    rows.entry(cell.record).or_default().insert(field, values);
                }
            }
            rows.into_iter()
                .map(|(record, edits)| Job {
                    record,
                    path: records.path(record),
                    change: Change::new(
                        records.metadata(record).expect("editable record"),
                        edits,
                        self.writing,
                    ),
                })
                .collect()
        })
    }

    /// The edits that change what the user has not seen, and those that another tag of the file
    /// cannot hold, in the grid's order.
    fn losses(&self, jobs: &[Job]) -> Losses {
        self.canvas.with_grid(|grid| {
            let mut losses = Losses::default();
            let Some(records) = grid.source::<Records>() else {
                return losses;
            };
            let custom = records.columns().custom();
            let mut jobs: Vec<_> = jobs.iter().collect();
            jobs.sort_by_key(|job| grid.row_of(job.record));
            for job in jobs {
                let data = records.metadata(job.record).expect("editable record");
                let edits = job.change.edits();
                let conflicts = edits.keys().copied();
                let conflicts =
                    conflicts.filter(|field| tags::conflict(data.tag, &data.items, *field, custom));
                let mut differs: BTreeMap<_, _> = conflicts
                    .map(|field| {
                        let fields = tags::replaced(data.tag, &data.items, edits, field, custom);
                        (field, fields.unwrap_or_default())
                    })
                    .collect();
                add_others(&mut differs, job.change.differs());
                let mut short = BTreeMap::new();
                add_others(&mut short, job.change.short());
                for (entries, fields) in
                    [(&mut losses.differs, differs), (&mut losses.short, short)]
                {
                    entries.extend(fields.into_iter().map(|(field, fields)| Entry {
                        path: job.path.clone(),
                        tag: custom.name(field).to_owned(),
                        fields,
                    }));
                }
            }
            losses
        })
    }

    /// Ask about what saving would lose besides the values in view. Return whether to save.
    async fn confirm_losses(&self, jobs: &[Job], losses: Losses) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        let rewrites = jobs.iter().filter(|job| job.change.rewrites_id3()).count();
        if rewrites > 0 {
            let dialog = gtk::AlertDialog::builder()
                .modal(true)
                .message("Rewrite ID3 tags?")
                .detail(format!(
                    "{} an ID3v2.2 tag. Upgrading to ID3v2.4 can lose frames the editor cannot read.",
                    count(rewrites, "file has", "files have"),
                ))
                .buttons(["Cancel", "Save"])
                .default_button(0)
                .cancel_button(0)
                .build();
            if dialog.choose_future(Some(&window)).await != Ok(1) {
                return false;
            }
        }
        for (question, entries) in [
            (conflicts::DIFFERS, losses.differs),
            (conflicts::SHORT, losses.short),
        ] {
            if !entries.is_empty() && !conflicts::confirm(&window, &question, entries).await {
                return false;
            }
        }
        true
    }

    fn start_save(self: &Rc<Self>) {
        if self.state.borrow().saving {
            return;
        }
        let Some(window) = self.window() else {
            return;
        };
        if self.state.borrow().loading.is_some() {
            self.status.set_text("Wait for the files to finish loading");
            return;
        }
        if !self.canvas.commit_edit() {
            return;
        }
        let Some(content) = window.child() else {
            return;
        };
        self.canvas
            .discard_pastes(Some("Paste discarded because a save started"));
        let jobs = self.pending();
        if jobs.is_empty() {
            self.canvas.with_grid(Grid::finish_save);
            window.close();
            return;
        }
        let losses = self.losses(&jobs);
        self.state.borrow_mut().saving = true;
        content.set_sensitive(false);
        let editor = Rc::clone(self);
        glib::spawn_future_local(async move {
            if !editor.confirm_losses(&jobs, losses).await {
                editor.state.borrow_mut().saving = false;
                editor.status.set_text("Save cancelled");
                content.set_sensitive(true);
                editor.canvas.grab_focus();
                return;
            }
            let saved = editor.run_batch(jobs).await;
            editor.state.borrow_mut().saving = false;
            if saved {
                window.close();
            } else {
                content.set_sensitive(true);
                editor.canvas.grab_focus();
            }
        });
    }

    async fn run_batch(&self, jobs: Vec<Job>) -> bool {
        let total = jobs.len();
        let (sender, receiver) = mpsc::sync_channel(BATCH_SIZE);
        let custom = self.custom_tags.current();
        let worker = gio::spawn_blocking(move || write_jobs(&jobs, &custom, &sender));
        let mut done = 0;
        let mut failed = 0;
        'receive: while done < total {
            self.status
                .set_text(&format!("Saving {done} of {total} · {failed} failed"));
            glib::timeout_future(DELIVERY_INTERVAL).await;
            for _ in 0..BATCH_SIZE {
                let Outcome { record, result } = match receiver.try_recv() {
                    Ok(outcome) => outcome,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => break 'receive,
                };
                done += 1;
                let saved = result.is_ok();
                failed += usize::from(!saved);
                self.canvas.with_grid(|grid| {
                    grid.update_source(|records: &mut Records| records.saved(record, result));
                    if saved {
                        grid.mark_saved(record);
                    }
                });
            }
        }
        let interrupted = worker.await.is_err() || done != total;
        self.canvas.with_grid(Grid::finish_save);
        let succeeded = done - failed;
        let mut summary = format!("Saved {succeeded} of {total} · {failed} failed");
        if interrupted {
            summary.push_str(" · Worker stopped early. Reopen the files to check them");
        }
        self.status.set_text(&summary);
        !interrupted && failed == 0
    }
}

fn write_jobs(jobs: &[Job], custom: &Custom, sender: &mpsc::SyncSender<Outcome>) {
    let mut counts = HashMap::new();
    for job in jobs {
        *counts.entry(job.change.file_id()).or_insert(0usize) += 1;
    }
    for job in jobs {
        let duplicate = counts[&job.change.file_id()] > 1;
        if sender.send(write_job(job, custom, duplicate)).is_err() {
            break;
        }
    }
}

fn write_job(job: &Job, custom: &Custom, duplicate: bool) -> Outcome {
    let record = job.record;
    let result = if duplicate {
        Err("Multiple edited rows point to this file. Edit only one".into())
    } else {
        std::panic::catch_unwind(|| job.change.save(&job.path))
            .map_err(|_| "Metadata writer panicked".to_owned())
            // A custom tag is called by its name, which only its definition knows.
            .and_then(|result| result.map_err(|error| error.describe(custom)))
    };
    Outcome { record, result }
}
