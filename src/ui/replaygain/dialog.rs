//! The dialog that measures files and saves what it finds in them, without the tag editor. It reads
//! the files and then asks, as nothing else shows what is replaced.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::TryRecvError,
    },
    time::{Duration, Instant},
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    folder::{Calculated, Calculation, Measured, Records},
    grid::{Grid, RecordId, Source},
    library::{FileId, Job, Saver},
    tr, tr_count,
};

use super::{Measuring, title};
use crate::ui::{
    appearance::Panel,
    custom_tags::CustomTags,
    dialog,
    editor::{self, File, Versions},
    icons::Icon,
    issues::{self, ListButton},
    session::Hold,
    soon,
};

/// How often the dialog looks at what the threads have done.
const INTERVAL: Duration = Duration::from_millis(50);

/// How long the files can take to be read before the dialog shows it. Most take less, and the dialog
/// opens with its question.
const PATIENCE: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Eq, PartialEq)]
enum Stage {
    Reading,
    Asking,
    Running,
    Done,
}

/// What the files have, by which the user decides.
#[derive(Clone, Copy, Default)]
struct Found {
    /// How many rows there are to measure, and how many of those are subtracks.
    files: usize,
    songs: usize,
    albums: usize,
    /// How many files are of no album, if that matters.
    without_album: usize,
    /// How many files could not be read.
    unread: usize,
    /// Of how many files the library alone is going to keep some values.
    library: usize,
}

struct Run {
    window: glib::WeakRef<gtk::Window>,
    calculation: Calculation,
    /// How far the reading is, what the calculation does, and then how it went.
    text: gtk::Label,
    note: gtk::Label,
    bar: gtk::ProgressBar,
    issues: ListButton,
    /// Closes the dialog, or stops the calculation first.
    cancel: gtk::Button,
    commit: gtk::Button,
    stop: Arc<AtomicBool>,
    stage: Cell<Stage>,
    /// Whether the dialog closes as soon as the calculation has ended.
    leaving: Cell<bool>,
    grid: RefCell<Grid>,
    /// What the user is asked about, which is then what gets measured.
    measured: RefCell<Option<Measured>>,
    /// The files in the library, in the order they were opened.
    indexed: Vec<Option<FileId>>,
    /// Each selected file and each selected song has one row.
    rows: usize,
    custom_tags: Rc<CustomTags>,
}

/// Ask whether to calculate this for `files`, in a modal window over `parent`, and then do it. The
/// window shows once the files are read. `show` gets those that the user wants to see in the list, by
/// their record, including songs. `closed` runs after the window has closed with the versions
/// that the files had.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    calculation: Calculation,
    files: Vec<File>,
    custom_tags: &Rc<CustomTags>,
    show: impl Fn(Vec<RecordId>) + 'static,
    closed: impl FnOnce(Versions) + 'static,
) -> gtk::Window {
    let (window, content) = dialog::titled(parent, Icon::Equalizer, title(), 460);
    dialog::set_panel(&window, Panel::Files);
    let label = || gtk::Label::builder().wrap(true).xalign(0.0).build();
    let (text, note) = (label(), label());
    note.add_css_class("dim-label");
    note.set_visible(false);
    let bar = gtk::ProgressBar::new();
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
    let commit = gtk::Button::with_label(tr!("Calculate and Save"));
    commit.set_sensitive(false);
    let cancel = dialog::button_row(&window, &content, &commit);
    // Nothing here says that a list of subtracks would move or go.
    let custom = custom_tags.current().leaving_lists();
    let (records, indexed) = editor::records(files, custom);
    let run = Rc::new(Run {
        window: window.downgrade(),
        calculation,
        text,
        note,
        bar,
        issues,
        cancel,
        commit: commit.clone(),
        stop: Arc::default(),
        stage: Cell::new(Stage::Reading),
        leaving: Cell::new(false),
        rows: records.records() as usize,

        grid: RefCell::new(Grid::new(Box::new(records))),
        measured: RefCell::default(),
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
    glib::spawn_future_local(Rc::clone(&run).ask());
    let closed = Cell::new(Some(closed));
    window.connect_close_request(move |_| {
        let stage = run.stage.get();
        if stage != Stage::Done {
            run.stop();
        }
        if stage == Stage::Running {
            run.leaving.set(true);
            return glib::Propagation::Stop;
        }
        if let Some(closed) = closed.take() {
            // Files that were only read have no changes.
            let versions = match stage {
                Stage::Reading | Stage::Asking => Versions::new(),
                _ => editor::versions(&run.grid.borrow()),
            };
            soon(move || closed(versions));
        }
        glib::Propagation::Proceed
    });
    window
}

/// What the calculation is going to do.
fn question(calculation: Calculation, found: Found) -> String {
    if found.files == 0 {
        let without =
            calculation == Calculation::Albums && found.unread == 0 && found.without_album > 0;
        return if without {
            tr!("None of the selected files has an album.").to_owned()
        } else {
            tr!("None of the selected files can be measured.").to_owned()
        };
    }
    let files = found.files - found.songs;
    let files = tr_count!("{files} file", "{files} files", files);
    let subtracks = found.songs;
    let subtracks = tr_count!("{subtracks} subtrack", "{subtracks} subtracks", subtracks);
    let rows = match found.songs {
        0 => files,
        n if n == found.files => subtracks,
        // Translators: {files} is a text such as “2 files”, {subtracks} one such as “3 subtracks”.
        _ => tr!("{files} and {subtracks}", files, subtracks),
    };
    let albums = found.albums;
    match calculation {
        Calculation::TracksAndAlbums if albums > 0 => tr_count!(
            // Translators: {rows} is a text such as “2 files”, “3 subtracks” or both.
            "This measures {rows}, and saves the gain and the peak of each track and of {albums} \
             album in the files. Values that they already have for these are replaced.",
            "This measures {rows}, and saves the gain and the peak of each track and of {albums} \
             albums in the files. Values that they already have for these are replaced.",
            albums,
            rows
        ),
        Calculation::Albums => tr_count!(
            // Translators: {rows} is a text such as “2 files”, “3 subtracks” or both.
            "This measures {rows}, and saves the gain and the peak of {albums} album in the files. \
             Values that they already have for these are replaced.",
            "This measures {rows}, and saves the gain and the peak of {albums} albums in the \
             files. Values that they already have for these are replaced.",
            albums,
            rows
        ),
        _ => tr!(
            // Translators: {rows} is a text such as “2 files”, “3 subtracks” or both.
            "This measures {rows}, and saves the gain and the peak of each track in the files. \
             Values that they already have for these are replaced.",
            rows
        ),
    }
}

/// What the user may have to know about it.
fn remarks(calculation: Calculation, found: Found) -> String {
    let mut remarks = Vec::new();
    if calculation.by_album() {
        let albums = if found.songs > 0 {
            tr!(
                "Tracks with the same album and album artist are one album. Without an album \
                 artist, they also have to be in the same folder. Only the selection counts. If \
                 you select a file and its subtracks for the same album, the whole file counts \
                 once."
            )
        } else {
            tr!(
                "Files with the same album and album artist are one album. Without an album \
                 artist, they also have to be in the same folder. Only the selected files of an \
                 album count."
            )
        };
        let mut albums = vec![albums.to_owned()];
        if found.without_album > 0 && found.files > 0 {
            let tracks = found.without_album;
            albums.push(match calculation {
                Calculation::Albums => tr_count!(
                    "{tracks} track has no album, and will be left out.",
                    "{tracks} tracks have no album, and will be left out.",
                    tracks
                ),
                _ => tr_count!(
                    // Translators: Track values are the gain and the peak of a track by itself.
                    "{tracks} track has no album, and will only get track values.",
                    "{tracks} tracks have no album, and will only get track values.",
                    tracks
                ),
            });
        }
        remarks.push(albums.join(" "));
    }
    if found.unread > 0 {
        let mut unread = vec![tr_count!(
            "{files} file could not be read, and will be left out.",
            "{files} files could not be read, and will be left out.",
            files = found.unread
        )];
        if calculation.by_album() {
            unread.push(
                tr!(
                    // Translators: Such a file is one that could not be read.
                    "An album gets no new values if the library knows that it has such a file. \
                     Otherwise only its other files count."
                )
                .to_owned(),
            );
        }
        remarks.push(unread.join(" "));
    }
    if found.library > 0 {
        remarks.push(tr_count!(
            // Translators: The file of a track cannot store the values.
            "{tracks} track has no place for some of these values. Only the library will have \
             them.",
            "{tracks} tracks have no place for some of these values. Only the library will have \
             them.",
            tracks = found.library
        ));
    }
    if found.files > 0 {
        remarks.push(
            tr!(
                // Translators: Metadata in Files is a group of the settings.
                "Like any save, this also applies your choices under Metadata in Files."
            )
            .to_owned(),
        );
    }
    remarks.join("\n\n")
}

/// How a calculation of so many files and songs went.
fn outcome(calculation: Calculation, files: usize, result: Calculated, stopped: bool) -> String {
    let left_out = match calculation {
        Calculation::Albums => result.without_album,
        _ => 0,
    };
    let total = files - left_out;
    let mut text = Vec::new();
    if stopped {
        // Translators: The user stopped the calculation. A sentence with the results follows.
        text.push(tr!("Stopped.").to_owned());
    }
    if total > 0 {
        text.push(tr_count!(
            "{done} of {total} track has all its new values.",
            "{done} of {total} tracks have all their new values.",
            total,
            done = result.files
        ));
    }
    if result.partly > 0 {
        text.push(tr_count!(
            // Translators: Only some of the new values. This follows a sentence about those that
            // have all of them.
            "{tracks} track has only some of them.",
            "{tracks} tracks have only some of them.",
            tracks = result.partly
        ));
    }
    if left_out > 0 {
        text.push(tr_count!(
            "{tracks} track has no album.",
            "{tracks} tracks have no album.",
            tracks = left_out
        ));
    }
    text.join(" ")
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

    /// Read the files, and then ask what to do with them.
    async fn ask(self: Rc<Self>) {
        self.read().await;
        let Some(window) = self.window.upgrade().filter(|_| !self.stopped()) else {
            return;
        };
        let found = self.find();
        self.stage.set(Stage::Asking);
        self.bar.set_visible(false);
        self.text.set_text(&question(self.calculation, found));
        self.note.set_text(&remarks(self.calculation, found));
        self.note.set_visible(true);
        self.show_issues();
        if found.files > 0 {
            self.commit.set_sensitive(true);
            self.commit.grab_focus();
        }
        window.present();
    }

    /// Find out what there is to measure.
    fn find(&self) -> Found {
        let mut grid = self.grid.borrow_mut();
        let files: Vec<_> = (0..).map(RecordId).take(self.rows).collect();
        let measured = Measured::new(self.calculation, &grid, &files);
        measured.report(&mut grid);
        let records = grid.source::<Records>().expect("the grid has the files");
        let found = Found {
            files: measured.files().len(),
            songs: measured
                .files()
                .iter()
                .filter(|&&row| records.is_song(row))
                .count(),
            albums: measured.albums(),
            without_album: measured.result().without_album,
            unread: records.progress().failed as usize,
            library: measured.only_in_library(&grid),
        };
        self.measured.replace(Some(measured));
        found
    }

    /// Offer the list of issues if there are any, and return how many.
    fn show_issues(&self) -> usize {
        let grid = self.grid.borrow();
        let issues = grid.source::<Records>().map_or(0, Records::issue_count);
        self.issues.set_count(issues);
        self.issues.widget.set_visible(issues > 0);
        issues
    }

    async fn start(self: Rc<Self>) {
        let Some(measured) = self.measured.take() else {
            return;
        };
        self.stage.set(Stage::Running);
        self.note.set_visible(false);
        self.issues.widget.set_visible(false);
        self.bar.set_visible(true);
        self.cancel.set_label(tr!("Stop"));
        // It stays where it is, and nothing gets the focus. A second click or Enter would stop the
        // calculation otherwise.
        self.commit.set_sensitive(false);
        if let Some(window) = self.window.upgrade() {
            gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        }
        let hold = Hold::new(
            self.window.upgrade().as_ref(),
            // Translators: The reason why the computer does not go to sleep.
            tr!("ReplayGain is being calculated"),
        );
        let result = self.calculate(measured).await;
        drop(hold);
        self.stage.set(Stage::Done);
        self.text.set_text(&outcome(
            self.calculation,
            self.rows,
            result,
            self.stopped(),
        ));
        self.bar.set_visible(false);
        let issues = self.show_issues();
        self.commit.set_visible(false);
        self.cancel.set_label(tr!("Close"));
        self.cancel.set_sensitive(true);
        self.cancel.grab_focus();
        let fine = issues == 0 && result.files > 0 && !self.stopped();
        if let Some(window) = self.window.upgrade()
            && (fine || self.leaving.get())
        {
            window.close();
        }
    }

    /// Read the tags of the files. If that takes long, the window shows how far it is.
    async fn read(&self) {
        let start = Instant::now();
        let (loading, receiver) = {
            let grid = self.grid.borrow();
            let records = grid.source::<Records>().expect("the grid has the files");
            editor::load(records, self.custom_tags.current().leaving_lists())
        };
        let total = self.indexed.len();
        let mut done = 0;
        // Without the library window, this one is gone too.
        while let Some(window) = self.window.upgrade().filter(|_| !self.stopped()) {
            let mut batch = Vec::new();
            let ended = loop {
                match receiver.try_recv() {
                    Ok(loaded) => batch.push(loaded),
                    Err(TryRecvError::Empty) => break false,
                    Err(TryRecvError::Disconnected) => break true,
                }
            };
            done += batch.len();
            self.grid
                .borrow_mut()
                .update_source(|records| editor::loaded(records, batch));
            if ended {
                return;
            }
            let text = tr_count!(
                "Reading {done} of {total} file",
                "Reading {done} of {total} files",
                total,
                done
            );
            self.progress(done, total, &text);
            if start.elapsed() >= PATIENCE && !window.is_visible() {
                window.present();
            }
            drop(window);
            glib::timeout_future(INTERVAL).await;
        }
        loading.cancel();
    }

    /// Measure the files and save what is found. The files of an album are saved once all of them
    /// are measured.
    async fn calculate(&self, mut measured: Measured) -> Calculated {
        let mut measuring = Measuring::start(&self.grid.borrow(), &measured, &self.stop);
        let total = measured.files().len();
        let mut saver = Saver::new(self.custom_tags.database().to_owned());
        loop {
            let ended = measuring.receive(&mut measured);
            // One album or one file at a time, as nothing more is saved once the user has stopped it.
            if !self.stopped() {
                measured.apply_next(&mut self.grid.borrow_mut());
                saver = self.save(saver, &mut measured).await;
            }
            let result = measured.result();
            let waiting = measured.is_waiting();
            if self.stopped() || ended && !waiting {
                measured.report(&mut self.grid.borrow_mut());
                return result;
            }
            let done = measuring.done;
            let text = tr_count!(
                "Measured {done} of {total} track · {saved} saved",
                "Measured {done} of {total} tracks · {saved} saved",
                total,
                done,
                saved = result.files
            );
            // Both take their time.
            self.progress(done + measured.applied(), 2 * total, &text);
            // The window has to respond meanwhile, also if there is nothing to save.
            let pause = if waiting { Duration::ZERO } else { INTERVAL };
            glib::timeout_future_with_priority(glib::Priority::DEFAULT_IDLE, pause).await;
        }
    }

    /// Save the edits that the grid has.
    async fn save(&self, saver: Saver, measured: &mut Measured) -> Saver {
        let jobs: Vec<_> = {
            let grid = self.grid.borrow();
            let records = grid.source::<Records>().expect("the grid has the files");
            let edits = records.file_edits(grid.changes()).into_iter();
            let jobs = edits.map(|(record, edits)| {
                let file = self.indexed[records.place(record)];
                Job::of_all(records, record, &edits, file)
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
            outcome.settle(&mut grid);
        }
        // A file and its songs can fail separately. Only the edits that failed remain.
        let failed: HashSet<_> = grid.changes().map(|(cell, _)| cell.record).collect();
        for record in failed {
            grid.mark_saved(record);
            measured.not_saved(record);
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
        issues::open(&window, issues::GAIN_TITLE, issues, total, move |files| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
            show(files);
        });
    }
}

#[cfg(test)]
pub(in crate::ui) mod tests;
