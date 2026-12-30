//! Deleting files and folders from the library window. A dialog counts what goes and asks how, and
//! shows how far it is. The index thread does the work, so that no refresh or rename comes between.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gtk::{gio, glib, pango, prelude::*};
use media_organizer::{
    delete::{Deleted, Deletion, Found, Guard, Places, Reason, Refusal, Vital, Way, What},
    issues::{Issue, access_reason},
    library::{Entry, FileId, Playlist, Presence, Root},
    tr, tr_count, tr_mark,
    translation::find,
};

use super::{Library, worker::Job};
use crate::ui::{
    appearance::Panel,
    canvas::MAX_ROWS,
    dialog,
    icons::Icon,
    issues::{self, ListButton},
    soon,
};

/// How long the count can take before the dialog shows that it runs. Most take less, and the dialog
/// opens with its question.
const PATIENCE: Duration = Duration::from_millis(200);

/// How long to wait before looking again whether a rating is saved.
const INTERVAL: Duration = Duration::from_millis(50);

/// What the button for the trash says, and what an issue says about a file that it does not take.
const TRASH: (&str, &str) = if cfg!(windows) {
    (
        tr_mark!("Move to _Recycle Bin"),
        tr_mark!("Cannot move it to the Recycle Bin"),
    )
} else {
    (
        tr_mark!("Move to _Trash"),
        tr_mark!("Cannot move it to the trash"),
    )
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    Counting,
    Asking,
    Deleting,
    Done,
}

/// The dialog.
pub(super) struct Deleting {
    window: glib::WeakRef<gtk::Window>,
    library: Weak<Library>,
    /// The folder that goes, if it is not about files.
    folder: Option<PathBuf>,
    text: gtk::Label,
    note: gtk::Label,
    bar: gtk::ProgressBar,
    issues: ListButton,
    /// Closes the dialog, or stops the work first.
    cancel: gtk::Button,
    forever: gtk::Button,
    trash: gtk::Button,
    stage: Cell<Stage>,
    /// What was counted, until the user has decided.
    deletion: RefCell<Option<Deletion>>,
    way: Cell<Way>,
    /// How many steps the deletion has.
    steps: Cell<usize>,
    /// Stops the count, and then the deletion.
    stop: RefCell<Arc<AtomicBool>>,
    /// Whether the dialog closes as soon as the deletion has ended.
    leaving: Cell<bool>,
    left: RefCell<Vec<Issue>>,
}

/// A line of text that is as wide as there is room for.
fn label() -> gtk::Label {
    gtk::Label::builder()
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .max_width_chars(60)
        .xalign(0.0)
        .build()
}

/// What the user is asked about files, or about a folder with what is in it.
fn question(files: Option<&[PathBuf]>, found: &Found) -> String {
    let size = glib::format_size(found.size);
    match files {
        Some([file]) => {
            let name = media_organizer::disc::name(file).to_string_lossy();
            tr!(
                // Translators: {name} is a file and {size} how large it is, such as 3.5 MB.
                "Delete “{name}” ({size})?",
                name = super::printable(&name),
                size
            )
        }
        Some(_) => tr_count!(
            // Translators: {size} is how large they are together, such as 3.5 MB.
            "Delete {files} file ({size})?",
            "Delete {files} files ({size})?",
            files = found.media,
            size
        ),
        None if found.link => tr!("Delete this link to a folder?").to_owned(),
        None => tr!("Delete this folder and everything in it?").to_owned(),
    }
}

/// What a folder has in it.
fn contents(found: &Found) -> String {
    let name = found.other.as_ref().map(|name| name.to_string_lossy());
    let name = super::printable(&name.unwrap_or_default());
    let text = match (found.media, found.others) {
        // Translators: “It” is a folder that the user can delete.
        (0, 0) => return tr!("It has no files.").to_owned(),
        (media, 0) => tr_count!(
            // Translators: “It” is a folder that the user can delete.
            "It has {media} song or video.",
            "It has {media} songs and videos.",
            media
        ),
        (0, files) => tr_count!(
            // Translators: “It” is a folder that the user can delete, and {name} is a file in it.
            "It has {files} file, “{name}”.",
            "It has {files} files, such as “{name}”.",
            files,
            name
        ),
        (1, others) => tr_count!(
            // Translators: “It” is a folder that the user can delete, and {name} is a file in it.
            "It has 1 song or video, and {others} other file, “{name}”.",
            "It has 1 song or video, and {others} other files, such as “{name}”.",
            others,
            name
        ),
        (media, others) => tr_count!(
            // Translators: “It” is a folder that the user can delete, and {name} is a file in it.
            "It has {media} songs and videos, and {others} other file, “{name}”.",
            "It has {media} songs and videos, and {others} other files, such as “{name}”.",
            others,
            media,
            name
        ),
    };
    let size = glib::format_size(found.size);
    // Translators: {size} is how large the files in a folder are together, such as 3.5 MB.
    let size = tr!("That is {size}.", size);
    format!("{text} {size}")
}

/// Which of the files that were asked for do not go.
fn left_out(found: &Found) -> Vec<String> {
    let mut remarks = Vec::new();
    if found.unavailable > 0 {
        remarks.push(tr_count!(
            "{files} file is unavailable, and will be left out.",
            "{files} files are unavailable, and will be left out.",
            files = found.unavailable
        ));
    }
    if found.replaced > 0 {
        remarks.push(tr_count!(
            "{files} file was replaced by another program since the last refresh, and will be left \
             out. Refresh to see what is there now.",
            "{files} files were replaced by another program since the last refresh, and will be \
             left out. Refresh to see what is there now.",
            files = found.replaced
        ));
    }
    remarks
}

/// What the user may have to know. `roots` is how many library folders go, and `lost` how many files
/// have values that only the library has.
fn remarks(folder: bool, found: &Found, roots: usize, lost: usize) -> String {
    let mut remarks = Vec::new();
    if found.link {
        remarks.push(tr!("The folder that it leads to stays, with its files.").to_owned());
    } else if folder {
        remarks.push(contents(found));
    }
    remarks.extend(left_out(found));
    if !found.unread.is_empty() {
        remarks.push(tr_count!(
            "{folders} folder in it cannot be read. What is in there is not counted, and cannot be \
             deleted permanently.",
            "{folders} folders in it cannot be read. What is in there is not counted, and cannot \
             be deleted permanently.",
            folders = found.unread.len()
        ));
    }
    if roots > 0 {
        let leaves = match roots {
            1 => tr!("The folder also leaves the library."),
            _ => tr!("The library folders in it also leave the library."),
        };
        remarks.push(leaves.to_owned());
    }
    if lost > 0 {
        remarks.push(if cfg!(windows) {
            tr_count!(
                "Only the library has some values of {files} file. They are lost, also if you take \
                 the file out of the Recycle Bin again.",
                "Only the library has some values of {files} files. They are lost, also if you \
                 take the files out of the Recycle Bin again.",
                files = lost
            )
        } else {
            tr_count!(
                "Only the library has some values of {files} file. They are lost, also if you take \
                 the file out of the trash again.",
                "Only the library has some values of {files} files. They are lost, also if you \
                 take the files out of the trash again.",
                files = lost
            )
        });
    }
    if !found.trash {
        let only = if cfg!(windows) {
            tr!("There is no Recycle Bin for this, so it can only be deleted permanently.")
        } else {
            tr!("There is no trash for this, so it can only be deleted permanently.")
        };
        remarks.push(only.to_owned());
    }
    remarks.join("\n\n")
}

/// What the user has chosen the command for.
enum Asked {
    /// These files of a list, with their paths.
    Files(Vec<(Rc<Entry>, PathBuf)>),
    Folder(PathBuf),
}

impl Library {
    /// What there is to delete, now that no save is on its way.
    fn wanted(&self, asked: Asked) -> What {
        let asked = match asked {
            Asked::Files(files) => files,
            Asked::Folder(folder) => return What::Folder(folder),
        };
        let all = asked.len();
        let there = asked
            .into_iter()
            .filter(|(entry, _)| entry.presence == Presence::Found);
        let files = there.map(|(entry, path)| {
            let versions = entry
                .stamp
                .map(|stamp| self.player.marks.since(&path, stamp));
            (path, versions.unwrap_or_default())
        });
        let files: Vec<_> = files.collect();
        What::Files {
            unavailable: all - files.len(),
            files,
        }
    }

    /// Ask how to delete the selected files of the list.
    pub(super) fn delete_selection(self: &Rc<Self>) {
        if let Some(selection) = self.selected_files() {
            self.ask_to_delete(Asked::Files(selection.files), Panel::Files);
        }
    }

    /// The same for the selected files of the playlist.
    pub(super) fn delete_listed(self: &Rc<Self>) {
        let files = self.player.playlist.canvas.read_grid(|grid| {
            let playlist = grid.source::<Playlist>()?;
            let selected = grid.selected_records().into_iter();
            let songs = selected.map(|record| playlist.song(record));
            // Deleting a song within a file would delete the others in it too.
            let files = songs.filter(|song| song.is_file());
            let files = files.map(|song| (Rc::clone(&song.entry), song.path()));
            Some(files.collect::<Vec<_>>())
        });
        if let Some(files) = files.filter(|files| !files.is_empty()) {
            self.ask_to_delete(Asked::Files(files), Panel::Playlist);
        }
    }

    /// The same for a folder.
    pub(super) fn delete_folder(self: &Rc<Self>, folder: PathBuf) {
        self.ask_to_delete(Asked::Folder(folder), Panel::Navigation);
    }

    fn ask_to_delete(self: &Rc<Self>, asked: Asked, panel: Panel) {
        let Some(window) = self.window.upgrade().filter(|_| self.editor().is_none()) else {
            return;
        };
        let guard = {
            let state = self.state.borrow();
            let own = [
                (&self.paths.database, Vital::Index),
                (&self.paths.settings, Vital::Settings),
            ];
            let own = own
                .into_iter()
                .filter_map(|(file, what)| Some((file.parent()?.to_owned(), what)));
            let home = self.paths.places.home.clone();
            Guard {
                vital: own.chain([(home, Vital::Home)]).collect(),
                shared: state.shared_folders(),
            }
        };
        let deleting = Deleting::open(window.upcast_ref(), &Rc::downgrade(self), &asked, panel);
        if let Some(window) = deleting.window.upgrade() {
            self.opened(&window);
        }
        self.state.borrow_mut().deleting = Rc::downgrade(&deleting);
        glib::spawn_future_local(deleting.ask(asked, guard));
    }

    /// Have the index thread delete files. Returns what stops it.
    fn delete(self: &Rc<Self>, deletion: Deletion, way: Way) -> Arc<AtomicBool> {
        let places = deletion.places();
        let (goes_on, closed) = self.player.release(|file| places.have(file));
        self.state.borrow_mut().played_on = goes_on;
        self.send_first(Job::Delete(deletion, way, closed))
    }

    /// Show how far the index thread has come.
    pub(super) fn deleting(&self, done: usize) {
        if let Some(deleting) = self.dialog() {
            deleting.progress(done);
        }
    }

    fn dialog(&self) -> Option<Rc<Deleting>> {
        self.state.borrow().deleting.upgrade()
    }

    /// Take what came of a deletion. The library has forgotten the files already.
    pub(super) fn deleted(&self, deleted: &Deleted) {
        let goes_on = std::mem::take(&mut self.state.borrow_mut().played_on);
        let gone = &deleted.gone;
        self.player.forget(|file| gone.have(file), goes_on);
        self.navigation.forget_places(|folder| gone.have(folder));
        let live = self.live_folder().filter(|folder| !gone.have(folder));
        if !gone.is_empty() && live.is_some() {
            self.list_place(live);
        }
        if let Some(dialog) = self.dialog() {
            dialog.ended(deleted);
        }
    }

    /// How many library folders are in these places, and how many files with values that only the
    /// library has.
    fn stakes(&self, places: &Places) -> (usize, usize) {
        let state = self.state.borrow();
        let roots = state.roots.iter();
        let roots = roots.filter(|root| places.have(&root.path)).count();
        let kept = state.entries.iter().filter(|entry| !entry.kept.is_empty());
        let lost = kept.filter(|entry| {
            // A library folder leaves the library with all its files, also those not in it any more.
            let gone =
                |root: &Root| places.have(&root.path) || places.have(&root.folder(&entry.path));
            state.root(entry.root).is_some_and(gone)
        });
        (roots, lost.count())
    }
}

impl Deleting {
    fn open(
        parent: &gtk::Window,
        library: &Weak<Library>,
        asked: &Asked,
        panel: Panel,
    ) -> Rc<Self> {
        let title = match asked {
            Asked::Files(files) => tr_count!(
                "Delete {files} File",
                "Delete {files} Files",
                files = files.len()
            ),
            Asked::Folder(_) => tr!("Delete Folder").to_owned(),
        };
        let (window, content) = dialog::titled(parent, Icon::Delete, &title, 480);
        dialog::set_panel(&window, panel);
        let (text, note) = (label(), label());
        text.set_text(tr!("Counting the files…"));
        note.add_css_class("dim-label");
        note.set_visible(false);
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
        let folder = match asked {
            Asked::Folder(folder) => Some(folder.clone()),
            Asked::Files(_) => None,
        };
        if let Some(folder) = &folder {
            body.append(&super::refresh::path(folder));
        }
        body.append(&note);
        body.append(&bar);
        body.append(&issues.widget);
        content.append(&body);
        let forever = gtk::Button::with_mnemonic(tr!("Delete _Permanently"));
        forever.add_css_class("destructive-action");
        let trash = gtk::Button::with_mnemonic(find(TRASH.0));
        let cancel = dialog::button_row(&window, &content, &forever);
        trash.insert_after(&forever.parent().expect("it is in a row"), Some(&forever));
        for button in [&forever, &trash] {
            button.set_visible(false);
        }
        let this = Rc::new(Self {
            window: window.downgrade(),
            library: library.clone(),
            folder,
            text,
            note,
            bar,
            issues,
            cancel,
            forever,
            trash,
            stage: Cell::new(Stage::Counting),
            deletion: RefCell::default(),
            way: Cell::new(Way::Trash),
            steps: Cell::default(),
            stop: RefCell::default(),
            leaving: Cell::default(),
            left: RefCell::default(),
        });
        // Neither of the others is to happen by a habit.
        window.set_default_widget(Some(&this.cancel));
        GtkWindowExt::set_focus(&window, Some(&this.cancel));
        this.connect(&window);
        this
    }

    fn connect(self: &Rc<Self>, window: &gtk::Window) {
        for (button, way) in [(&self.forever, Way::Forever), (&self.trash, Way::Trash)] {
            let weak = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(this) = weak.upgrade()
                    && this.stage.get() == Stage::Asking
                {
                    this.start(way);
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.cancel.connect_clicked(move |_| {
            let Some(this) = weak.upgrade() else { return };
            if this.stage.get() == Stage::Deleting {
                this.halt();
            } else if let Some(window) = this.window.upgrade() {
                window.close();
            }
        });
        let weak = Rc::downgrade(self);
        self.issues.widget.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.list_issues();
            }
        });
        let held = Rc::clone(self);
        let closed = Cell::new(false);
        window.connect_close_request(move |_| {
            if held.stage.get() == Stage::Deleting {
                held.leaving.set(true);
                held.halt();
                return glib::Propagation::Stop;
            }
            held.halt();
            if !closed.replace(true) {
                let library = held.library.clone();
                soon(move || {
                    if let Some(library) = library.upgrade() {
                        library.window_closed();
                    }
                });
            }
            glib::Propagation::Proceed
        });
    }

    fn halt(&self) {
        self.stop.borrow().store(true, Ordering::Relaxed);
        self.cancel
            .set_sensitive(self.stage.get() != Stage::Deleting);
    }

    /// Count what there is to delete, and then ask how.
    async fn ask(self: Rc<Self>, asked: Asked, guard: Guard) {
        let weak = Rc::downgrade(&self);
        glib::timeout_add_local_once(PATIENCE, move || {
            if let Some(this) = weak.upgrade() {
                this.show();
            }
        });
        // A save changes the file, and would put it back later.
        let what = loop {
            let Some(library) = self.library.upgrade() else {
                return;
            };
            if !library.player.marks.is_saving() {
                break library.wanted(asked);
            }
            drop(library);
            glib::timeout_future(INTERVAL).await;
        };
        let stop = Arc::clone(&self.stop.borrow());
        let files = match &what {
            What::Files { files, .. } => {
                let files = files.iter().map(|(path, _)| path.clone());
                Some(files.collect::<Vec<_>>())
            }
            What::Folder(_) => None,
        };
        let find = gio::spawn_blocking(move || Deletion::find(what, &guard, &stop));
        let found = find.await.expect("counting files does not panic");
        let Some(library) = self.library.upgrade() else {
            return;
        };
        match found {
            // The window has closed.
            Err(Refusal::Stopped) => return,
            Err(Refusal::Because(reason)) => {
                self.text.set_text(tr!("This folder cannot be deleted."));
                self.refuse(&reason);
            }
            Ok(deletion) if deletion.steps(Way::Trash) == 0 => {
                self.text.set_text(tr!("There is nothing to delete."));
                self.refuse(&left_out(deletion.found()).join("\n\n"));
            }
            Ok(deletion) => {
                let (roots, lost) = library.stakes(&deletion.places());
                let found = deletion.found();
                self.text.set_text(&question(files.as_deref(), found));
                self.tell(&remarks(self.folder.is_some(), found, roots, lost));
                self.forever.set_visible(true);
                self.trash.set_visible(found.trash);
                self.stage.set(Stage::Asking);
                self.deletion.replace(Some(deletion));
            }
        }
        self.show();
    }

    /// Show the dialog, unless it has closed meanwhile, which stops whatever it does.
    fn show(&self) {
        if let Some(window) = self.window.upgrade()
            && !self.stop.borrow().load(Ordering::Relaxed)
        {
            window.present();
        }
    }

    /// Say why nothing can be deleted.
    fn refuse(&self, reason: &str) {
        self.tell(reason);
        self.stage.set(Stage::Done);
        self.cancel.set_label(tr!("Close"));
    }

    fn tell(&self, note: &str) {
        self.note.set_text(note);
        self.note.set_visible(!note.is_empty());
    }

    fn start(&self, way: Way) {
        let (Some(deletion), Some(library)) = (self.deletion.take(), self.library.upgrade()) else {
            return;
        };
        self.stage.set(Stage::Deleting);
        self.way.set(way);
        self.steps.set(deletion.steps(way));
        self.cancel.set_label(tr!("Stop"));
        self.forever.set_visible(false);
        self.trash.set_visible(false);
        self.note.set_visible(false);
        self.bar.set_visible(true);
        self.progress(0);
        self.stop.replace(library.delete(deletion, way));
    }

    fn progress(&self, done: usize) {
        let steps = self.steps.get();
        let text = match self.way.get() {
            // Translators: This counts files and folders that are moved to the trash.
            Way::Trash => tr!("Moved {done} of {steps}", done, steps),
            // Translators: This counts files and folders.
            Way::Forever => tr!("Deleted {done} of {steps}", done, steps),
        };
        self.text.set_text(&text);
        let [done, steps] = [done, steps.max(1)].map(|n| u32::try_from(n).unwrap_or(u32::MAX));
        self.bar.set_fraction(f64::from(done) / f64::from(steps));
    }

    /// Close, or show what is left.
    fn ended(&self, deleted: &Deleted) {
        self.stage.set(Stage::Done);
        let Some(window) = self.window.upgrade() else {
            return;
        };
        if deleted.left.is_empty() && !deleted.stopped || self.leaving.get() {
            window.close();
            return;
        }
        let left = deleted.left.iter().map(|(path, reason)| {
            let (reason, error) = match reason {
                Reason::Changed => {
                    let reason = tr!("It was changed or replaced meanwhile");
                    (reason.to_owned(), None)
                }
                Reason::NotEmpty => {
                    let reason = tr!("Something was added to it meanwhile");
                    (reason.to_owned(), None)
                }
                Reason::NoTrash(error) => (find(TRASH.1).to_owned(), Some(error)),
                Reason::Refused(error) => {
                    let reason = access_reason(error);
                    let reason = tr!("Cannot delete it: {reason}", reason);
                    (reason, Some(error))
                }
            };
            let error = error.map_or_else(|| reason.clone(), ToString::to_string);
            Issue::new(tr!("Failed to delete"), path, reason, error)
        });
        self.left.replace(left.collect());
        let left = deleted.left.len();
        self.text.set_text(match (deleted.stopped, left) {
            (true, _) => tr!("Stopped. What was deleted until then is gone."),
            (false, 1) if self.steps.get() == 1 => tr!("It could not be deleted."),
            (false, 1) => tr!("One of them could not be deleted."),
            (false, _) => tr!("Some of them could not be deleted."),
        });
        self.bar.set_visible(false);
        self.issues.set_count(left);
        self.issues.widget.set_visible(left > 0);
        self.cancel.set_label(tr!("Close"));
        self.cancel.set_sensitive(true);
        self.cancel.grab_focus();
    }

    fn list_issues(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let left = self.left.borrow();
        let rows = left.iter().take(MAX_ROWS as usize);
        let rows = rows.map(|issue| (issue.clone(), None::<FileId>)).collect();
        issues::open(&window, issues::LIBRARY_TITLE, rows, left.len(), |_| {});
    }
}
