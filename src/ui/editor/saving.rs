//! Snapshot pending cells on GTK's thread. Only owned file jobs cross to the worker.

use std::{collections::HashMap, path::PathBuf, rc::Rc, sync::mpsc};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::Records,
    grid::{Grid, RecordId},
    library::{Edited, FileId, Staged, Store},
    tags::{
        self, Custom, Divided, Fields, KeptChanges, Metadata, Writing,
        save::{Change, Ready},
    },
};

use super::{DELIVERY_INTERVAL, Editor};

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
    /// What changes in the file, if anything does, or why the edits cannot be saved.
    change: Result<Option<Change>, String>,
    /// What changes in the library, if it has the file.
    library: Option<(Edited, KeptChanges)>,
}

impl Job {
    /// Save the edits of a file for which the library has `kept`, if that has the file.
    fn new(
        records: &Records,
        record: RecordId,
        edits: &Fields,
        file: Option<FileId>,
        writing: Writing,
    ) -> Self {
        let data = records.metadata(record).expect("editable record");
        let path = records.path(record);
        let edited = |file| Edited {
            file,
            path: path.clone(),
            inodes: records.inodes(record).to_vec(),
        };
        let (change, library) = match records.divide(record, edits) {
            Ok(Divided {
                file: edits,
                library,
            }) => {
                let change = (!edits.is_empty()).then(|| Change::new(data, edits, writing));
                (Ok(change), file.map(|file| (edited(file), library)))
            }
            Err(error) => (Err(error.describe(records.columns().custom())), None),
        };
        Self {
            record,
            path,
            change,
            library,
        }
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
            let files = &self.state.borrow().indexed;
            let edits = records.edits(grid.changes());
            let jobs = edits.into_iter().map(|(record, edits)| {
                let file = files[record.0 as usize];
                Job::new(records, record, &edits, file, self.writing)
            });
            jobs.collect()
        })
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
        self.state.borrow_mut().saving = true;
        content.set_sensitive(false);
        let editor = Rc::clone(self);
        glib::spawn_future_local(async move {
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
    let file = |job: &Job| job.change.as_ref().ok()?.as_ref().map(Change::file_id);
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
    let change = job.change.as_ref().map_err(Clone::clone)?.as_ref();
    let ready = change.map(prepare).transpose()?;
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
    use std::{fs, num::NonZeroUsize, path::Path, sync::atomic::AtomicBool};

    use slop_media_organizer::{
        library::{Refresh, refresh},
        tags::{
            Field::{Title, TrackNumber, TrackTotal},
            Kept,
        },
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
            let split = tags::divide(&data, &edits, Some(&Kept::default())).unwrap();
            Job {
                record: RecordId(0),
                path: path.clone(),
                change: Ok(Some(Change::new(&data, split.file, Writing::default()))),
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
