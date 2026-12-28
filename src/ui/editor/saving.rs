//! Snapshot pending cells on GTK's thread. Only owned file jobs cross to the worker.

use std::{
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    folder::Records,
    grid::Grid,
    library::{Job, Saver},
    tags::Fields,
};

use super::{super::View, DELIVERY_INTERVAL, Editor, Work, gain::CALCULATIONS, settle};
use crate::ui::replaygain;

const BATCH_SIZE: usize = 128;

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
        actions.add_action(&replaygain::action(&CALCULATIONS, move |calculation| {
            if let Some(editor) = editor.upgrade() {
                editor.calculate(calculation);
            }
        }));
        let calculations = gio::Menu::new();
        let action = "batch.calculate-replaygain";
        replaygain::append_menu(&calculations, action, &CALCULATIONS);
        // After the other commands that fill in tags.
        view.more.insert_section(2, None, &calculations);
        view.canvas
            .set_context_menu(move |_| calculations.clone().upcast());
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
        self.follow_session(window);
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

    /// Take what is typed into an open cell for an edit once the session is about to end.
    fn follow_session(self: &Rc<Self>, window: &gtk::Window) {
        let Some(app) = window.application() else {
            return;
        };
        let editor = Rc::downgrade(self);
        let ending = glib::closure_local!(
            #[watch]
            window,
            move |_app: gtk::Application| {
                let _ = window;
                if let Some(editor) = editor.upgrade() {
                    editor.canvas.commit_edit();
                    editor.review();
                }
            }
        );
        app.connect_closure("query-end", false, ending);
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
        let writer = Saver::new(database);
        let copied = writer.copied();
        let worker = gio::spawn_blocking(move || {
            let deliver = |outcome| sender.send(outcome).is_ok();
            writer.write(&jobs, &custom, &stopping, deliver);
        });
        let mut done = 0;
        let mut failed = 0;
        'receive: while done < total {
            let copying = copying(copied.load(Ordering::Relaxed));
            self.status.set_text(&format!(
                "Saving {done} of {total}{copying} · {failed} failed"
            ));
            glib::timeout_future(DELIVERY_INTERVAL).await;
            for _ in 0..BATCH_SIZE {
                let outcome = match receiver.try_recv() {
                    Ok(outcome) => outcome,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => break 'receive,
                };
                done += 1;
                let saved = self.canvas.with_grid(|grid| settle(grid, outcome));
                failed += usize::from(!saved);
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

/// How far the copy of a large file is, given in percent, for the status of a save.
fn copying(percent: u64) -> String {
    match percent {
        0 => String::new(),
        // A drive can still be writing the copy for a while.
        100 => " · Finishing a large file".to_owned(),
        _ => format!(" · Copying a large file: {percent}%"),
    }
}
