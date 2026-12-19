//! Snapshot pending cells on GTK's thread. Only owned file jobs cross to the worker.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::{Column, Records, cell_values},
    grid::{Grid, RecordId},
    library::{FileId, Store},
    tags::{
        self, Custom, Field, Fields, Kept, KeptChanges, KeptValue, Metadata, Replaced, Writing,
        save::{Change, Loss},
    },
};

use super::{
    DELIVERY_INTERVAL, Editor,
    conflicts::{self, Entry},
    count,
};

const BATCH_SIZE: usize = 128;

struct Outcome {
    record: RecordId,
    /// The new tags, if the file was written.
    tags: Option<Metadata>,
    /// What the library keeps now, or why the edits were not saved.
    result: Result<KeptChanges, String>,
}

struct Job {
    record: RecordId,
    path: PathBuf,
    /// What changes in the file, if anything does.
    change: Option<Change>,
    /// What changes in the library, if it has the file.
    library: Option<(FileId, KeptChanges)>,
}

impl Job {
    /// Save the edits of a file for which the library has `kept`, if that has the file.
    fn new(
        records: &Records,
        record: RecordId,
        edits: Fields,
        file: Option<FileId>,
        writing: Writing,
    ) -> Self {
        let data = records.metadata(record).expect("editable record");
        let path = records.path(record);
        // Writing the file refuses a mistake, and says why.
        let split = records
            .kept(record)
            .and_then(|kept| tags::split(data, &edits, kept).ok());
        let (edits, library) = split.map_or((edits, None), |split| {
            (split.file, file.map(|file| (file, split.library)))
        });
        let change = (!edits.is_empty()).then(|| Change::new(data, edits, writing));
        Self {
            record,
            path,
            change,
            library,
        }
    }

    /// The values that the library gets and the file cannot hold, without those of fields for
    /// which it has some already or that no file has a place for.
    fn kept<'a>(&'a self, records: &'a Records) -> impl Iterator<Item = Entry> + 'a {
        let data = records.metadata(self.record).expect("editable record");
        let custom = records.columns().custom();
        let changes = self.library.iter().flat_map(|(_, changes)| changes);
        changes.filter_map(move |(&field, value)| {
            let KeptValue { values, in_file } = value.as_ref()?;
            let old = data.fields.get(&field).cloned().unwrap_or_default();
            let known = records
                .kept(self.record)
                .is_some_and(|kept: &Kept| kept.values(field, &old).is_some());
            if known || custom.is_unstored(field) {
                return None;
            }
            let mut fields = vec![Replaced {
                key: "Library".to_owned(),
                old: values.clone(),
                new: values.clone(),
            }];
            if !old.is_empty() || !in_file.is_empty() {
                fields.push(Replaced {
                    key: "File".to_owned(),
                    old,
                    new: in_file.clone(),
                });
            }
            Some(Entry {
                path: self.path.clone(),
                tag: custom.name(field).to_owned(),
                fields,
                reason: Some(tags::why_kept(data.tag, field, values, custom)),
            })
        })
    }
}

/// What to ask about before a save.
#[derive(Default)]
struct Losses {
    kept: Vec<Entry>,
    differs: Vec<Entry>,
    removed: Vec<Entry>,
    short: Vec<Entry>,
}

/// The questions about one file, one for each tag field.
fn entries<'a>(
    path: &Path,
    custom: &Custom,
    losses: impl Iterator<Item = Loss<'a>>,
) -> impl Iterator<Item = Entry> {
    let mut fields = BTreeMap::<Field, Vec<Replaced>>::new();
    for Loss { tag, field, key } in losses {
        let mut key = key.clone();
        if let Some(tag) = tag {
            key.key = format!("{} {}", tag.name(), key.key);
        }
        fields.entry(field).or_default().push(key);
    }
    fields.into_iter().map(|(field, fields)| Entry {
        path: path.to_owned(),
        tag: custom.name(field).to_owned(),
        fields,
        reason: None,
    })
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
            let files = &self.state.borrow().indexed;
            rows.into_iter()
                .map(|(record, edits)| {
                    let file = files[record.0 as usize];
                    Job::new(records, record, edits, file, self.writing)
                })
                .collect()
        })
    }

    /// The edits that only the library can keep, those that change or remove what the user has not
    /// seen, and those that another tag of the file cannot hold, in the grid's order.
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
                losses.kept.extend(job.kept(records));
                let Job { path, change, .. } = job;
                let Some(change) = change else {
                    continue;
                };
                let differs = entries(path, custom, change.differs());
                losses.differs.extend(differs);
                losses.short.extend(entries(path, custom, change.short()));
                let removed = change.removes().map(|(tag, lost)| Entry {
                    path: path.clone(),
                    tag: tag.name().to_owned(),
                    fields: lost.to_vec(),
                    reason: None,
                });
                losses.removed.extend(removed);
            }
            losses
        })
    }

    /// Ask about what saving would lose besides the values in view. Return whether to save.
    async fn confirm_losses(&self, jobs: &[Job], losses: Losses) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        let rewrites = jobs
            .iter()
            .filter_map(|job| job.change.as_ref())
            .filter(|change| change.rewrites_id3())
            .count();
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
            (conflicts::KEPT, losses.kept),
            (conflicts::DIFFERS, losses.differs),
            (conflicts::REMOVED, losses.removed),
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
        let database = self.custom_tags.database().to_owned();
        let worker = gio::spawn_blocking(move || write_jobs(&jobs, &custom, database, &sender));
        let mut done = 0;
        let mut failed = 0;
        'receive: while done < total {
            self.status
                .set_text(&format!("Saving {done} of {total} · {failed} failed"));
            glib::timeout_future(DELIVERY_INTERVAL).await;
            for _ in 0..BATCH_SIZE {
                let Outcome {
                    record,
                    tags,
                    result,
                } = match receiver.try_recv() {
                    Ok(outcome) => outcome,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => break 'receive,
                };
                done += 1;
                let saved = result.is_ok();
                failed += usize::from(!saved);
                self.canvas.with_grid(|grid| {
                    grid.update_source(|records: &mut Records| {
                        records.saved(record, tags, result);
                    });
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

fn write_jobs(
    jobs: &[Job],
    custom: &Custom,
    database: PathBuf,
    sender: &mpsc::SyncSender<Outcome>,
) {
    let file = |job: &Job| job.change.as_ref().map(Change::file_id);
    let mut counts = HashMap::new();
    for file in jobs.iter().filter_map(file) {
        *counts.entry(file).or_insert(0usize) += 1;
    }
    let mut library = Library {
        database,
        store: None,
    };
    for job in jobs {
        let duplicate = file(job).is_some_and(|file| counts[&file] > 1);
        let outcome = if duplicate {
            Outcome {
                record: job.record,
                tags: None,
                result: Err("Multiple edited rows point to this file. Edit only one".into()),
            }
        } else {
            write_job(job, custom, &mut library)
        };
        if sender.send(outcome).is_err() {
            break;
        }
    }
}

/// Write the file, and then what only the library can keep. Should that fail, the edits stay in
/// the editor to be tried again.
fn write_job(job: &Job, custom: &Custom, library: &mut Library) -> Outcome {
    let record = job.record;
    let failed = |tags, error| Outcome {
        record,
        tags,
        result: Err(error),
    };
    let kept = job.library.as_ref().filter(|(_, kept)| !kept.is_empty());
    let store = match kept.map(|(file, kept)| Ok((library.open()?, file, kept))) {
        Some(Err(error)) => return failed(None, error),
        Some(Ok(store)) => Some(store),
        None => None,
    };
    let tags = match job.change.as_ref().map(|change| write(change, job, custom)) {
        Some(Err(error)) => return failed(None, error),
        Some(Ok(tags)) => Some(tags),
        None => None,
    };
    let Some((store, file, kept)) = store else {
        let result = Ok(KeptChanges::new());
        return Outcome {
            record,
            tags,
            result,
        };
    };
    match store.keep(*file, kept) {
        Ok(()) => Outcome {
            record,
            tags,
            result: Ok(kept.clone()),
        },
        Err(error) => failed(tags, not_kept(&error)),
    }
}

fn write(change: &Change, job: &Job, custom: &Custom) -> Result<Metadata, String> {
    std::panic::catch_unwind(|| change.save(&job.path))
        .map_err(|_| "Metadata writer panicked".to_owned())
        // A custom tag is called by its name, which only its definition knows.
        .and_then(|result| result.map_err(|error| error.describe(custom)))
}

/// The library database, opened when the first file needs it.
struct Library {
    database: PathBuf,
    store: Option<Store>,
}

impl Library {
    fn open(&mut self) -> Result<&mut Store, String> {
        match &mut self.store {
            Some(store) => Ok(store),
            slot => {
                let store = Store::open(&self.database).map_err(|error| not_kept(&error))?;
                Ok(slot.insert(store))
            }
        }
    }
}

fn not_kept(error: &slop_media_organizer::library::Error) -> String {
    format!("The library cannot keep what does not fit into the file: {error}")
}
