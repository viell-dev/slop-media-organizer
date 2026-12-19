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
    library::{Edited, FileId, Staged, Store},
    tags::{
        self, Custom, Field, Fields, Kept, KeptChanges, KeptValue, Metadata, Replaced, Writing,
        save::{Change, Loss, Ready},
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
    library: Option<(Edited, KeptChanges)>,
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
        let edited = |file| Edited {
            file,
            path: path.clone(),
            inodes: records.inodes(record).to_vec(),
        };
        let (edits, library) = split.map_or((edits, None), |split| {
            (split.file, file.map(|file| (edited(file), split.library)))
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

/// Write the file together with what only the library can keep. Neither changes unless both can, so
/// that the edits can be tried again as they were.
fn write_job(job: &Job, custom: &Custom, library: &mut Library) -> Outcome {
    let mut tags = None;
    let result = write(job, custom, library, &mut tags);
    Outcome {
        record: job.record,
        tags,
        result,
    }
}

/// `tags` gets the new tags of the file once it is written.
fn write(
    job: &Job,
    custom: &Custom,
    library: &mut Library,
    tags: &mut Option<Metadata>,
) -> Result<KeptChanges, String> {
    // A custom tag is called by its name, which only its definition knows.
    let describe = |error: tags::Error| error.describe(custom);
    let prepare = |change: &Change| {
        std::panic::catch_unwind(|| change.prepare(&job.path))
            .map_err(|_| "Metadata writer panicked".to_owned())
            .and_then(|ready| ready.map_err(describe))
    };
    let ready = job.change.as_ref().map(prepare).transpose()?;
    let kept = job.library.as_ref().filter(|(_, kept)| !kept.is_empty());
    let staged = kept.map(|(file, kept)| library.stage(file, kept));
    let staged = staged.transpose()?;
    let saved = ready.map(Ready::save).transpose();
    *tags = saved.map_err(describe)?;
    let committed = staged.map(Staged::commit).transpose();
    committed.map_err(|error| not_kept(&error))?;
    Ok(kept.map_or_else(KeptChanges::new, |(_, kept)| kept.clone()))
}

/// The library database, opened when the first file needs it.
struct Library {
    database: PathBuf,
    store: Option<Store>,
}

impl Library {
    fn stage(&mut self, file: &Edited, kept: &KeptChanges) -> Result<Staged<'_>, String> {
        let store = match &mut self.store {
            Some(store) => store,
            slot => {
                let store = Store::open(&self.database).map_err(|error| not_kept(&error))?;
                slot.insert(store)
            }
        };
        let staged = store.stage_kept(file, kept);
        staged.map_err(|error| not_kept(&error))
    }
}

fn not_kept(error: &slop_media_organizer::library::Error) -> String {
    format!("The library cannot keep what does not fit into the file: {error}")
}

#[cfg(test)]
mod tests {
    use std::{fs, num::NonZeroUsize, sync::atomic::AtomicBool};

    use slop_media_organizer::library::{Refresh, refresh};
    use tags::{
        Field::{Title, TrackNumber, TrackTotal},
        Kept,
    };

    use super::*;

    /// An MP3 file cannot hold a total without its number, so the library takes it when the number
    /// is cleared. Should the save fail, the total has to be where it was, as a second try would
    /// not find it anywhere else.
    #[test]
    fn a_save_changes_the_file_and_the_library_or_neither() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        fs::create_dir(&music).unwrap();
        let path = music.join("a.mp3");
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        fs::copy(fixtures.join("tone.mp3"), &path).unwrap();
        let custom = Custom::default();
        let text = |text: &str| vec![text.to_owned()];
        let numbers = Fields::from([(TrackNumber, text("3")), (TrackTotal, text("12"))]);
        tags::write(&path, &numbers, &custom).unwrap();

        let database = dir.path().join("library.sqlite3");
        let mut store = Store::open(&database).unwrap();
        let library = store.libraries().unwrap()[0].id;
        let index = |store: &mut Store| {
            let root = store.add_root(library, &music).unwrap().id;
            let stop = AtomicBool::new(false);
            let threads = NonZeroUsize::MIN;
            refresh(store, &Refresh::default(), threads, &stop, |_| true).unwrap();
            (root, store.entries().unwrap()[0].id)
        };
        let (root, file) = index(&mut store);
        let job = |file| {
            let data = tags::read(&path, &custom).unwrap();
            let file = Edited {
                file,
                path: path.clone(),
                inodes: vec![data.file_id.1],
            };
            let edits = Fields::from([(TrackNumber, Vec::new()), (Title, text("New"))]);
            let split = tags::split(&data, &edits, &Kept::default()).unwrap();
            Job {
                record: RecordId(0),
                path: path.clone(),
                change: Some(Change::new(&data, split.file, Writing::default())),
                library: Some((file, split.library)),
            }
        };
        let save = |job: &Job| {
            let mut library = Library {
                database: database.clone(),
                store: None,
            };
            write_job(job, &custom, &mut library)
        };
        let original = fs::read(&path).unwrap();
        let refused = |job: &Job, reason: &str| {
            let outcome = save(job);
            assert!(outcome.tags.is_none());
            let error = outcome.result.unwrap_err();
            assert!(error.contains(reason), "{error}");
            assert_eq!(fs::read(&path).unwrap(), original);
        };

        // The library cannot write.
        let database = rusqlite::Connection::open(&database).unwrap();
        let full = "CREATE TRIGGER full BEFORE INSERT ON kept
                    BEGIN SELECT RAISE(ABORT, 'disk full'); END";
        database.execute_batch(full).unwrap();
        refused(&job(file), "disk full");
        database.execute_batch("DROP TRIGGER full").unwrap();
        // Something else writes the file, before the editor reads it or after that.
        let late = job(file);
        let held = music.join("held");
        fs::rename(&path, &held).unwrap();
        fs::copy(&held, &path).unwrap();
        refused(&late, "");
        refused(&job(file), "does not know the file");
        assert_eq!(store.kept(&[file]).unwrap(), [(file, Kept::default())]);
        // The file has been removed from the library.
        store.remove_root(root, &[]).unwrap();
        refused(&job(file), "does not know the file");

        let (_, file) = index(&mut store);
        let outcome = save(&job(file));
        assert_eq!(outcome.result.unwrap().len(), 1);
        let written = tags::read(&path, &custom).unwrap().fields;
        assert_eq!(outcome.tags.unwrap().fields, written);
        assert_eq!(written[&Title], ["New"]);
        assert!(!written.contains_key(&TrackNumber) && !written.contains_key(&TrackTotal));
        let (_, kept) = &store.kept(&[file]).unwrap()[0];
        assert_eq!(kept.values(TrackTotal, &[""; 0]), Some(&text("12")[..]));
    }
}
