//! Snapshot pending cells on GTK's thread. Only owned file jobs cross to the worker.

use std::{
    collections::HashMap,
    mem,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::Records,
    grid::{Grid, RecordId},
    library::{Edited, FileId, Staged, Store},
    tags::{
        self, Custom, Fields, KeptChanges, Metadata,
        save::{Change, Ready},
    },
};

use super::{super::View, DELIVERY_INTERVAL, Editor, Work, gain};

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
    /// Whether the user has edited the file. The settings can change others as well.
    edited: bool,
    /// What changes in the file, if anything does, or why the edits cannot be saved.
    change: Result<Option<Change>, String>,
    /// What changes in the library, if it has the file.
    library: Option<(Edited, KeptChanges)>,
}

impl Job {
    /// Save the edits of a file for which the library has `kept`, if that has the file.
    fn new(records: &Records, record: RecordId, edits: &Fields, file: Option<FileId>) -> Self {
        let data = records.metadata(record).expect("editable record");
        let path = records.path(record);
        let edited = |file| Edited {
            file,
            path: path.clone(),
            inodes: records.inodes(record).to_vec(),
        };
        let (change, library) = match records.plan(record, edits) {
            Ok(mut plan) => {
                let library = file.map(|file| (edited(file), mem::take(&mut plan.library)));
                let change = plan.writes().then(|| Change::new(data, plan));
                (Ok(change), library)
            }
            Err(error) => (Err(error.describe(records.columns().custom())), None),
        };
        Self {
            record,
            path,
            edited: !edits.is_empty(),
            change,
            library,
        }
    }
}

impl Editor {
    /// Add what the editor has beside the commands of its grid.
    pub(super) fn install_actions(self: &Rc<Self>, window: &gtk::Window, view: &View) {
        let actions = gio::SimpleActionGroup::new();
        let editor = Rc::downgrade(self);
        self.save.connect_activate(move |_, _| {
            if let Some(editor) = editor.upgrade() {
                editor.start_save();
            }
        });
        actions.add_action(&self.save);
        let editor = Rc::downgrade(self);
        actions.add_action(&gain::action(move |calculation| {
            if let Some(editor) = editor.upgrade() {
                editor.calculate_selected(calculation);
            }
        }));
        let calculations = gio::Menu::new();
        gain::append_menu(&calculations, "batch.calculate-replaygain");
        // After the other commands that fill in tags.
        view.more.insert_section(2, None, &calculations);
        window.insert_action_group("batch", Some(&actions));
        let footer = &view.footer;
        footer.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        footer.append(&self.cancel);
        footer.append(
            &gtk::Button::builder()
                .label("Save")
                .action_name("batch.save")
                .build(),
        );
        let editor = Rc::downgrade(self);
        self.cancel.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |cancel| {
                let editor = editor.upgrade();
                let editor = editor.as_ref().map(|editor| editor.state.borrow());
                if let Some(work) = editor.as_ref().and_then(|state| state.work.as_ref()) {
                    work.stop.store(true, Ordering::Relaxed);
                    cancel.set_sensitive(false);
                    return;
                }
                drop(editor);
                window.close();
            }
        ));
        let editor = Rc::clone(self);
        window.connect_close_request(move |window| {
            if let Some(work) = &editor.state.borrow().work {
                let name = work.name;
                editor.status.set_text(&format!(
                    "Wait for the {name} to finish, or stop it, before closing"
                ));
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

    /// What a save does: first to the files with edits, then to the others that it changes.
    fn pending(&self) -> Vec<Job> {
        self.canvas.with_grid(|grid| {
            let Some(records) = grid.source::<Records>() else {
                return Vec::new();
            };
            let files = &self.state.borrow().indexed;
            records.review(grid.changes());
            let edits = records.edits(grid.changes()).into_iter();
            let others = records.others().into_iter();
            let others = others.map(|record| (record, Fields::new()));
            let jobs = edits.chain(others).map(|(record, edits)| {
                let file = files[record.0 as usize];
                Job::new(records, record, &edits, file)
            });
            jobs.collect()
        })
    }

    fn start_save(self: &Rc<Self>) {
        let Some(window) = self.window() else {
            return;
        };
        if !self.ready() {
            return;
        }
        self.canvas
            .discard_pastes(Some("Paste discarded because a save started"));
        let jobs = self.pending();
        if jobs.is_empty() {
            self.canvas.with_grid(Grid::finish_save);
            window.close();
            return;
        }
        let stop = self.begin("save");
        let editor = Rc::clone(self);
        glib::spawn_future_local(async move {
            let saved = editor.run_batch(jobs, stop).await;
            if saved {
                editor.state.borrow_mut().work = None;
                window.close();
            } else {
                editor.end();
            }
        });
    }

    /// Whether a save or a calculation can start, for which an open cell is committed.
    pub(super) fn ready(&self) -> bool {
        let state = self.state.borrow();
        if state.work.is_some() {
            return false;
        }
        if state.loading.is_some() {
            self.status.set_text("Wait for the files to finish loading");
            return false;
        }
        drop(state);
        self.canvas.commit_edit()
    }

    /// Start a save or a calculation, and leave only the button that stops it. What is returned
    /// is set once it has to.
    pub(super) fn begin(&self, name: &'static str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let work = Work {
            name,
            stop: Arc::clone(&stop),
        };
        self.state.borrow_mut().work = Some(work);
        self.cancel.set_label("Stop");
        self.review();
        self.lock(true);
        stop
    }

    /// Give everything back after a save or a calculation.
    pub(super) fn end(&self) {
        self.state.borrow_mut().work = None;
        self.cancel.set_label("Cancel");
        self.cancel.set_sensitive(true);
        self.review();
        self.lock(false);
        self.canvas.grab_focus();
    }

    fn lock(&self, locked: bool) {
        for part in &self.parts {
            part.set_sensitive(!locked);
        }
        self.save.set_enabled(!locked);
    }

    /// Write files until all are done or `stop` is set. Return whether all were saved.
    async fn run_batch(&self, jobs: Vec<Job>, stop: Arc<AtomicBool>) -> bool {
        let total = jobs.len();
        let (sender, receiver) = mpsc::sync_channel(BATCH_SIZE);
        let custom = self.custom_tags.current();
        let database = self.custom_tags.database().to_owned();
        let stopping = Arc::clone(&stop);
        let worker = gio::spawn_blocking(move || {
            write_jobs(&jobs, &custom, database, &stopping, &sender);
        });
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
        let stopped = stop.load(Ordering::Relaxed);
        let interrupted = worker.await.is_err() || (done != total && !stopped);
        self.canvas.with_grid(Grid::finish_save);
        let succeeded = done - failed;
        let mut summary = format!("Saved {succeeded} of {total} · {failed} failed");
        if interrupted {
            summary.push_str(" · Worker stopped early. Reopen the files to check them");
        } else if done != total {
            summary.push_str(" · Stopped");
        }
        self.status.set_text(&summary);
        !interrupted && succeeded == total
    }
}

/// The rows that point to one file.
#[derive(Default)]
struct Rows {
    all: usize,
    edited: usize,
    /// The new tags of the file, if there are several rows and one of them has written it.
    tags: Option<Metadata>,
}

/// Write the files until `stop` is set. Those with edits come first.
fn write_jobs(
    jobs: &[Job],
    custom: &Custom,
    database: PathBuf,
    stop: &AtomicBool,
    sender: &mpsc::SyncSender<Outcome>,
) {
    let file = |job: &Job| job.change.as_ref().ok()?.as_ref().map(Change::file_id);
    let mut files = HashMap::<_, Rows>::new();
    for (job, file) in jobs.iter().filter_map(|job| Some((job, file(job)?))) {
        let rows = files.entry(file).or_default();
        rows.all += 1;
        rows.edited += usize::from(job.edited);
    }
    let mut library = Library {
        database,
        store: None,
    };
    for job in jobs {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let rows = file(job).and_then(|file| files.get_mut(&file));
        let rows = rows.filter(|rows| rows.all > 1);
        let outcome = match &rows {
            Some(rows) if job.edited && rows.edited > 1 => Outcome {
                record: job.record,
                tags: None,
                result: Err("Multiple edited rows point to this file. Edit only one".into()),
            },
            // The file is up to the row with the edit, or another one has written it.
            Some(rows) if !job.edited && (rows.edited > 0 || rows.tags.is_some()) => Outcome {
                record: job.record,
                tags: rows.tags.clone(),
                result: Ok(KeptChanges::new()),
            },
            _ => write_job(job, custom, &mut library),
        };
        if let Some(rows) = rows {
            rows.tags = rows.tags.take().or_else(|| outcome.tags.clone());
        }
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

    /// The other row of a file that is written has its new tags. Nothing is written once the user
    /// has stopped the save.
    #[test]
    fn the_rows_of_one_file_are_written_once() {
        let dir = tempfile::tempdir().unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
        let [path, alias] = ["a.mp3", "alias.mp3"].map(|name| dir.path().join(name));
        let mut bytes = fs::read(fixture).unwrap();
        bytes[3] = 3;
        let restore = || fs::write(&path, &bytes).unwrap();
        restore();
        std::os::unix::fs::symlink(&path, &alias).unwrap();
        let custom = Custom::default();
        let jobs = |titles: [Option<&str>; 2]| {
            let rows = [&path, &alias].into_iter().zip(titles).zip(0..);
            let jobs = rows.map(|((path, title), record)| {
                let data = tags::read(path, &custom).unwrap();
                let edits = title.map(|title| (Title, vec![title.to_owned()]));
                let edits = edits.into_iter().collect();
                let plan = tags::plan(&data, &edits, None).unwrap();
                Job {
                    record: RecordId(record),
                    path: path.clone(),
                    edited: !edits.is_empty(),
                    change: Ok(Some(Change::new(&data, plan))),
                    library: None,
                }
            });
            jobs.collect::<Vec<_>>()
        };
        let run = |jobs: &[Job], stop: bool| {
            let (sender, receiver) = mpsc::sync_channel(jobs.len());
            let stop = AtomicBool::new(stop);
            write_jobs(jobs, &custom, PathBuf::new(), &stop, &sender);
            drop(sender);
            receiver.iter().collect::<Vec<_>>()
        };
        let title = |outcome: &Outcome| {
            assert!(outcome.result.is_ok());
            let fields = &outcome.tags.as_ref().unwrap().fields;
            fields.get(&Title).map(|title| title.join("; "))
        };

        let both = jobs([None; 2]);
        assert!(run(&both, true).is_empty());
        let outcomes = run(&both, false);
        assert_eq!(outcomes.iter().map(title).collect::<Vec<_>>(), [None, None]);
        let written = tags::read(&path, &custom).unwrap();
        assert!(outcomes.iter().all(|outcome| {
            let tags = outcome.tags.as_ref().unwrap();
            tags.file_id == written.file_id
        }));
        restore();
        let outcomes = run(&jobs([Some("New"), None]), false);
        let new = || Some("New".to_owned());
        assert_eq!(
            outcomes.iter().map(title).collect::<Vec<_>>(),
            [new(), new()]
        );
        restore();
        let outcomes = run(&jobs([Some("New"), Some("Other")]), false);
        assert!(outcomes.iter().all(|outcome| outcome.result.is_err()));
    }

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
            let plan = tags::plan(&data, &edits, Some(&Kept::default())).unwrap();
            Job {
                record: RecordId(0),
                path: path.clone(),
                edited: true,
                library: Some((file, plan.library.clone())),
                change: Ok(Some(Change::new(&data, plan))),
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
