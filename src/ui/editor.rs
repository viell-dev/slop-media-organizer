//! The tag editor reads a fixed list of files in the background. The library opens it as a
//! modal window on the selected files.

mod gain;
mod saving;

use std::{
    cell::RefCell,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    folder::{self, Album, Loaded, Loading, Progress, Records},
    grid::{CellId, Grid, Position, RecordId, Select},
    library::{FileId, Outcome},
    tags::{self, Custom, Kept, Metadata, Version},
};

use super::{
    View,
    appearance::Panel,
    canvas::Canvas,
    column_settings::{self, Table},
    custom_tags::CustomTags,
    dialog,
    icons::Icon,
    issues::{self, ListButton},
    library::printable,
    session::Hold,
    settings::Settings,
    soon,
};

/// The application's name, shown in the window title.
pub(super) const APP_NAME: &str = "Media Organizer";

/// How often loaded files are moved into the grid while files load.
const DELIVERY_INTERVAL: Duration = Duration::from_millis(50);

/// Loader threads. Reading tags mostly waits on storage, so this exceeds the core count of small
/// machines; on a network share, round trips rather than processing set the pace.
pub(super) const LOADER_THREADS: NonZeroUsize = NonZeroUsize::new(8).expect("nonzero");

/// A file to edit.
pub(super) struct File {
    pub(super) path: PathBuf,
    /// The file in the library, with what that keeps for it. There is none for a file that was
    /// not opened from there.
    pub(super) indexed: Option<(FileId, Kept)>,
    /// The album that the library has it in.
    pub(super) album: Option<Album>,
}

impl From<PathBuf> for File {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            indexed: None,
            album: None,
        }
    }
}

/// The files shown in the grid and the background work filling it.
struct Editor {
    window: glib::WeakRef<gtk::Window>,
    canvas: Canvas,
    /// The path of the file that the cursor is on.
    path: gtk::Entry,
    /// What cannot be used during a save or a calculation.
    parts: Vec<gtk::Widget>,
    status: gtk::Label,
    /// How many files a save changes.
    changes: gtk::Label,
    info: ListButton,
    issues: ListButton,
    /// Closes the window, or stops what is going on.
    cancel: gtk::Button,
    save: gio::SimpleAction,
    custom_tags: Rc<CustomTags>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// The files in the library, by record.
    indexed: Vec<Option<FileId>>,
    work: Option<Work>,
    loading: Option<Loading>,
    delivery: Option<glib::SourceId>,
    /// While a sign-out would lose something.
    unsaved: Option<Hold>,
    /// Runs once when the window has agreed to close.
    closed: Option<Box<dyn FnOnce(Versions)>>,
}

/// A save or a calculation, during which nothing else can be done.
struct Work {
    name: &'static str,
    /// Tells it to stop once it is set.
    stop: Arc<AtomicBool>,
}

/// The versions that each file had while it was open, in the order in which they were given. The
/// last one is the file as it was saved.
pub(super) type Versions = Vec<Vec<Version>>;

/// Open the editor on `files`, in that order, in a modal window over `parent`. `paths` keeps the editor's column
/// layout, and `custom_tags` are the custom tags it has columns for. `settings`
/// say how it works. `connect` gives the canvas access to the library’s words and split rules.
///
/// `closed` runs after the window has closed: once a running save has finished and the user has
/// agreed to discard any unsaved edits.
pub(super) fn open_dialog(
    parent: &gtk::Window,
    files: Vec<File>,
    paths: &super::library::Paths,
    custom_tags: &Rc<CustomTags>,
    settings: &Settings,
    connect: impl FnOnce(&Canvas),
    closed: impl FnOnce(Versions) + 'static,
) -> gtk::Window {
    let view = super::build(Editor::empty_grid(&custom_tags.current()));
    let title = match files.len() {
        1 => "Edit Tags of 1 File".to_owned(),
        count => format!("Edit Tags of {count} Files"),
    };
    let (width, height) = size_over(parent);
    let window = dialog::headed(parent, Icon::EditTags, &title, width);
    dialog::set_panel(&window, Panel::Files);
    window.set_default_height(height);
    window.set_child(Some(&view.layout));
    // Application shortcuts such as Ctrl+S reach only windows the application knows.
    window.set_application(parent.application().as_ref());
    let editor = Editor::new(
        &window,
        &view,
        custom_tags,
        settings,
        paths.settings.clone(),
    );
    connect(&view.canvas);
    // The settings name the custom tags' columns, which the grid has by now.
    view.canvas
        .configure_column_settings(Table::EditTags, paths.editor_columns.clone());
    view.path_row.set_visible(true);
    editor.install_actions(&window, &view);
    editor.state.borrow_mut().closed = Some(Box::new(closed));
    editor.open(files);
    window.present();
    window
}

/// Show the columns of custom tags that are new from now on, as the tables do that are always open.
/// The editor has its settings at `columns`.
pub(super) fn show_new_tags(custom_tags: &CustomTags, columns: PathBuf) {
    let known = RefCell::new(custom_tags.current());
    custom_tags.connect(move |custom| {
        let known = known.replace(custom.clone());
        if custom.iter().any(|tag| known.get(tag.id).is_none()) {
            let grid = Editor::empty_grid(&known);
            let shown = column_settings::show_new_tags(&columns, Table::EditTags, grid, |grid| {
                grid.reshape_source(|records: &mut Records| records.set_custom(custom))
            });
            if let Err(error) = shown {
                eprintln!("Could not change the columns of the tag editor: {error}");
            }
        }
        true
    });
}

/// The size to open at: most of the window that it is over.
fn size_over(parent: &gtk::Window) -> (i32, i32) {
    let part = |size: i32, tenths: i32, least| (size * tenths / 10).max(least);
    (part(parent.width(), 9, 640), part(parent.height(), 8, 400))
}

impl Editor {
    fn new(
        window: &gtk::Window,
        view: &View,
        custom_tags: &Rc<CustomTags>,
        settings: &Settings,
        settings_path: PathBuf,
    ) -> Rc<Self> {
        let canvas = view.canvas.clone();
        canvas.follow_custom_tags(custom_tags, |grid, custom| {
            grid.reshape_source(|records: &mut Records| records.set_custom(custom))
        });
        canvas.set_name_options(settings.names.clone());
        canvas.set_split_rules(settings.splitting.clone());
        let editor = Rc::new(Self {
            window: window.downgrade(),
            canvas,
            path: view.path.clone(),
            parts: view.parts.clone(),
            status: view.status.clone(),
            changes: view.changes.clone(),
            info: view.info.clone(),
            issues: view.issues.clone(),
            cancel: gtk::Button::with_label("Cancel"),
            save: gio::SimpleAction::new("save", None),
            custom_tags: Rc::clone(custom_tags),
            state: RefCell::default(),
        });
        editor.changes.set_tooltip_text(Some(
            "A save also writes the open files without an edit in which the settings under Metadata \
             in Files and Tag Mapping change something",
        ));
        // Reading, saving and edits raise issues, and editing a file can settle its own.
        let weak = Rc::downgrade(&editor);
        editor.canvas.connect_grid_changed(move || {
            if let Some(editor) = weak.upgrade() {
                editor.review();
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.info.widget.connect_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.list_changes(settings_path.clone());
            }
        });
        let weak = Rc::downgrade(&editor);
        editor.issues.widget.connect_clicked(move |_| {
            if let Some(editor) = weak.upgrade() {
                editor.list_issues();
            }
        });
        editor
    }

    /// Show what a save would do to the files.
    fn review(&self) {
        let (issues, files, edited, others) = self.canvas.read_grid(|grid| {
            grid.source::<Records>().map_or((0, 0, 0, 0), |records| {
                records.review(grid.changes());
                let others = records.other_count();
                (
                    records.issue_count(),
                    records.preview_count(grid.unseen_changes()),
                    records.edited_files(),
                    others,
                )
            })
        });
        self.show_path();
        self.issues.set_count(issues);
        self.info.set_files(files);
        let state = self.state.borrow();
        // The numbers change with every file that is read or written.
        let busy = state.loading.is_some() || state.work.is_some();
        let changes = if busy {
            String::new()
        } else {
            changes(edited, others)
        };
        self.changes.set_visible(!changes.is_empty());
        self.changes.set_text(&changes);
        let unsaved = edited > 0 || state.work.is_some();
        drop(state);
        let hold = &mut self.state.borrow_mut().unsaved;
        if !unsaved {
            *hold = None;
        } else if hold.is_none() {
            let reason = "The tag editor has changes that are not saved";
            *hold = Some(Hold::new(self.window().as_ref(), reason));
        }
    }

    /// Show the path of the file that the cursor is on.
    fn show_path(&self) {
        let path = self.canvas.read_grid(|grid| {
            let path = grid
                .source::<Records>()?
                .path(grid.cell(grid.cursor()?).record);
            Some(printable(&path.to_string_lossy()))
        });
        let path = path.unwrap_or_default();
        if self.path.text() != path {
            self.path.set_text(&path);
            // The end, with the name of the file, is what tells one from another.
            self.path.set_position(-1);
        }
    }

    fn list_changes(&self, settings: PathBuf) {
        let Some(window) = self.window() else { return };
        if !self.canvas.commit_edit() {
            return;
        }
        // The usual review runs at idle, after the click that committed an open cell.
        self.review();
        let previews = self.canvas.read_grid(|grid| {
            let records = grid.source::<Records>();
            records.map_or_else(Vec::new, |records| records.previews(grid.unseen_changes()))
        });
        if previews.is_empty() {
            return;
        }
        let canvas = self.canvas.downgrade();
        issues::preview(&window, previews, settings, move |files| {
            if let Some(canvas) = canvas.upgrade() {
                select_files(&canvas, &files);
            }
        });
    }

    /// List the issues in their own window, from which the files of some can be selected here.
    fn list_issues(&self) {
        let Some(window) = self.window() else {
            return;
        };
        let issues: Vec<_> = self.canvas.read_grid(|grid| {
            let records = grid.source::<Records>();
            let issues = records.map_or_else(Vec::new, Records::issues).into_iter();
            issues.map(|(issue, file)| (issue, Some(file))).collect()
        });
        let total = issues.len();
        let canvas = self.canvas.downgrade();
        issues::open(&window, issues::EDITOR_TITLE, issues, total, move |files| {
            if let Some(canvas) = canvas.upgrade() {
                select_files(&canvas, &files);
            }
        });
    }

    /// An empty grid with the file columns and those of the custom tags.
    fn empty_grid(custom: &Custom) -> Grid {
        Grid::new(Box::new(Records::new(
            PathBuf::new(),
            Vec::new(),
            custom.clone(),
        )))
    }

    /// Show `files` in that order and start reading their tags.
    ///
    /// The Folder column is relative to the deepest folder containing them all.
    fn open(self: &Rc<Self>, files: Vec<File>) {
        if self.state.borrow().work.is_some() {
            return;
        }
        self.stop();
        let custom = self.custom_tags.current();
        let (records, indexed) = records(files, custom.clone());
        let files = records.paths();
        let progress = records.progress();
        self.canvas.set_grid(Grid::new(Box::new(records)));
        self.status.set_text(&status(progress));
        self.state.borrow_mut().indexed = indexed;
        if progress.done() {
            return;
        }

        let (sender, receiver) = mpsc::channel();
        let read = move |path: &Path| tags::read(path, &custom);
        let deliver_all = move |loaded| sender.send(loaded).is_ok();
        let loading = folder::load(files, LOADER_THREADS, read, deliver_all);
        let editor = Rc::downgrade(self);
        let delivery =
            glib::timeout_add_local(DELIVERY_INTERVAL, move || deliver(&editor, &receiver));
        let mut state = self.state.borrow_mut();
        state.loading = Some(loading);
        state.delivery = Some(delivery);
    }

    fn window(&self) -> Option<gtk::Window> {
        self.window.upgrade()
    }

    async fn confirm_discard(&self) -> bool {
        if self.state.borrow().work.is_some() {
            return false;
        }
        // Text typed into an open editor counts as an edit, as it would on clicking elsewhere.
        self.canvas.commit_edit();
        let edits = self.canvas.pending_edits();
        if edits == 0 {
            return true;
        }
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message("Discard unsaved edits?")
            .detail(format!(
                "{} {} not been saved.",
                count(edits, "edited cell", "edited cells"),
                if edits == 1 { "has" } else { "have" },
            ))
            .buttons(["Cancel", "Discard Edits"])
            .cancel_button(0)
            .default_button(0)
            .build();
        dialog.choose_future(self.window().as_ref()).await == Ok(1)
    }

    /// Stop background work and save the column layout as the window closes, then run the
    /// closing callback once the window is gone.
    fn closing(&self) {
        self.canvas.discard_pastes(None);
        self.stop();
        self.canvas.flush_column_settings();
        let mut state = self.state.borrow_mut();
        state.unsaved = None;
        if let Some(closed) = state.closed.take() {
            let versions = self.canvas.read_grid(versions);
            soon(move || closed(versions));
        }
    }

    /// Move loaded files into the grid. Stops once every file has been delivered.
    fn receive(&self, receiver: &Receiver<Loaded<Metadata>>) -> glib::ControlFlow {
        let mut batch = Vec::new();
        let finished = loop {
            match receiver.try_recv() {
                Ok(loaded) => batch.push(loaded),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        if batch.is_empty() && !finished {
            return glib::ControlFlow::Continue;
        }
        let progress = self.canvas.update_source(|records: &mut Records| {
            for loaded in batch {
                records.set(loaded.record, loaded.result);
            }
            records.progress()
        });
        let Some(progress) = progress else {
            return glib::ControlFlow::Break;
        };
        self.status.set_text(&status(progress));
        if finished || progress.done() {
            let mut state = self.state.borrow_mut();
            state.loading = None;
            // Returning `Break` removes the source, so it must not be removed again.
            state.delivery = None;
            drop(state);
            self.review();
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    }

    /// Stop reading files. Workers finish the files they are reading and exit.
    fn stop(&self) {
        let mut state = self.state.borrow_mut();
        if let Some(loading) = state.loading.take() {
            loading.cancel();
        }
        if let Some(delivery) = state.delivery.take() {
            delivery.remove();
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn deliver(editor: &Weak<Editor>, receiver: &Receiver<Loaded<Metadata>>) -> glib::ControlFlow {
    let Some(editor) = editor.upgrade() else {
        return glib::ControlFlow::Break;
    };
    editor.receive(receiver)
}

/// The records of `files`, which are still to be read, and what the files are in the library. Their
/// folders are relative to the deepest one that has them all.
pub(super) fn records(files: Vec<File>, custom: Custom) -> (Records, Vec<Option<FileId>>) {
    let albums = files.iter().map(|file| file.album.clone()).collect();
    let (files, indexed): (Vec<_>, Vec<_>) = files
        .into_iter()
        .map(|file| (file.path, file.indexed))
        .unzip();
    let (indexed, kept) = indexed.into_iter().map(Option::unzip).unzip();
    let root = common_folder(&files);
    let relative = files
        .iter()
        .map(|file| file.strip_prefix(&root).unwrap_or(file).to_owned())
        .collect();
    let records = Records::new(root, relative, custom);
    (records.with_library(kept).with_albums(albums), indexed)
}

/// The versions that the files of a grid had while it was open.
pub(super) fn versions(grid: &Grid) -> Versions {
    let records = grid.source::<Records>().expect("the grid has the files");
    let files = (0..records.progress().total).map(RecordId);
    files.map(|file| records.versions(file).to_vec()).collect()
}

/// Take what became of the edits of a file, and return whether they were saved.
pub(super) fn settle(grid: &mut Grid, outcome: Outcome) -> bool {
    let Outcome {
        record,
        tags,
        result,
    } = outcome;
    let saved = result.is_ok();
    grid.update_source(|records: &mut Records| records.saved(record, tags, result));
    if saved {
        grid.mark_saved(record);
    }
    saved
}

/// The deepest folder containing every file, or the root of the file system.
fn common_folder(files: &[PathBuf]) -> PathBuf {
    let mut folders = files.iter().filter_map(|file| file.parent());
    let Some(first) = folders.next() else {
        return PathBuf::new();
    };
    folders.fold(first.to_owned(), |common, folder| {
        common
            .components()
            .zip(folder.components())
            .take_while(|(a, b)| a == b)
            .map(|(component, _)| component)
            .collect()
    })
}

/// Select the whole rows of `files`, with the first of them scrolled into view.
fn select_files(canvas: &Canvas, files: &[RecordId]) {
    canvas.with_grid(|grid| {
        let field = grid.field(0);
        let mut rows: Vec<_> = files
            .iter()
            .filter_map(|&record| grid.position(CellId { record, field }))
            .map(|position| position.row)
            .collect();
        rows.sort_unstable();
        // Neighbouring rows make one range, so that selecting many files stays fast.
        for (index, run) in rows.chunk_by(|a, b| a + 1 == *b).enumerate() {
            let at = |row| Position { row, column: 0 };
            let how = if index == 0 {
                Select::Replace
            } else {
                Select::Add
            };
            grid.select_row_at(at(run[0]), how);
            if let [_, .., last] = run {
                grid.select_row_at(at(*last), Select::Extend);
            }
        }
    });
    canvas.reveal_cursor();
    canvas.grab_focus();
}

/// The status line for reading the files' tags, which is empty once they are read.
fn status(progress: Progress) -> String {
    if progress.done() {
        return String::new();
    }
    let read = progress.loaded + progress.failed;
    format!(
        "Reading tags: {read} of {}",
        count(progress.total, "file", "files")
    )
}

/// How many files a save changes: those with an edit, and others.
fn changes(edited: usize, others: usize) -> String {
    let edited_files = || count(edited, "edited file", "edited files");
    match (edited, others) {
        (0, 0) => String::new(),
        (_, 0) => format!("Save changes {}", edited_files()),
        (0, _) => format!(
            "Save changes {} without an edit",
            count(others, "file", "files")
        ),
        _ => format!(
            "Save changes {} and {}",
            edited_files(),
            count(others, "other", "others")
        ),
    }
}

pub(super) fn count<T: Copy + std::fmt::Display + PartialEq + From<u8>>(
    number: T,
    one: &str,
    many: &str,
) -> String {
    let noun = if number == T::from(1) { one } else { many };
    format!("{number} {noun}")
}

#[cfg(test)]
pub(super) mod tests;
