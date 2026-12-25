//! The dialog that measures files and saves what it finds in them, without the tag editor. It asks
//! first, as nothing else shows what is replaced.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    fmt::Write,
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::{self, Album, Calculated, Calculation, Loaded, Measured, Records},
    grid::{Grid, RecordId},
    library::{Content, Entry, FileId, Job, Saver},
    tags,
};

use super::{Measuring, TITLE};
use crate::ui::{
    appearance::Panel,
    custom_tags::CustomTags,
    dialog,
    editor::{self, File, Inodes, LOADER_THREADS, count},
    icons::Icon,
    issues::{self, ListButton},
};

/// How often the dialog looks at what the threads have done.
const INTERVAL: Duration = Duration::from_millis(50);

/// About how many files are saved before the dialog looks again, so that the user does not wait long
/// for a stop. An album is saved whole.
const BATCH: usize = 8;

/// How many albums files are of, as far as the library knows.
#[derive(Default)]
pub(in crate::ui) struct Albums {
    known: HashSet<Album>,
    /// How many files are of none.
    without: usize,
    /// Whether some files have not been read yet.
    unread: bool,
}

impl Albums {
    pub(in crate::ui) fn add(&mut self, entry: &Entry, path: &Path, custom: &tags::Custom) {
        self.unread |= entry.content == Content::Unread;
        let text = |tag| entry.values(tag, custom).join(folder::SEPARATOR);
        match Album::of(text, path) {
            Some(album) => {
                self.known.insert(album);
            }
            None => self.without += 1,
        }
    }
}

/// What to calculate, and for which files.
pub(in crate::ui) struct Task {
    pub(in crate::ui) calculation: Calculation,
    pub(in crate::ui) files: Vec<File>,
    pub(in crate::ui) albums: Albums,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Stage {
    Asking,
    Running,
    Done,
}

struct Run {
    window: glib::WeakRef<gtk::Window>,
    calculation: Calculation,
    /// What the calculation does, and then how it went.
    text: gtk::Label,
    note: gtk::Label,
    bar: gtk::ProgressBar,
    issues: ListButton,
    /// Closes the dialog, or stops the calculation.
    cancel: gtk::Button,
    commit: gtk::Button,
    stop: Arc<AtomicBool>,
    stage: Cell<Stage>,
    /// Whether the dialog closes as soon as the calculation has ended.
    leaving: Cell<bool>,
    grid: RefCell<Grid>,
    /// The files in the library, by record.
    indexed: Vec<Option<FileId>>,
    custom_tags: Rc<CustomTags>,
}

/// Ask whether to do `task`, in a modal window over `parent`, and then do it. `show` gets the files
/// that the user wants to see in the list, by their place in the task. `closed` runs after the window
/// has closed, with the inode numbers that the files had.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    task: Task,
    custom_tags: &Rc<CustomTags>,
    show: impl Fn(Vec<RecordId>) + 'static,
    closed: impl FnOnce(Inodes) + 'static,
) -> gtk::Window {
    let (window, content) = dialog::titled(parent, Icon::Equalizer, TITLE, 460);
    dialog::set_panel(&window, Panel::Files);
    let label = || gtk::Label::builder().wrap(true).xalign(0.0).build();
    let (text, note) = (label(), label());
    text.set_text(&question(task.calculation, task.files.len(), &task.albums));
    note.set_text(&remarks(task.calculation, &task.albums));
    note.add_css_class("dim-label");
    let bar = gtk::ProgressBar::builder().visible(false).build();
    let issues = ListButton::issues();
    issues.widget.set_visible(false);
    issues.widget.set_halign(gtk::Align::Start);
    // The buttons stay at the bottom as this gets smaller.
    let body = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(content.spacing())
        .vexpand(true)
        .build();
    body.append(&text);
    body.append(&note);
    body.append(&bar);
    body.append(&issues.widget);
    content.append(&body);
    let commit = gtk::Button::with_label("Calculate and Save");
    commit.set_sensitive(task.calculation != Calculation::Albums || task.albums.any());
    let cancel = dialog::button_row(&window, &content, &commit);
    let (records, indexed) = editor::records(task.files, custom_tags.current());
    let run = Rc::new(Run {
        window: window.downgrade(),
        calculation: task.calculation,
        text,
        note,
        bar,
        issues,
        cancel,
        commit: commit.clone(),
        stop: Arc::default(),
        stage: Cell::new(Stage::Asking),
        leaving: Cell::new(false),
        grid: RefCell::new(Grid::new(Box::new(records))),
        indexed,
        custom_tags: Rc::clone(custom_tags),
    });
    let weak = Rc::downgrade(&run);
    run.commit.connect_clicked(move |_| {
        if let Some(run) = weak.upgrade()
            && run.stage.get() == Stage::Asking
        {
            glib::spawn_future_local(run.start());
        }
    });
    let weak = Rc::downgrade(&run);
    run.cancel.connect_clicked(move |_| {
        let Some(run) = weak.upgrade() else { return };
        if run.stage.get() == Stage::Running {
            run.stop();
        } else if let Some(window) = run.window.upgrade() {
            window.close();
        }
    });
    let (weak, show) = (Rc::downgrade(&run), Rc::new(show));
    run.issues.widget.connect_clicked(move |_| {
        if let Some(run) = weak.upgrade() {
            run.list_issues(Rc::clone(&show));
        }
    });
    let closed = Cell::new(Some(closed));
    window.connect_close_request(move |_| {
        if run.stage.get() == Stage::Running {
            run.leaving.set(true);
            run.stop();
            return glib::Propagation::Stop;
        }
        if let Some(closed) = closed.take() {
            // Files that were not even read have no changes.
            let inodes = match run.stage.get() {
                Stage::Asking => Inodes::new(),
                _ => editor::inodes(&run.grid.borrow()),
            };
            glib::idle_add_local_once(move || closed(inodes));
        }
        glib::Propagation::Proceed
    });
    if commit.is_sensitive() {
        commit.grab_focus();
    }
    window.present();
    window
}

impl Albums {
    fn any(&self) -> bool {
        self.unread || !self.known.is_empty()
    }

    /// How they are called in a sentence.
    fn describe(&self) -> String {
        if self.unread {
            "their albums".to_owned()
        } else {
            count(self.known.len(), "album", "albums")
        }
    }
}

/// What the calculation is going to do.
fn question(calculation: Calculation, files: usize, albums: &Albums) -> String {
    let of = match calculation {
        Calculation::TracksAndAlbums if albums.any() => {
            format!("each track and of {}", albums.describe())
        }
        Calculation::Albums if !albums.any() => {
            return "None of the selected files has an album.".to_owned();
        }
        Calculation::Albums => albums.describe(),
        _ => "each track".to_owned(),
    };
    let files = if calculation == Calculation::Albums && !albums.unread {
        files - albums.without
    } else {
        files
    };
    let files = count(files, "file", "files");
    format!(
        "This measures {files}, and saves the gain and the peak of {of} in the files. Values that \
         they already have for these are replaced."
    )
}

/// What the user may have to know about it.
fn remarks(calculation: Calculation, albums: &Albums) -> String {
    let mut remarks = String::new();
    if calculation.by_album() {
        remarks.push_str(
            "Files with the same album and album artist are one album. Without an album artist, \
             they also have to be in the same folder. Only the selected files of an album count.",
        );
        if albums.without > 0 && !albums.unread {
            let files = count(albums.without, "file has", "files have");
            let left = match calculation {
                Calculation::Albums => "and will be left out",
                _ => "and will only get track values",
            };
            let _ = write!(remarks, " {files} no album, {left}.");
        }
        remarks.push_str("\n\n");
    }
    remarks.push_str("Like any save, this also applies your choices under Metadata in Files.");
    remarks
}

/// How a calculation went. `left_out` files were not among the `total`.
fn outcome(done: usize, total: usize, left_out: usize, stopped: bool) -> String {
    let mut text = String::new();
    if stopped {
        text.push_str("Stopped. ");
    }
    if total > 0 {
        let have = if total == 1 { "has its" } else { "have their" };
        let files = count(total, "file", "files");
        let _ = write!(text, "{done} of {files} {have} new values.");
    }
    if left_out > 0 {
        let files = count(left_out, "file has", "files have");
        let _ = write!(text, " {files} no album.");
    }
    text.trim_start().to_owned()
}

impl Run {
    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        self.cancel.set_sensitive(false);
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Show how far the calculation is.
    fn progress(&self, done: usize, total: usize, text: &str) {
        self.text.set_text(text);
        let [done, total] = [done, total.max(1)].map(|n| u32::try_from(n).unwrap_or(u32::MAX));
        self.bar.set_fraction(f64::from(done) / f64::from(total));
    }

    async fn start(self: Rc<Self>) {
        self.stage.set(Stage::Running);
        self.note.set_visible(false);
        self.bar.set_visible(true);
        self.cancel.set_label("Stop");
        // It stays where it is, and nothing gets the focus. A second click or Enter would stop the
        // calculation otherwise.
        self.commit.set_sensitive(false);
        if let Some(window) = self.window.upgrade() {
            gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        }
        self.read().await;
        let result = self.calculate().await;
        self.stage.set(Stage::Done);
        let issues = {
            let grid = self.grid.borrow();
            grid.source::<Records>().map_or(0, Records::issue_count)
        };
        let left_out = match self.calculation {
            Calculation::Albums => result.without_album,
            _ => 0,
        };
        let total = self.indexed.len() - left_out;
        self.text
            .set_text(&outcome(result.files, total, left_out, self.stopped()));
        self.bar.set_visible(false);
        self.issues.set_count(issues);
        self.issues.widget.set_visible(issues > 0);
        self.commit.set_visible(false);
        self.cancel.set_label("Close");
        self.cancel.set_sensitive(true);
        self.cancel.grab_focus();
        let fine = issues == 0 && total > 0 && !self.stopped();
        if let Some(window) = self.window.upgrade()
            && (fine || self.leaving.get())
        {
            window.close();
        }
    }

    /// Read the tags of the files.
    async fn read(&self) {
        let (paths, custom) = {
            let grid = self.grid.borrow();
            let records = grid.source::<Records>().expect("the grid has the files");
            (records.paths(), self.custom_tags.current())
        };
        let total = paths.len();
        let (sender, receiver) = mpsc::channel::<Loaded<tags::Metadata>>();
        let read = move |path: &Path| tags::read(path, &custom);
        let loading = folder::load(paths, LOADER_THREADS, read, move |loaded| {
            sender.send(loaded).is_ok()
        });
        let files = count(total, "file", "files");
        let mut done = 0;
        while !self.stopped() {
            let mut batch = Vec::new();
            let ended = loop {
                match receiver.try_recv() {
                    Ok(loaded) => batch.push(loaded),
                    Err(TryRecvError::Empty) => break false,
                    Err(TryRecvError::Disconnected) => break true,
                }
            };
            done += batch.len();
            self.loaded(batch);
            if ended {
                return;
            }
            self.progress(done, total, &format!("Reading {done} of {files}"));
            glib::timeout_future(INTERVAL).await;
        }
        loading.cancel();
    }

    fn loaded(&self, files: Vec<Loaded<tags::Metadata>>) {
        let mut grid = self.grid.borrow_mut();
        grid.update_source(|records: &mut Records| {
            for Loaded { record, result } in files {
                records.set(record, result);
            }
        });
    }

    /// Measure the files and save what is found. The files of an album are saved once all of them
    /// are measured.
    async fn calculate(&self) -> Calculated {
        if self.stopped() {
            return Calculated::default();
        }
        let (mut measured, mut measuring) = {
            let grid = self.grid.borrow();
            let files: Vec<_> = (0..grid.rows()).map(RecordId).collect();
            let measured = Measured::new(self.calculation, &grid, &files);
            let measuring = Measuring::start(&grid, &measured, &self.stop);
            (measured, measuring)
        };
        let total = measured.files().len();
        let files = count(total, "file", "files");
        let mut saver = Saver::new(self.custom_tags.database().to_owned());
        let mut failed = HashSet::new();
        loop {
            let ended = measuring.receive(&mut measured);
            // Once the user has stopped it, nothing more is saved.
            let enough = if self.stopped() { 0 } else { BATCH };
            let mut result = measured.apply(&mut self.grid.borrow_mut(), enough);
            saver = self.save(saver, &mut failed).await;
            // Those that lack a value do not count already.
            result.files -= failed.iter().filter(|file| !measured.lacks(**file)).count();
            let waiting = measured.is_waiting();
            if self.stopped() || ended && !waiting {
                measured.report(&mut self.grid.borrow_mut());
                return result;
            }
            let done = measuring.done;
            let text = format!("Measured {done} of {files} · {} saved", result.files);
            // Both take their time.
            self.progress(done + measured.applied(), 2 * total, &text);
            if !waiting {
                glib::timeout_future(INTERVAL).await;
            }
        }
    }

    /// Save the edits that the grid has, except for files in which that `failed` before.
    async fn save(&self, mut saver: Saver, failed: &mut HashSet<RecordId>) -> Saver {
        let jobs: Vec<_> = {
            let grid = self.grid.borrow();
            let records = grid.source::<Records>().expect("the grid has the files");
            let edits = records.edits(grid.changes()).into_iter();
            let edits = edits.filter(|(record, _)| !failed.contains(record));
            let jobs = edits.map(|(record, edits)| {
                Job::new(records, record, &edits, self.indexed[record.0 as usize])
            });
            jobs.collect()
        };
        if jobs.is_empty() {
            return saver;
        }
        let custom = self.custom_tags.current();
        // An album is saved whole, also if the user stops the calculation meanwhile.
        let saving = gio::spawn_blocking(move || {
            let mut outcomes = Vec::new();
            saver.write(&jobs, &custom, &AtomicBool::new(false), |outcome| {
                outcomes.push(outcome);
                true
            });
            (saver, outcomes)
        });
        let (saver, outcomes) = saving.await.expect("saving files does not panic");
        let mut grid = self.grid.borrow_mut();
        for outcome in outcomes {
            let record = outcome.record;
            if !editor::settle(&mut grid, outcome) {
                failed.insert(record);
            }
        }
        grid.finish_save();
        saver
    }

    fn list_issues(self: &Rc<Self>, show: Rc<impl Fn(Vec<RecordId>) + 'static>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let issues: Vec<_> = {
            let grid = self.grid.borrow();
            let records = grid.source::<Records>();
            let issues = records.map_or_else(Vec::new, Records::issues).into_iter();
            issues.map(|(issue, file)| (issue, Some(file))).collect()
        };
        let total = issues.len();
        let dialog = window.downgrade();
        issues::open(&window, issues::TITLE, issues, total, move |files| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
            show(files);
        });
    }
}

#[cfg(test)]
pub(in crate::ui) mod tests;
