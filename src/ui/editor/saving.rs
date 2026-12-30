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
    library::{Job, Saver},
    tr,
};

use super::{DELIVERY_INTERVAL, Editor, Work, gain::CALCULATIONS};
use crate::ui::{cells::recovery, frame::Frame, replaygain};

const BATCH_SIZE: usize = 128;

impl Editor {
    /// Add what the editor has beside the commands for its cells.
    pub(super) fn install_actions(self: &Rc<Self>, window: &gtk::Window, frame: &Frame) {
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
        self.front.add_calculations(self, &actions, &calculations);
        // After the other commands that fill in tags.
        frame.more.insert_section(2, None, &calculations);
        window.insert_action_group("batch", Some(&actions));
        let footer = &frame.footer;
        let editor = Rc::downgrade(self);
        self.review_edits.connect_clicked(move |_| {
            if let Some(editor) = editor.upgrade() {
                editor.review_blocked();
            }
        });
        footer.append(&self.review_edits);
        footer.append(&gtk::Separator::new(gtk::Orientation::Vertical));
        footer.append(&self.cancel);
        footer.append(
            &gtk::Button::builder()
                .label(tr!("Save"))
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
    }

    /// Ask before edits are lost. This also keeps the editor for as long as its window is there.
    pub(super) fn connect_close(self: &Rc<Self>, window: &gtk::Window) {
        let editor = Rc::clone(self);
        window.connect_close_request(move |window| {
            if let Some(work) = &editor.state.borrow().work {
                editor.status.set_text(work.unfinished);
                return glib::Propagation::Stop;
            }
            let edits = editor.unsaved();
            if edits == 0 {
                editor.closing();
                return glib::Propagation::Proceed;
            }
            let editor = Rc::clone(&editor);
            let window = window.clone();
            glib::spawn_future_local(async move {
                if editor.confirm_discard(edits).await {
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
                    editor.front.commit_edit();
                    editor.review();
                }
            }
        );
        app.connect_closure("query-end", false, ending);
    }

    /// What a save does: first to the files with edits, then to the others that it changes.
    fn pending(&self) -> Vec<Job> {
        let grid = self.cells.grid();
        if let Some(records) = grid.source::<Records>() {
            records.review(grid.changes());
        }
        Job::pending(&grid, &self.state.borrow().indexed)
    }

    pub(super) fn has_blocked_edits(&self) -> bool {
        let grid = self.cells.grid();
        grid.source::<Records>().is_some_and(|records| {
            grid.changes()
                .any(|(cell, _)| records.blocked(cell.record).is_some())
        })
    }

    fn review_blocked(&self) {
        let Some(window) = self.window() else { return };
        if !self.ready() {
            return;
        }
        self.front
            .discard_pastes(Some(tr!("Paste discarded because a review started")));
        let saved = self.state.borrow().saved.unwrap_or_default();
        // The button can disappear with the last edit. Leave the focus where Undo works.
        self.front.take_focus();
        recovery::open(&self.cells, &window, saved);
    }

    fn start_save(self: &Rc<Self>) {
        let Some(window) = self.window() else {
            return;
        };
        if !self.ready() {
            return;
        }
        self.front
            .discard_pastes(Some(tr!("Paste discarded because a save started")));
        let jobs = self.pending();
        if jobs.is_empty() {
            self.cells.grid_mut().finish_save();
            window.close();
            return;
        }
        let stop = self.begin(tr!(
            "Wait for the save to finish, or stop it, before closing"
        ));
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
            self.status
                .set_text(tr!("Wait for the files to finish loading"));
            return false;
        }
        drop(state);
        self.front.commit_edit()
    }

    /// Start a save or a calculation, and leave only the button that stops it. The status says
    /// `unfinished` if the window is to close meanwhile. What is returned is set once it has to
    /// stop.
    pub(super) fn begin(&self, unfinished: &'static str) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let work = Work {
            unfinished,
            stop: Arc::clone(&stop),
        };
        self.state.borrow_mut().work = Some(work);
        self.cancel.set_label(tr!("Stop"));
        self.review();
        self.lock(true);
        stop
    }

    /// Give everything back after a save or a calculation.
    pub(super) fn end(&self) {
        self.state.borrow_mut().work = None;
        self.cancel.set_label(tr!("Cancel"));
        self.cancel.set_sensitive(true);
        self.review();
        self.lock(false);
        self.front.take_focus();
    }

    fn lock(&self, locked: bool) {
        if locked && let Some(window) = self.window() {
            // GTK 4.14 has a field go on as if it had the focus when it becomes insensitive with it.
            GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        }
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
            let text = match copying(copied.load(Ordering::Relaxed)) {
                None => tr!(
                    "Saving {done} of {total} · {failed} failed",
                    done,
                    total,
                    failed
                ),
                Some(copying) => tr!(
                    // Translators: {copying} is a text such as “Copying a large file: 40%”.
                    "Saving {done} of {total} · {copying} · {failed} failed",
                    done,
                    total,
                    copying,
                    failed
                ),
            };
            self.status.set_text(&text);
            glib::timeout_future(DELIVERY_INTERVAL).await;
            for _ in 0..BATCH_SIZE {
                let outcome = match receiver.try_recv() {
                    Ok(outcome) => outcome,
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => break 'receive,
                };
                done += 1;
                let saved = outcome.settle(&mut self.cells.grid_mut());
                failed += usize::from(!saved);
            }
        }
        let stopped = stop.load(Ordering::Relaxed);
        let interrupted = worker.await.is_err() || (done != total && !stopped);
        self.cells.grid_mut().finish_save();
        let succeeded = done - failed;
        self.state.borrow_mut().saved = (failed > 0 || done != total).then_some(succeeded);
        let mut parts = vec![tr!(
            "Saved {succeeded} of {total} · {failed} failed",
            succeeded,
            total,
            failed
        )];
        if interrupted {
            let problem = tr!("The save ended early. Reopen the files to check them");
            parts.push(problem.to_owned());
        } else if done != total {
            parts.push(tr!("Stopped").to_owned());
        }
        self.status.set_text(&parts.join(" · "));
        !interrupted && succeeded == total
    }
}

/// How far the copy of a large file is, given in percent, for the status of a save.
pub(in crate::ui) fn copying(percent: u64) -> Option<String> {
    match percent {
        0 => None,
        // A drive can still be writing the copy for a while.
        100 => Some(tr!("Finishing a large file").to_owned()),
        _ => Some(tr!("Copying a large file: {percent}%", percent)),
    }
}
