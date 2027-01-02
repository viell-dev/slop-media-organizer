//! The tag editor reads a fixed list of files in the background. The library opens it as a
//! modal window on the selected files.

mod gain;
pub(super) mod saving;
mod tempo;

use std::{
    cell::RefCell,
    collections::HashSet,
    mem,
    num::NonZeroUsize,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::AtomicBool,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    folder::{self, Album, Loaded, Loading, Opened, Progress, Records},
    grid::{CellId, Grid, Position, RecordId, Select},
    library::FileId,
    subtracks::{self, Beside},
    tags::{self, Custom, Kept, Metadata, Version},
    tr, tr_count,
};

use super::{
    View,
    appearance::Panel,
    canvas::Canvas,
    cells::Cells,
    column_settings::{self, FileView, Table},
    custom_tags::CustomTags,
    dialog,
    frame::Frame,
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
pub(super) const DELIVERY_INTERVAL: Duration = Duration::from_millis(50);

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
    /// Whether to open the file itself, and which of the songs within it.
    pub(super) opened: Opened,
}

/// The tags of a file, with the sheet beside it if songs within the file are open.
pub(super) type Read = (Metadata, Option<Beside>);

impl From<PathBuf> for File {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            indexed: None,
            album: None,
            opened: Opened {
                file: true,
                ..Opened::default()
            },
        }
    }
}

/// What shows the cells of an editor and takes the edits: the table, or the form of the wizard.
pub(super) trait Front {
    /// Show these files from now on.
    fn set_grid(&self, grid: Grid);
    /// Take text that is still being typed for an edit. It returns `false` if that is refused. The
    /// status line has the reason then.
    fn commit_edit(&self) -> bool;
    /// Give up what the clipboard was asked for, and say so with this message.
    fn discard_pastes(&self, message: Option<&str>);
    /// Go to these files, about which the user has read something.
    fn show_files(&self, files: &[RecordId]);
    /// The files that a calculation is for.
    fn chosen(&self) -> Vec<RecordId>;
    /// Add calculations specific to this view to the shared menu.
    fn add_calculations(
        &self,
        _editor: &Rc<Editor>,
        _actions: &gio::SimpleActionGroup,
        _menu: &gio::Menu,
    ) {
    }
    fn take_focus(&self);
    /// The window closes for good.
    fn close(&self);
}

/// The files that are edited in a window, and the background work for them.
pub(super) struct Editor {
    window: glib::WeakRef<gtk::Window>,
    cells: Cells,
    front: Box<dyn Front>,
    /// The path of the file that the cursor is on.
    path: gtk::Entry,
    /// What cannot be used during a save or a calculation.
    parts: Vec<gtk::Widget>,
    status: gtk::Label,
    /// How many files a save changes.
    changes: gtk::Label,
    info: ListButton,
    issues: ListButton,
    review_edits: gtk::Button,
    /// Closes the window, or stops what is going on.
    cancel: gtk::Button,
    save: gio::SimpleAction,
    custom_tags: Rc<CustomTags>,
    /// Where a list of subtracks goes that a save takes out of the tags.
    subtracks_beside: bool,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    /// What the files are in the library, in the order in which they were given.
    indexed: Vec<Option<FileId>>,
    work: Option<Work>,
    /// How many files were saved in the last batch that left edits behind.
    saved: Option<usize>,
    loading: Option<Loading>,
    delivery: Option<glib::SourceId>,
    /// While a sign-out would lose something.
    unsaved: Option<Hold>,
    /// Runs once when the window has agreed to close.
    closed: Option<Box<dyn FnOnce(Versions)>>,
}

/// A save or a calculation, during which nothing else can be done.
struct Work {
    /// What the status says if the window is to close before it is done.
    unfinished: &'static str,
    /// Tells it to stop once it is set.
    stop: Arc<AtomicBool>,
}

/// The versions that each file had while it was open, in the order in which they were given. The
/// last one is the file as it was saved.
pub(super) type Versions = Vec<Vec<Version>>;

/// Open the editor on `files` in that order, in a modal window over `parent`. The view they came
/// from chooses the editor's columns, and `custom_tags` are the custom tags it has columns for. `settings`
/// say how it works. `connect` gives the canvas access to the library’s words and split rules.
///
/// `closed` runs after the window has closed: once a running save has finished and the user has
/// agreed to discard any unsaved edits.
pub(super) fn open_dialog(
    parent: &gtk::Window,
    (files, view): (Vec<File>, FileView),
    paths: &super::library::Paths,
    custom_tags: &Rc<CustomTags>,
    settings: &Settings,
    connect: impl FnOnce(&Frame),
    closed: impl FnOnce(Versions) + 'static,
) -> gtk::Window {
    let View { canvas, frame } = table(custom_tags);
    // The settings name the custom tags' columns, which the grid has by now.
    canvas.configure_column_settings(Table::EditTags, paths.editor_columns.clone());
    canvas.set_files(empty_grid(&custom_tags.current()), view);
    let title = title(&files);
    let window = window(parent, Icon::EditTags, &title, &frame);
    let front = Box::new(canvas);
    let own = paths.settings.clone();
    let editor = Editor::new(&window, &frame, front, custom_tags, settings, own);
    editor.start(&window, files, closed);
    connect(&frame);
    window.present();
    window
}

/// An empty table that has a column for each custom tag, also as these change.
fn table(custom_tags: &Rc<CustomTags>) -> View {
    let view = super::build(empty_grid(&custom_tags.current()));
    view.canvas.follow_custom_tags(custom_tags, |grid, custom| {
        grid.reshape_source(|records: &mut Records| records.set_custom(custom))
    });
    view
}

/// The window of an editor, over most of `parent`.
pub(super) fn window(parent: &gtk::Window, icon: Icon, title: &str, frame: &Frame) -> gtk::Window {
    let (width, height) = size_over(parent);
    let window = dialog::headed(parent, icon, title, width);
    dialog::set_panel(&window, Panel::Files);
    window.set_default_size(width, height);
    window.set_child(Some(&frame.layout));
    frame.path_row.set_visible(true);
    window
}

impl Front for Canvas {
    fn set_grid(&self, grid: Grid) {
        Canvas::set_grid(self, grid);
    }

    fn commit_edit(&self) -> bool {
        Canvas::commit_edit(self)
    }

    fn discard_pastes(&self, message: Option<&str>) {
        Canvas::discard_pastes(self, message);
    }

    fn show_files(&self, files: &[RecordId]) {
        select_files(self, files);
    }

    /// Those with a selected cell.
    fn chosen(&self) -> Vec<RecordId> {
        self.read_grid(Grid::touched_records)
    }

    fn add_calculations(
        &self,
        editor: &Rc<Editor>,
        actions: &gio::SimpleActionGroup,
        menu: &gio::Menu,
    ) {
        editor.tempo_menu(actions, menu);
        let menu = menu.clone();
        self.set_context_menu(move |_| menu.clone().upcast());
    }

    fn take_focus(&self) {
        self.grab_focus();
    }

    fn close(&self) {
        self.flush_column_settings();
    }
}

/// Show the columns of custom tags that are new from now on, as the tables do that are always open.
/// The editor has its settings at `columns`.
pub(super) fn show_new_tags(custom_tags: &CustomTags, columns: PathBuf) {
    let known = RefCell::new(custom_tags.current());
    custom_tags.connect(move |custom| {
        let known = known.replace(custom.clone());
        if custom.iter().any(|tag| known.get(tag.id).is_none()) {
            let grid = empty_grid(&known);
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
    /// The editor of what `front` shows within `frame`.
    pub(super) fn new(
        window: &gtk::Window,
        frame: &Frame,
        front: Box<dyn Front>,
        custom_tags: &Rc<CustomTags>,
        settings: &Settings,
        settings_path: PathBuf,
    ) -> Rc<Self> {
        let cells = frame.cells.clone();
        cells.set_name_options(settings.names.clone());
        cells.set_settings_path(settings_path.clone());
        cells.set_split_rules(settings.splitting.clone());
        let editor = Rc::new(Self {
            window: window.downgrade(),
            cells,
            front,
            path: frame.path.clone(),
            parts: frame.parts.clone(),
            status: frame.status.clone(),
            changes: frame.changes.clone(),
            info: frame.info.clone(),
            issues: frame.issues.clone(),
            review_edits: gtk::Button::builder()
                .label(tr!("Review Edits"))
                .visible(false)
                .build(),
            cancel: gtk::Button::with_label(tr!("Cancel")),
            save: gio::SimpleAction::new("save", None),
            custom_tags: Rc::clone(custom_tags),
            subtracks_beside: settings.subtracks_beside,
            state: RefCell::default(),
        });
        editor.changes.set_tooltip_text(Some(tr!(
            "Saving also writes the open files without an edit in which the settings under Metadata \
             in Files and Tag Mapping change something"
        )));
        // Reading, saving and edits raise issues, and editing a file can settle its own.
        let weak = Rc::downgrade(&editor);
        editor.cells.connect_changed(move || {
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
        editor.install_actions(window, frame);
        editor
    }

    /// Read `files`, and have `closed` run once the window has closed.
    pub(super) fn start(
        self: &Rc<Self>,
        window: &gtk::Window,
        files: Vec<File>,
        closed: impl FnOnce(Versions) + 'static,
    ) {
        self.connect_close(window);
        self.state.borrow_mut().closed = Some(Box::new(closed));
        self.open(files);
    }

    /// Show what a save would do to the files.
    fn review(&self) {
        let review = |grid: &Grid| {
            let records = grid.source::<Records>()?;
            records.review(grid.changes());
            let edited = Edited {
                files: records.edited_files(),
                songs: records.edited_songs(),
                others: records.other_count(),
            };
            let files = records.preview_count(grid.unseen_changes());
            Some((records.issue_count(), files, edited))
        };
        let (issues, files, edited) = review(&self.cells.grid()).unwrap_or_default();
        let edits = self.cells.grid().pending_edits();
        self.show_path();
        self.issues.set_count(issues);
        self.info.set_files(files);
        let state = self.state.borrow();
        // The numbers change with every file that is read or written.
        let busy = state.loading.is_some() || state.work.is_some();
        let blocked = !busy && state.saved.is_some() && self.has_blocked_edits();
        self.review_edits.set_visible(blocked);
        let changes = if busy { String::new() } else { changes(edited) };
        self.changes.set_visible(!changes.is_empty());
        self.changes.set_text(&changes);
        let unsaved = edits > 0 || state.work.is_some();
        drop(state);
        let hold = &mut self.state.borrow_mut().unsaved;
        if !unsaved {
            *hold = None;
        } else if hold.is_none() {
            let reason = tr!("The tag editor has changes that are not saved");
            *hold = Some(Hold::new(self.window().as_ref(), reason));
        }
    }

    /// Show the path of the file that the cursor is on.
    fn show_path(&self) {
        let path = |grid: &Grid| {
            let path = grid
                .source::<Records>()?
                .path(grid.cell(grid.cursor()?).record);
            Some(printable(&path.to_string_lossy()))
        };
        let path = path(&self.cells.grid()).unwrap_or_default();
        if self.path.text() != path {
            self.path.set_text(&path);
            // The end, with the name of the file, is what tells one from another.
            self.path.set_position(-1);
        }
    }

    fn list_changes(self: &Rc<Self>, settings: PathBuf) {
        let Some(window) = self.window() else { return };
        if !self.front.commit_edit() {
            return;
        }
        // The usual review runs at idle, after the click that committed an open cell.
        self.review();
        let previews = |grid: &Grid| {
            let records = grid.source::<Records>();
            records.map_or_else(Vec::new, |records| records.previews(grid.unseen_changes()))
        };
        let previews = previews(&self.cells.grid());
        if !previews.is_empty() {
            issues::preview(&window, previews, settings, self.showing_files());
        }
    }

    /// What goes to files that the user chooses in another window.
    fn showing_files(self: &Rc<Self>) -> impl Fn(Vec<RecordId>) + 'static {
        let editor = Rc::downgrade(self);
        move |files| {
            if let Some(editor) = editor.upgrade() {
                editor.front.show_files(&files);
            }
        }
    }

    /// List the issues in their own window, from which the files of some can be selected here.
    fn list_issues(self: &Rc<Self>) {
        let Some(window) = self.window() else {
            return;
        };
        let issues = |grid: &Grid| {
            let records = grid.source::<Records>();
            let issues = records.map_or_else(Vec::new, Records::issues).into_iter();
            issues.map(|(issue, file)| (issue, Some(file))).collect()
        };
        let issues: Vec<_> = issues(&self.cells.grid());
        let total = issues.len();
        let show = self.showing_files();
        issues::open(&window, issues::EDITOR_TITLE, issues, total, show);
    }

    /// Show `files` in that order and start reading their tags.
    ///
    /// The Folder column is relative to the deepest folder containing them all.
    fn open(self: &Rc<Self>, files: Vec<File>) {
        self.state.borrow_mut().saved = None;
        if self.state.borrow().work.is_some() {
            return;
        }
        self.stop();
        let custom = self.custom_tags.current();
        let expanded: Vec<_> = files.iter().map(|file| file.opened.expanded).collect();
        let (records, indexed) = records(files, custom.clone());
        let records = records.with_subtracks_beside(self.subtracks_beside);
        let rows = records.files();
        let progress = records.progress();
        let reading = (!progress.done()).then(|| load(&records, custom));
        let mut grid = Grid::new(Box::new(records));
        for (row, _) in rows.iter().zip(expanded).filter(|(_, expanded)| *expanded) {
            grid.set_expanded(*row, true);
        }
        self.front.set_grid(grid);
        self.status.set_text(&status(progress));
        self.state.borrow_mut().indexed = indexed;
        let Some((loading, receiver)) = reading else {
            return;
        };

        let editor = Rc::downgrade(self);
        let delivery = glib::timeout_add_local(DELIVERY_INTERVAL, move || {
            let Some(editor) = editor.upgrade() else {
                return glib::ControlFlow::Break;
            };
            editor.receive(&receiver)
        });
        let mut state = self.state.borrow_mut();
        state.loading = Some(loading);
        state.delivery = Some(delivery);
    }

    fn window(&self) -> Option<gtk::Window> {
        self.window.upgrade()
    }

    /// The number of values that closing the window would lose.
    fn unsaved(&self) -> usize {
        // Text that is still being typed counts as an edit, as it would on clicking elsewhere, and
        // also if it cannot be entered.
        let refused = !self.front.commit_edit();
        self.cells.grid().pending_edits() + usize::from(refused)
    }

    /// Ask whether to lose so many values.
    async fn confirm_discard(&self, edits: usize) -> bool {
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(tr!("Discard unsaved edits?"))
            .detail(tr_count!(
                "{edits} edited cell has not been saved.",
                "{edits} edited cells have not been saved.",
                edits
            ))
            .buttons([tr!("Cancel"), tr!("Discard Edits")])
            .cancel_button(0)
            .default_button(0)
            .build();
        dialog.choose_future(self.window().as_ref()).await == Ok(1)
    }

    /// Stop background work and save the column layout as the window closes, then run the
    /// closing callback once the window is gone.
    fn closing(&self) {
        self.front.discard_pastes(None);
        self.stop();
        self.front.close();
        let mut state = self.state.borrow_mut();
        state.unsaved = None;
        if let Some(closed) = state.closed.take() {
            let versions = versions(&self.cells.grid());
            soon(move || closed(versions));
        }
    }

    /// Move loaded files into the grid. Stops once every file has been delivered.
    fn receive(&self, receiver: &Receiver<Loaded<Read>>) -> glib::ControlFlow {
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
        let progress = self.cells.update_source(|records| loaded(records, batch));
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

/// An empty grid with the file columns and those of the custom tags.
pub(super) fn empty_grid(custom: &Custom) -> Grid {
    Grid::new(Box::new(Records::new(
        PathBuf::new(),
        Vec::new(),
        custom.clone(),
    )))
}

/// The records of `files` and of the songs within them, which are still to be read, and what the
/// files are in the library. Their folders are relative to the deepest one that has them all.
pub(super) fn records(mut files: Vec<File>, custom: Custom) -> (Records, Vec<Option<FileId>>) {
    let opened = files.iter_mut().map(|file| mem::take(&mut file.opened));
    let opened = opened.collect();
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
    let records = records.with_library(kept).with_albums(albums);
    (records.with_songs(opened), indexed)
}

/// Read each file once for the tag editor or the calculation of `ReplayGain`. Deliver it by the
/// first record of the file, which can be a song in it.
pub(super) fn load(records: &Records, custom: Custom) -> (Loading, Receiver<Loaded<Read>>) {
    let rows = records.files();
    let files = records.paths();
    let with_songs = rows
        .iter()
        .zip(&files)
        .filter(|(row, _)| !records.songs_beside(**row).is_empty());
    let with_songs: HashSet<_> = with_songs.map(|(_, file)| file.clone()).collect();
    let read = move |path: &Path| {
        if with_songs.contains(path) {
            let sheet = Beside::read(path)?;
            return Ok((tags::read(path, &custom)?, sheet));
        }
        let data = tags::read(path, &custom)?;
        // A save can move a list in the tags, unless there is a sheet beside the file already.
        let sheet = subtracks::in_tags(&data).then(|| Beside::known(path));
        Ok((data, sheet.flatten()))
    };
    let (sender, receiver) = mpsc::channel();
    let loading = folder::load(files, LOADER_THREADS, read, move |mut loaded| {
        loaded.record = rows[loaded.record.0 as usize];
        sender.send(loaded).is_ok()
    });
    (loading, receiver)
}

/// Take what was read of these files and the songs within them.
pub(super) fn loaded(records: &mut Records, batch: Vec<Loaded<Read>>) -> Progress {
    for Loaded { record, result } in batch {
        let result = result.map(|(data, sheet)| {
            records.set_sheet(record, sheet);
            data
        });
        records.set(record, result);
    }
    records.progress()
}

/// The versions that the files of a grid had while it was open.
pub(super) fn versions(grid: &Grid) -> Versions {
    let records = grid.source::<Records>().expect("the grid has the files");
    let files = records.files().into_iter();
    files.map(|file| records.versions(file).to_vec()).collect()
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
    tr_count!(
        "Reading tags: {read} of {all} file",
        "Reading tags: {read} of {all} files",
        all = progress.total,
        read = progress.loaded + progress.failed
    )
}

/// The title of the window that these files are opened in.
fn title(files: &[File]) -> String {
    let songs: usize = files.iter().map(|file| file.opened.songs.len()).sum();
    let files = files.iter().filter(|file| file.opened.file).count();
    match (files, songs) {
        (_, 0) => tr_count!(
            "Edit Tags of {files} File",
            "Edit Tags of {files} Files",
            files
        ),
        (0, _) => tr_count!(
            "Edit Tags of {songs} Subtrack",
            "Edit Tags of {songs} Subtracks",
            songs
        ),
        _ => tr!(
            // Translators: The values include the nouns: “Edit Tags of 2 Files and 3 Subtracks”.
            "Edit Tags of {files} and {subtracks}",
            files = tr_count!(
                // Translators: Part of “Edit Tags of 2 Files and 3 Subtracks”.
                "{files} File",
                "{files} Files",
                files
            ),
            subtracks = tr_count!(
                // Translators: Part of “Edit Tags of 2 Files and 3 Subtracks”.
                "{songs} Subtrack",
                "{songs} Subtracks",
                songs
            )
        ),
    }
}

/// How many files and songs a save changes that have an edit, and how many files without one.
#[derive(Clone, Copy, Default)]
struct Edited {
    files: usize,
    songs: usize,
    others: usize,
}

/// What a save changes.
fn changes(edited: Edited) -> String {
    let Edited {
        files,
        songs,
        others,
    } = edited;
    let files = (files > 0).then(|| {
        tr_count!(
            // Translators: Part of “Saving will change 2 edited files and 3 others”.
            "{files} edited file",
            "{files} edited files",
            files
        )
    });
    let songs = (songs > 0).then(|| {
        tr_count!(
            // Translators: Part of “Saving will change 2 edited subtracks and 3 other files”.
            "{songs} edited subtrack",
            "{songs} edited subtracks",
            songs
        )
    });
    let rest = (others > 0).then(|| {
        if songs.is_none() {
            tr_count!(
                // Translators: Part of “Saving will change 2 edited files and 3 others”.
                "{others} other",
                "{others} others",
                others
            )
        } else {
            tr_count!(
                // Translators: Part of “Saving will change 2 edited subtracks and 3 other files”.
                "{others} other file",
                "{others} other files",
                others
            )
        }
    });
    let parts: Vec<_> = [files, songs, rest].into_iter().flatten().collect();
    match &parts[..] {
        [] => String::new(),
        [_] if others > 0 => tr_count!(
            "Saving will change {others} file without an edit",
            "Saving will change {others} files without an edit",
            others
        ),
        [edited] => tr!(
            // Translators: {edited} is “2 edited files” or “3 edited subtracks”.
            "Saving will change {edited}",
            edited
        ),
        [first, last] => tr!(
            // Translators: The values include the nouns: “2 edited files and 3 others”.
            "Saving will change {first} and {last}",
            first,
            last
        ),
        [first, second, last, ..] => tr!(
            // Translators: “1 edited file, 2 edited subtracks and 3 other files”.
            "Saving will change {first}, {second} and {last}",
            first,
            second,
            last
        ),
    }
}

#[cfg(test)]
pub(super) mod tests;
