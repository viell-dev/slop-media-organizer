//! The library window: library folders in a navigation pane, their files in a list that selects
//! whole files, and the tag editor opened on the selection.
//!
//! The index lives on a background thread. The window keeps its own copy of the entries, shares
//! them with the file list, and updates both as the thread reports changes.

mod navigation;
mod worker;

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    fmt::Write as _,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, TryRecvError},
    },
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    grid::Grid,
    library::{Content, Entry, Event, FileId, Files, Root, RootId, folders},
};

use self::{
    navigation::{Navigation, Target},
    worker::{Job, Message},
};
use super::{
    MAX_ROWS,
    canvas::{Canvas, MENUS},
    editor::{self, APP_NAME, UndoHistory, count},
};

/// How often the window collects news from the index thread while it has work.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Where the library keeps its data and settings.
#[derive(Clone, Debug)]
pub(super) struct Paths {
    /// The index database.
    pub(super) database: PathBuf,
    /// Column settings of the file list.
    pub(super) columns: PathBuf,
    /// Column settings of the tag editor.
    pub(super) editor_columns: PathBuf,
}

impl Paths {
    /// The user's data and settings folders.
    pub(super) fn user() -> Self {
        let config = glib::user_config_dir().join("slop-media-organizer");
        Self {
            database: glib::user_data_dir().join("slop-media-organizer/library.sqlite3"),
            columns: config.join("library-columns.ini"),
            editor_columns: config.join("columns.ini"),
        }
    }
}

/// The application's library window. There is at most one, as it owns the library index.
#[derive(Default)]
pub(super) struct Instance(RefCell<std::rc::Weak<Library>>);

impl Instance {
    /// Present the library window, building it on first use, and show `folder` in it. The
    /// folder is added to the library first if no library folder contains it.
    pub(super) fn present(&self, app: &gtk::Application, paths: &Paths, folder: Option<PathBuf>) {
        let library = self.0.borrow().upgrade();
        if let Some(library) = library
            && let Some(window) = library.window.upgrade()
        {
            window.present();
            if let Some(folder) = folder {
                library.show_folder(folder);
            }
            return;
        }
        let (window, library) = build(app, paths, folder);
        *self.0.borrow_mut() = Rc::downgrade(&library);
        window.present();
    }
}

fn build(
    app: &gtk::Application,
    paths: &Paths,
    folder: Option<PathBuf>,
) -> (gtk::ApplicationWindow, Rc<Library>) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(1280)
        .default_height(760)
        .build();
    let library = Library::new(&window, paths);
    library.state.borrow_mut().deferred = folder;
    library.install_actions(&window);
    for (action, keys) in [
        ("win.add-folder", &["<Control>o"][..]),
        ("win.refresh", &["F5", "<Control>r"]),
        ("win.edit-tags", &["<Control>e"]),
        ("batch.save", &["<Control>s"]),
    ] {
        app.set_accels_for_action(action, keys);
    }
    window.set_titlebar(Some(&library.header()));
    window.set_child(Some(&library.layout()));

    let weak = Rc::downgrade(&library);
    library.navigation.connect_changed(move || {
        if let Some(library) = weak.upgrade() {
            // The user's own choice replaces a folder still waiting to be shown.
            library.state.borrow_mut().requested = None;
            library.show_scope();
        }
    });
    let weak = Rc::downgrade(&library);
    library.canvas.connect_grid_changed(move || {
        if let Some(library) = weak.upgrade() {
            library.update_summary();
        }
    });
    let weak = Rc::downgrade(&library);
    library.canvas.set_row_menu(move || {
        let selected = weak
            .upgrade()
            .map_or(0, |library| library.canvas.read_grid(Grid::selected_count));
        let menu = gio::Menu::new();
        let files = count(selected, "File", "Files");
        menu.append(
            Some(&format!("Edit Tags of {files}…")),
            Some("win.edit-tags"),
        );
        menu.append(Some("Select All"), Some("grid.select-all"));
        menu.upcast()
    });
    window.connect_close_request({
        let library = Rc::clone(&library);
        move |_| {
            if let Some(editor) = library.editor() {
                // The editor asks before discarding edits. Close the library afterwards.
                editor.close();
                return glib::Propagation::Stop;
            }
            library.shut_down();
            glib::Propagation::Proceed
        }
    });
    library.start_polling();
    library.send(Job::Refresh(None), Pending::Refresh);
    library.update_summary();
    library.update_actions();
    (window, library)
}

/// The library's widgets and its copy of the index.
struct Library {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    canvas: Canvas,
    navigation: Navigation,
    summary: gtk::Label,
    status: gtk::Label,
    report: gtk::Label,
    paths: Paths,
    /// The session's Undo Save history, kept between editors.
    undo: UndoHistory,
    messages: Receiver<Message>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    jobs: Option<Sender<(Job, Arc<AtomicBool>)>>,
    /// Jobs sent and not yet ended, the running one first, each with its cancel flag.
    pending: VecDeque<(Pending, Arc<AtomicBool>)>,
    poll: Option<glib::SourceId>,
    ready: bool,
    roots: Vec<Root>,
    /// Every indexed file, in index order followed by files found since.
    entries: Vec<Rc<Entry>>,
    positions: HashMap<FileId, usize>,
    /// A folder to show once a refresh has found it, until the user navigates or opens the
    /// editor.
    requested: Option<PathBuf>,
    /// A folder to show once the index has opened and the editor has closed.
    deferred: Option<PathBuf>,
    /// The number of files in the chosen scope when it has more than the list can show.
    hidden: Option<usize>,
    /// The most files the list shows, [`MAX_ROWS`] outside tests.
    max_rows: usize,
    /// Files to read and read in the current run of refreshes.
    to_read: usize,
    read: usize,
    /// Problems found by the current run of refreshes, for the status line.
    notes: Vec<String>,
    editor: Option<glib::WeakRef<gtk::Window>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Pending {
    Open,
    Refresh,
    Remove,
    /// Reading the files of a closed editor again.
    Reread,
}

impl Library {
    fn new(window: &gtk::ApplicationWindow, paths: &Paths) -> Rc<Self> {
        let (jobs, messages) = worker::spawn(paths.database.clone());
        let canvas = Canvas::new(Grid::with_row_selection(Box::new(Files::new(
            &[],
            Vec::new(),
        ))));
        canvas.configure_column_settings(paths.columns.clone());
        let summary = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .margin_start(8)
            .margin_end(8)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        summary.add_css_class("heading");
        let state = State {
            jobs: Some(jobs),
            pending: VecDeque::from([(Pending::Open, Arc::default())]),
            max_rows: usize::try_from(MAX_ROWS).expect("the row limit fits usize"),
            ..State::default()
        };
        Rc::new(Self {
            window: window.downgrade(),
            canvas,
            navigation: Navigation::new(),
            summary,
            status: gtk::Label::builder()
                .hexpand(true)
                .xalign(1.0)
                .ellipsize(gtk::pango::EllipsizeMode::Start)
                .build(),
            report: gtk::Label::builder().xalign(0.0).build(),
            paths: paths.clone(),
            undo: UndoHistory::default(),
            messages,
            state: RefCell::new(state),
        })
    }

    fn header(self: &Rc<Self>) -> gtk::HeaderBar {
        let header = gtk::HeaderBar::new();
        header.pack_start(
            &gtk::Button::builder()
                .label("Add Folder…")
                .action_name("win.add-folder")
                .tooltip_text("Add a music folder to the library (Ctrl+O)")
                .build(),
        );
        header.pack_start(
            &gtk::Button::builder()
                .label("Refresh")
                .action_name("win.refresh")
                .tooltip_text("Look for new, changed and missing files (F5)")
                .build(),
        );

        let menu = gio::Menu::new();
        let library = gio::Menu::new();
        library.append(
            Some("Remove Folder from Library…"),
            Some("win.remove-folder"),
        );
        library.append(Some("Undo Last Save…"), Some("win.undo-last-save"));
        menu.append_section(None, &library);
        // The columns commands belong to the file list. Forward them from the header.
        let actions = gio::SimpleActionGroup::new();
        for group in MENUS[1].1 {
            let section = gio::Menu::new();
            for command in *group {
                let name = super::forward(&self.canvas, &actions, command.name);
                section.append(Some(command.label), Some(&name));
            }
            menu.append_section(None, &section);
        }
        header.insert_action_group("grid", Some(&actions));
        header.pack_end(
            &gtk::MenuButton::builder()
                .icon_name("open-menu-symbolic")
                .tooltip_text("Library menu")
                .menu_model(&menu)
                .build(),
        );
        let edit = gtk::Button::builder()
            .label("Edit Tags…")
            .action_name("win.edit-tags")
            .tooltip_text("Edit the tags of the selected files (Ctrl+E)")
            .build();
        edit.add_css_class("suggested-action");
        header.pack_end(&edit);
        header
    }

    fn layout(&self) -> gtk::Paned {
        let body = gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .child(&self.canvas)
            .build();
        self.canvas.set_edit_status(&self.report);
        let bar = gtk::Box::builder()
            .spacing(12)
            .margin_start(8)
            .margin_end(8)
            .margin_top(4)
            .margin_bottom(4)
            .build();
        bar.append(&self.report);
        bar.append(&self.status);
        let files = gtk::Box::new(gtk::Orientation::Vertical, 0);
        files.append(&self.summary);
        files.append(&body);
        files.append(&self.canvas.column_status());
        files.append(&bar);
        self.canvas.connect_map(|canvas| {
            canvas.grab_focus();
        });
        gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&self.navigation.widget)
            .end_child(&files)
            .resize_start_child(false)
            .shrink_start_child(false)
            .position(240)
            .build()
    }

    fn install_actions(self: &Rc<Self>, window: &gtk::ApplicationWindow) {
        let add = |name: &str, run: fn(&Rc<Self>)| {
            let action = gio::SimpleAction::new(name, None);
            let library = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(library) = library.upgrade() {
                    run(&library);
                }
            });
            window.add_action(&action);
        };
        add("add-folder", |library| {
            glib::spawn_future_local(Rc::clone(library).choose_folder());
        });
        add("refresh", |library| {
            library.send(Job::Refresh(None), Pending::Refresh);
        });
        add("edit-tags", Self::edit_selection);
        add("remove-folder", |library| {
            glib::spawn_future_local(Rc::clone(library).remove_folder());
        });
        add("undo-last-save", Self::edit_last_save);
    }

    fn action(&self, name: &str) -> Option<gio::SimpleAction> {
        self.window
            .upgrade()?
            .lookup_action(name)
            .and_downcast::<gio::SimpleAction>()
    }

    /// Enable the commands that apply now.
    fn update_actions(&self) {
        let state = self.state.borrow();
        let idle = state.ready && state.editor.is_none();
        let selected = self.canvas.read_grid(Grid::selected_count) > 0;
        let root = matches!(self.navigation.target(), Target::Folder { path, .. }
            if path.as_os_str().is_empty());
        let remove_queued = state
            .pending
            .iter()
            .any(|(kind, _)| *kind == Pending::Remove);
        for (name, enabled) in [
            ("add-folder", idle),
            ("refresh", idle),
            ("edit-tags", idle && selected),
            ("remove-folder", idle && root && !remove_queued),
            ("undo-last-save", idle && !self.undo.is_empty()),
        ] {
            if let Some(action) = self.action(name) {
                action.set_enabled(enabled);
            }
        }
    }

    fn editor(&self) -> Option<gtk::Window> {
        self.state.borrow().editor.as_ref()?.upgrade()
    }

    /// Queue a job for the index thread.
    fn send(self: &Rc<Self>, job: Job, kind: Pending) {
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut state = self.state.borrow_mut();
            let Some(jobs) = &state.jobs else {
                return;
            };
            if jobs.send((job, Arc::clone(&stop))).is_err() {
                return;
            }
            // A new run of refreshes starts counting afresh.
            if kind == Pending::Refresh
                && !state
                    .pending
                    .iter()
                    .any(|(kind, _)| *kind == Pending::Refresh)
            {
                state.to_read = 0;
                state.read = 0;
                state.notes.clear();
            }
            state.pending.push_back((kind, stop));
        }
        self.start_polling();
        self.update_status();
    }

    fn start_polling(self: &Rc<Self>) {
        let mut state = self.state.borrow_mut();
        if state.poll.is_some() {
            return;
        }
        let library = Rc::downgrade(self);
        state.poll = Some(glib::timeout_add_local(POLL_INTERVAL, move || {
            library
                .upgrade()
                .map_or(glib::ControlFlow::Break, |library| library.poll())
        }));
    }

    fn poll(self: &Rc<Self>) -> glib::ControlFlow {
        let mut received = false;
        loop {
            match self.messages.try_recv() {
                Ok(message) => {
                    received = true;
                    self.receive(message);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.state.borrow_mut().pending.clear();
                    break;
                }
            }
        }
        if received {
            self.update_status();
            self.update_actions();
        }
        let mut state = self.state.borrow_mut();
        if state.pending.is_empty() {
            // Returning `Break` removes the source, so it must not be removed again.
            state.poll = None;
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    }

    fn receive(self: &Rc<Self>, message: Message) {
        match message {
            Message::Opened { roots, entries } => {
                {
                    let mut state = self.state.borrow_mut();
                    state.ready = true;
                    state.roots = roots;
                    state.entries = entries.into_iter().map(Rc::new).collect();
                    state.index_positions();
                }
                self.show_folders();
                self.show_scope();
                let deferred = self.state.borrow_mut().deferred.take();
                if let Some(folder) = deferred {
                    self.show_folder(folder);
                }
            }
            Message::Unavailable(error) => {
                let mut state = self.state.borrow_mut();
                state.jobs = None;
                state
                    .notes
                    .push(format!("Could not open the library index: {error}"));
            }
            Message::Event(event) => self.apply(event),
            Message::Added(root) => {
                // The list in view, such as All Music, may show the folder's files once found.
                self.canvas
                    .update_source(|files: &mut Files| files.add_root(&root));
                self.state.borrow_mut().roots.push(root);
                self.show_folders();
                self.show_requested();
            }
            Message::Removed(root) => {
                {
                    let mut state = self.state.borrow_mut();
                    state.roots.retain(|known| known.id != root);
                    state.entries.retain(|entry| entry.root != root);
                    state.index_positions();
                }
                self.show_folders();
                // Any scope may have listed the forgotten files, so list it again.
                self.show_scope();
            }
            Message::Failed { adding, error } => {
                self.state.borrow_mut().notes.push(error.clone());
                if adding && let Some(window) = self.window.upgrade() {
                    gtk::AlertDialog::builder()
                        .modal(true)
                        .message("Could not add the folder")
                        .detail(error)
                        .build()
                        .show(Some(&window));
                }
            }
            Message::Done => {
                let (finished, idle) = {
                    let mut state = self.state.borrow_mut();
                    let finished = state.pending.pop_front().map(|(kind, _)| kind);
                    (finished, state.pending.is_empty())
                };
                if finished == Some(Pending::Reread) {
                    // The edited rows move to where their new values sort, even after a failure
                    // part of the way.
                    self.canvas.with_grid(Grid::resort);
                }
                if idle {
                    // A requested folder that nothing found stays at its library folder.
                    self.state.borrow_mut().requested = None;
                }
            }
        }
    }

    fn apply(&self, event: Event) {
        match event {
            Event::Listed(listing) => {
                let (changed, added) = {
                    let mut state = self.state.borrow_mut();
                    state.to_read += listing.to_read;
                    if listing.unlisted > 0 {
                        let path = state.root_path(listing.root);
                        let items = count(listing.unlisted, "item", "items");
                        state
                            .notes
                            .push(format!("{items} in {path} could not be listed"));
                    }
                    let mut changed = state.set_missing(&listing.missing, true);
                    changed.extend(state.set_missing(&listing.present, false));
                    let added: Vec<_> = listing.added.into_iter().map(Rc::new).collect();
                    for entry in &added {
                        let position = state.entries.len();
                        state.positions.insert(entry.id, position);
                        state.entries.push(Rc::clone(entry));
                    }
                    (changed, added)
                };
                let grew = !added.is_empty();
                self.update_rows(changed, added);
                if grew {
                    if self.show_folders() {
                        self.show_scope();
                    }
                    self.show_requested();
                }
            }
            Event::Missing(missing) => {
                let changed = self.state.borrow_mut().set_missing(&missing, true);
                self.update_rows(changed, Vec::new());
            }
            Event::Read(batch) => {
                let changed = {
                    let mut state = self.state.borrow_mut();
                    // Reading the files of a closed editor is not part of a refresh's progress.
                    if matches!(state.pending.front(), Some((Pending::Refresh, _))) {
                        state.read += batch.len();
                    }
                    batch
                        .into_iter()
                        .filter_map(|(id, stamp, content)| {
                            state.replace(id, |entry| {
                                entry.stamp = Some(stamp);
                                entry.content = content;
                                entry.missing = false;
                            })
                        })
                        .collect()
                };
                self.update_rows(changed, Vec::new());
            }
            Event::RootFailed { root, error } => {
                let mut state = self.state.borrow_mut();
                let path = state.root_path(root);
                state.notes.push(format!("Could not read {path}: {error}"));
            }
            Event::Finished => {}
        }
    }

    /// Show new states of files in the list, and add new files that belong to its scope.
    fn update_rows(&self, changed: Vec<Rc<Entry>>, added: Vec<Rc<Entry>>) {
        if changed.is_empty() && added.is_empty() {
            return;
        }
        let scope = self.navigation.scope();
        let added: Vec<_> = added
            .into_iter()
            .filter(|entry| scope.contains(entry))
            .collect();
        let (hidden, max_rows) = {
            let state = self.state.borrow();
            (state.hidden, state.max_rows)
        };
        if let Some(hidden) = hidden {
            self.state.borrow_mut().hidden = Some(hidden + added.len());
            self.update_summary();
            return;
        }
        let rows = self.canvas.read_grid(Grid::rows) as usize;
        if rows + added.len() > max_rows {
            self.show_scope();
            return;
        }
        self.canvas.with_grid(|grid| {
            grid.extend_source(|files: &mut Files| {
                for entry in changed {
                    files.replace(entry);
                }
                for entry in added {
                    files.push(entry);
                }
            });
        });
    }

    /// Rebuild the navigation tree. Return whether its selected item changed.
    fn show_folders(&self) -> bool {
        let state = self.state.borrow();
        let tree = folders(&state.roots, state.entries.iter().map(AsRef::as_ref));
        self.navigation.show(&state.roots, &tree)
    }

    /// Show the files of the selected navigation item, keeping the selected files it includes.
    fn show_scope(&self) {
        let scope = self.navigation.scope();
        let (selected, cursor) = self.canvas.read_grid(|grid| {
            let Some(files) = grid.source::<Files>() else {
                return (Vec::new(), None);
            };
            let id = |record| files.entry(record).id;
            let selected: Vec<_> = grid.selected_records().into_iter().map(id).collect();
            (selected, grid.cursor_record().map(id))
        });
        let files = {
            let mut state = self.state.borrow_mut();
            let shown: Vec<_> = state
                .entries
                .iter()
                .filter(|entry| scope.contains(entry))
                .cloned()
                .collect();
            // A scope too large for the list shows nothing rather than part of it, so that no
            // command can act on files the user cannot see.
            state.hidden = (shown.len() > state.max_rows).then_some(shown.len());
            let shown = if state.hidden.is_some() {
                Vec::new()
            } else {
                shown
            };
            Files::new(&state.roots, shown)
        };
        let records: Vec<_> = selected.iter().filter_map(|id| files.record(*id)).collect();
        let cursor = cursor.and_then(|id| files.record(id));
        let mut grid = Grid::with_row_selection(Box::new(files));
        grid.select_records(records, cursor);
        self.canvas.set_grid(grid);
        self.update_summary();
        self.update_actions();
    }

    /// Show a folder, adding it to the library first if no library folder contains it.
    ///
    /// A folder the index does not list yet, such as one created since the last refresh, is shown
    /// once a refresh finds it. Until then its library folder is shown. A folder requested while
    /// the index opens or the editor is open waits for them.
    fn show_folder(self: &Rc<Self>, folder: PathBuf) {
        if !self.state.borrow().ready || self.editor().is_some() {
            self.state.borrow_mut().deferred = Some(folder);
            return;
        }
        let found = self.state.borrow().locate(&folder);
        let Some((root, path)) = found else {
            self.state.borrow_mut().requested = Some(folder.clone());
            self.send(Job::Add(folder), Pending::Refresh);
            return;
        };
        if self.navigation.select(&Target::Folder { root, path }) {
            return;
        }
        self.navigation.select(&Target::Folder {
            root,
            path: PathBuf::new(),
        });
        // Selecting the library folder ended any earlier request, so this one starts now.
        self.state.borrow_mut().requested = Some(folder);
        self.send(Job::Refresh(Some(root)), Pending::Refresh);
    }

    /// Show the requested folder if the navigation tree lists it by now.
    fn show_requested(&self) {
        let Some(folder) = self.state.borrow().requested.clone() else {
            return;
        };
        let found = self.state.borrow().locate(&folder);
        let Some((root, path)) = found else {
            return;
        };
        let target = Target::Folder { root, path };
        if self.navigation.target() == target || self.navigation.select(&target) {
            self.state.borrow_mut().requested = None;
        }
    }

    async fn choose_folder(self: Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title("Add a Music Folder")
            .modal(true)
            .build();
        let window = self.window.upgrade();
        if let Ok(folder) = dialog.select_folder_future(window.as_ref()).await
            && let Some(path) = folder.path()
        {
            self.show_folder(path);
        }
    }

    async fn remove_folder(self: Rc<Self>) {
        let Target::Folder { root, .. } = self.navigation.target() else {
            return;
        };
        let (path, files) = {
            let state = self.state.borrow();
            let files = state
                .entries
                .iter()
                .filter(|entry| entry.root == root)
                .count();
            (state.root_path(root), files)
        };
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message("Remove this folder from the library?")
            .detail(format!(
                "The library forgets {} in {path}. The files stay on disk, and adding the folder \
                 again lists them anew.",
                count(files, "file", "files"),
            ))
            .buttons(["Cancel", "Remove from Library"])
            .cancel_button(0)
            .default_button(0)
            .build();
        if dialog.choose_future(self.window.upgrade().as_ref()).await != Ok(1) {
            return;
        }
        // A refresh may still be writing entries of the folder. Stop it first and refresh the
        // rest again once the folder is gone.
        let interrupted = {
            let state = self.state.borrow();
            let mut interrupted = false;
            for (kind, stop) in &state.pending {
                if *kind == Pending::Refresh {
                    stop.store(true, Ordering::Relaxed);
                    interrupted = true;
                }
            }
            interrupted
        };
        self.send(Job::Remove(root), Pending::Remove);
        if interrupted {
            self.send(Job::Refresh(None), Pending::Refresh);
        }
        self.update_actions();
    }

    fn edit_selection(self: &Rc<Self>) {
        let files: Vec<_> = self.canvas.read_grid(|grid| {
            let Some(files) = grid.source::<Files>() else {
                return Vec::new();
            };
            grid.selected_records()
                .into_iter()
                .map(|record| (files.entry(record).id, files.path(record)))
                .collect()
        });
        let paths = files.iter().map(|(_, path)| path.clone()).collect();
        self.open_editor(paths, files);
    }

    /// Open the editor on the files of the last save, so it can be undone after the editor that
    /// made it has closed. Files the library no longer lists open too, as undoing their save
    /// needs no index.
    fn edit_last_save(self: &Rc<Self>) {
        let paths = self.undo.paths();
        let ids = self.state.borrow().ids_by_path();
        let files = paths
            .iter()
            .filter_map(|path| Some((*ids.get(path)?, path.clone())))
            .collect();
        self.open_editor(paths, files);
    }

    /// Open the editor on `paths`, and read the indexed `files` among them again once it closes.
    fn open_editor(self: &Rc<Self>, paths: Vec<PathBuf>, files: Vec<(FileId, PathBuf)>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        if paths.is_empty() || self.editor().is_some() {
            return;
        }
        // A folder still waiting to be shown would change the list under the editor.
        self.state.borrow_mut().requested = None;
        let library = Rc::downgrade(self);
        let editor = editor::open_dialog(
            window.upcast_ref(),
            paths,
            self.undo.clone(),
            self.paths.editor_columns.clone(),
            move || {
                if let Some(library) = library.upgrade() {
                    library.editor_closed(files);
                }
            },
        );
        self.state.borrow_mut().editor = Some(editor.downgrade());
        self.update_actions();
    }

    /// Take the values now on disk for the files the editor had open. Saved values reach the
    /// index; discarded edits were never written.
    fn editor_closed(self: &Rc<Self>, files: Vec<(FileId, PathBuf)>) {
        self.state.borrow_mut().editor = None;
        if !files.is_empty() {
            self.send(Job::Reread(files), Pending::Reread);
        }
        self.update_actions();
        self.canvas.grab_focus();
        // A folder asked for while the editor was open, such as from the command line.
        let deferred = self.state.borrow_mut().deferred.take();
        if let Some(folder) = deferred {
            self.show_folder(folder);
        }
    }

    fn update_summary(&self) {
        let (selected, total) = self
            .canvas
            .read_grid(|grid| (grid.selected_count(), grid.rows()));
        let state = self.state.borrow();
        let name = self.navigation.name();
        let text = if !state.ready {
            "Opening the library…".to_owned()
        } else if state.roots.is_empty() {
            "Add a music folder to start your library".to_owned()
        } else if let Some(hidden) = state.hidden {
            format!(
                "{name} has {}, more than the {} a list can show. Choose a folder with fewer.",
                count(hidden, "file", "files"),
                state.max_rows
            )
        } else if selected == 0 {
            format!("{name} · {}", count(total, "file", "files"))
        } else {
            format!(
                "{name} · {selected} of {} selected",
                count(total, "file", "files")
            )
        };
        drop(state);
        self.summary.set_text(&text);
        self.update_actions();
    }

    fn update_status(&self) {
        let state = self.state.borrow();
        let has = |wanted| state.pending.iter().any(|(kind, _)| *kind == wanted);
        let refreshing = has(Pending::Refresh);
        let mut text = if !state.ready && !state.pending.is_empty() {
            "Opening the library index".to_owned()
        } else if refreshing && state.to_read > 0 {
            format!(
                "Refreshing · Reading tags: {} of {}",
                state.read,
                count(state.to_read, "file", "files")
            )
        } else if refreshing {
            "Refreshing · Looking for files".to_owned()
        } else if has(Pending::Reread) {
            "Reading the edited files".to_owned()
        } else {
            state.counts()
        };
        for note in &state.notes {
            let _ = write!(text, " · {note}");
        }
        drop(state);
        self.status.set_text(&text);
    }

    /// Stop background work and save settings as the window closes.
    fn shut_down(&self) {
        let mut state = self.state.borrow_mut();
        for (_, stop) in &state.pending {
            stop.store(true, Ordering::Relaxed);
        }
        // The index thread ends after its current job once it has no more to receive.
        state.jobs = None;
        if let Some(poll) = state.poll.take() {
            poll.remove();
        }
        drop(state);
        self.canvas.flush_column_settings();
    }
}

impl State {
    fn index_positions(&mut self) {
        self.positions = (0..)
            .zip(&self.entries)
            .map(|(position, entry)| (entry.id, position))
            .collect();
    }

    /// Change an entry and return its new state, or `None` for an unknown file.
    fn replace(&mut self, id: FileId, change: impl FnOnce(&mut Entry)) -> Option<Rc<Entry>> {
        let slot = &mut self.entries[*self.positions.get(&id)?];
        let mut entry = Entry::clone(slot);
        change(&mut entry);
        *slot = Rc::new(entry);
        Some(Rc::clone(slot))
    }

    fn set_missing(&mut self, ids: &[FileId], missing: bool) -> Vec<Rc<Entry>> {
        ids.iter()
            .filter_map(|&id| self.replace(id, |entry| entry.missing = missing))
            .collect()
    }

    fn root_path(&self, root: RootId) -> String {
        self.roots
            .iter()
            .find(|known| known.id == root)
            .map_or_else(String::new, |root| root.path.display().to_string())
    }

    /// Return the library folder containing `folder` and the folder's path within it.
    fn locate(&self, folder: &Path) -> Option<(RootId, PathBuf)> {
        self.roots.iter().find_map(|root| {
            let path = folder.strip_prefix(&root.path).ok()?;
            Some((root.id, path.to_owned()))
        })
    }

    fn ids_by_path(&self) -> HashMap<PathBuf, FileId> {
        let roots: HashMap<_, &Path> = self
            .roots
            .iter()
            .map(|root| (root.id, root.path.as_path()))
            .collect();
        self.entries
            .iter()
            .filter_map(|entry| Some((roots.get(&entry.root)?.join(&entry.path), entry.id)))
            .collect()
    }

    /// The library's totals for the status line.
    fn counts(&self) -> String {
        let (mut missing, mut unreadable, mut unread) = (0, 0, 0);
        for entry in &self.entries {
            if entry.missing {
                missing += 1;
            } else {
                match entry.content {
                    Content::Unread => unread += 1,
                    Content::Unreadable(_) => unreadable += 1,
                    Content::Readable(_) => {}
                }
            }
        }
        let mut text = format!("Library: {}", count(self.entries.len(), "file", "files"));
        for (number, label) in [
            (missing, "missing"),
            (unreadable, "could not be read"),
            (unread, "not read yet"),
        ] {
            if number > 0 {
                let _ = write!(text, " · {number} {label}");
            }
        }
        text
    }
}

#[cfg(test)]
pub(super) mod tests;
