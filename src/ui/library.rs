//! The library window: libraries and their folders in a navigation pane, their files in a list
//! that selects whole files, the tag editor opened on the selection, and the list of issues.
//! Folders outside the library are listed from **Locations** in the same pane.
//!
//! The index lives on a background thread. The window keeps its own copy of the entries, shares
//! them with the file list, and updates both as the thread reports changes. The files of a
//! folder under **Locations** are kept apart from them and never reach the index.

mod live;
mod mpris;
mod navigation;
mod player;
mod playlist;
mod refresh;
mod samples;
mod search;
mod worker;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    folder::SEPARATOR,
    grid::{Grid, RecordId},
    issues::{Issue, access_reason},
    library::{
        self as index, Change, Edited, Entry, Event, FileId, Files, ListState, Listing, Moved,
        Presence, Query, Refresh, Root, RootId, Rules, Song, SortOrder, Step, Texts, choices,
        folders, unavailable_folders,
    },
    player::Output,
};

pub(super) use self::navigation::{Group, Layout, Places, printable};
use self::{
    live::Live,
    mpris::Mpris,
    navigation::{Navigation, Shown, Target},
    player::PlayerBar,
    playlist::PlaylistPanel,
    worker::{Job, Message},
};
use super::{
    MAX_ROWS,
    canvas::{Canvas, MENUS},
    custom_tags::CustomTags,
    editor::{self, APP_NAME, count},
    issues::{self, ListButton},
    settings::{self, Known, Settings},
};

/// How often the window collects news from the index thread while it has work.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How often at most the navigation tree takes new field values while files are being read.
const VALUES_INTERVAL: Duration = Duration::from_secs(1);

/// Where the library keeps its data and settings, and where the sound goes.
#[derive(Clone, Debug)]
pub(super) struct Paths {
    /// The index database.
    pub(super) database: PathBuf,
    /// Column settings of the file list.
    pub(super) columns: PathBuf,
    /// Column settings of the tag editor.
    pub(super) editor_columns: PathBuf,
    /// What the user chooses in **Settings**.
    pub(super) settings: PathBuf,
    /// Settings of the player.
    pub(super) player: PathBuf,
    /// The songs of the playlist.
    pub(super) playlist: PathBuf,
    /// Column settings of the playlist.
    pub(super) playlist_columns: PathBuf,
    pub(super) output: Output,
    /// What **Locations** lists.
    pub(super) places: Places,
}

impl Paths {
    /// The user's data and settings folders.
    pub(super) fn user() -> Self {
        let config = glib::user_config_dir().join("slop-media-organizer");
        Self {
            database: glib::user_data_dir().join("slop-media-organizer/library.sqlite3"),
            columns: config.join("library-columns.ini"),
            editor_columns: config.join("columns.ini"),
            settings: config.join("settings.ini"),
            player: config.join("player.ini"),
            playlist: glib::user_data_dir().join("slop-media-organizer/playlist.m3u8"),
            playlist_columns: config.join("playlist-columns.ini"),
            output: Output::Default,
            places: Places::system(),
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
    library.connect_search();
    library.connect_samples();
    for (action, keys) in [
        ("win.add-folder", &["<Control>o"][..]),
        ("win.refresh", &["F5", "<Control>r"]),
        ("win.edit-tags", &["<Control>e"]),
        ("win.find", &["<Control>f"]),
        (
            "win.add-to-playlist",
            &["<Control>Return", "<Control>KP_Enter"],
        ),
        (
            "win.play-next",
            &["<Control><Shift>Return", "<Control><Shift>KP_Enter"],
        ),
        ("win.play-pause", &["<Control>p"]),
        ("win.stop", &["<Control><Shift>p"]),
        ("win.previous", &["<Control>b"]),
        ("win.next", &["<Control>n"]),
        ("win.shuffle", &["<Control>u"]),
        ("win.repeat", &["<Control>l"]),
        ("win.settings", &["<Control>comma"]),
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
            let gone = library.navigation.take_gone();
            {
                let mut state = library.state.borrow_mut();
                state.requested = None;
                state.gone = gone;
            }
            library.show_scope();
        }
    });
    let weak = Rc::downgrade(&library);
    library.navigation.connect_progressed(move || {
        if let Some(library) = weak.upgrade() {
            library.update_summary();
        }
    });
    let weak = Rc::downgrade(&library);
    library.navigation.set_choices(move |requests| {
        weak.upgrade().map_or_else(Vec::new, |library| {
            let entries = &library.state.borrow().entries;
            choices(entries, requests, &mut library.order.borrow_mut())
        })
    });
    let weak = Rc::downgrade(&library);
    library
        .navigation
        .set_menu(move |target| Some(weak.upgrade()?.state.borrow().menu(target)?.upcast()));
    library.connect_list();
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
    let weak = Rc::downgrade(&library);
    library.issues.widget.connect_clicked(move |_| {
        if let Some(library) = weak.upgrade() {
            library.list_issues();
        }
    });
    library.start_polling();
    library.send(Job::Refresh(Refresh::default()));
    library.update_summary();
    library.update_actions();
    (window, library)
}

/// The library's widgets and its copy of the index.
struct Library {
    /// The library itself, for work that outlives the call starting it.
    this: std::rc::Weak<Self>,
    window: glib::WeakRef<gtk::ApplicationWindow>,
    canvas: Canvas,
    navigation: Navigation,
    summary: gtk::Label,
    search: gtk::SearchEntry,
    status: gtk::Label,
    issues: ListButton,
    report: gtk::Label,
    player: Rc<PlayerBar>,
    /// The player as the desktop controls it, until the window closes.
    mpris: RefCell<Option<Rc<Mpris>>>,
    paths: Paths,
    settings: RefCell<Settings>,
    /// The custom tags, which the file list and the tag editor have columns for.
    custom_tags: Rc<CustomTags>,
    messages: Receiver<Message>,
    /// The sort orders of artists and other names, learned from the files when they are needed.
    order: RefCell<SortOrder>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    jobs: Option<Sender<(Job, Arc<AtomicBool>)>>,
    /// Jobs sent and not yet ended, the running one first, each with its cancel flag.
    pending: VecDeque<(Pending, Arc<AtomicBool>)>,
    poll: Option<glib::SourceId>,
    ready: bool,
    libraries: Vec<index::Library>,
    roots: Vec<Root>,
    /// Every indexed file, in index order followed by files found since.
    entries: Vec<Rc<Entry>>,
    positions: HashMap<FileId, usize>,
    /// A folder to show once a refresh has found it, until the user navigates or opens the
    /// editor.
    requested: Option<PathBuf>,
    /// A folder to show once the index has opened and the editor has closed.
    deferred: Option<PathBuf>,
    /// What the search field asks for, and the searched text of the indexed files.
    query: Query,
    texts: Texts,
    /// How many files the chosen scope has besides those in the list.
    list: ListState,
    /// Whether tags have changed since the navigation tree last showed their values, and when
    /// it may show them again while files are being read.
    values_changed: bool,
    values_due: Option<Instant>,
    /// The most files the list shows, [`MAX_ROWS`] outside tests.
    max_rows: usize,
    /// Files to read and read in the current run of refreshes.
    to_read: usize,
    read: usize,
    /// What went wrong other than reading one file: with a library folder in its last refresh,
    /// or with the index itself.
    failures: Vec<(Option<RootId>, Issue)>,
    /// Whether the index could not be opened.
    unavailable: bool,
    editor: Option<glib::WeakRef<gtk::Window>>,
    /// The files of the chosen folder under **Locations**, while one is chosen.
    live: Option<Live>,
    /// The number of live lists shown so far, which tells them apart.
    serial: u64,
    /// The name of a chosen folder under **Locations** that went away, until another is chosen.
    gone: Option<String>,
}

/// What the index thread has to do.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Pending {
    Open,
    /// A refresh, which may first add a folder.
    Refresh(Refresh),
    Remove,
    Forget,
    /// Reading the files of a closed editor again.
    Reread,
}

impl Pending {
    fn of(job: &Job) -> Self {
        match job {
            Job::Refresh(what) => Self::Refresh(what.clone()),
            // The folder has no identity yet. Should its refresh be interrupted, then all
            // folders are refreshed.
            Job::Add(..) => Self::Refresh(Refresh::default()),
            Job::Remove(..) => Self::Remove,
            Job::Forget(_) => Self::Forget,
            Job::Reread(_) => Self::Reread,
        }
    }

    fn is_refresh(&self) -> bool {
        matches!(self, Self::Refresh(_))
    }
}

impl Library {
    fn new(window: &gtk::ApplicationWindow, paths: &Paths) -> Rc<Self> {
        let settings = Settings::load(&paths.settings);
        let search = settings.search.clone();
        let columns = [
            paths.columns.clone(),
            paths.editor_columns.clone(),
            paths.playlist_columns.clone(),
        ];
        let (jobs, messages) = worker::spawn(paths.database.clone(), move || {
            let mut in_use: Vec<_> = search.searched().collect();
            for path in &columns {
                in_use.extend(super::column_settings::visible_tags(path));
            }
            in_use
        });
        let custom_tags = CustomTags::new(paths.database.clone());
        let canvas = Canvas::new(Grid::with_row_selection(Box::new(Files::new(
            &[],
            Vec::new(),
            custom_tags.current(),
        ))));
        canvas.follow_custom_tags(&custom_tags, |grid, custom| {
            grid.reshape_source(|files: &mut Files| files.set_custom(custom))
        });
        let summary = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .margin_start(8)
            .margin_end(8)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        summary.add_css_class("heading");
        // Reasons why a folder or drive could not be opened can be long.
        summary.set_has_tooltip(true);
        summary.connect_query_tooltip(|summary, _, _, _, tooltip| {
            tooltip.set_text(Some(&summary.text()));
            summary.layout().is_ellipsized()
        });
        let player = PlayerBar::new(
            paths.player.clone(),
            paths.output,
            &custom_tags,
            PlaylistPanel::new(&custom_tags, paths.playlist.clone(), paths.player.clone()),
        );

        player.set_replay_gain(settings.replay_gain);
        let state = State {
            jobs: Some(jobs),
            pending: VecDeque::from([(Pending::Open, Arc::default())]),
            max_rows: usize::try_from(MAX_ROWS).expect("the row limit fits usize"),
            ..State::default()
        };
        Rc::new_cyclic(|this| Self {
            this: this.clone(),
            window: window.downgrade(),
            canvas,
            navigation: Navigation::new(
                paths.places.clone(),
                settings.navigation.clone(),
                settings.subfolders,
            ),
            summary,
            search: search::field(),
            status: gtk::Label::builder()
                .hexpand(true)
                .xalign(1.0)
                .ellipsize(gtk::pango::EllipsizeMode::Start)
                .build(),
            issues: ListButton::issues(),
            report: gtk::Label::builder().xalign(0.0).build(),
            mpris: RefCell::new(Mpris::offer(window, &player)),
            player,
            paths: paths.clone(),
            settings: RefCell::new(settings),
            custom_tags,
            messages,
            order: RefCell::default(),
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
                .label("Refresh All…")
                .action_name("win.refresh-all")
                .tooltip_text("Look for new, changed and missing files (F5)")
                .build(),
        );

        let menu = gio::Menu::new();
        let library = gio::Menu::new();
        library.append(
            Some("Remove Folder from Library…"),
            Some("win.remove-folder"),
        );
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
        let settings = gio::Menu::new();
        settings.append(Some("Settings…"), Some("win.settings"));
        menu.append_section(None, &settings);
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
        bar.append(&self.issues.widget);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        top.append(&self.summary);
        top.append(&self.search);
        let files = gtk::Box::new(gtk::Orientation::Vertical, 0);
        files.append(&top);
        files.append(&body);
        files.append(&self.canvas.column_status());
        files.append(&bar);
        let lists = gtk::Paned::builder()
            .orientation(gtk::Orientation::Vertical)
            .start_child(&files)
            .end_child(&self.player.playlist.widget)
            .resize_end_child(false)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .vexpand(true)
            .build();
        let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
        right.append(&lists);
        right.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        right.append(&self.player.widget);
        self.canvas.connect_map(|canvas| {
            canvas.grab_focus();
        });
        gtk::Paned::builder()
            .orientation(gtk::Orientation::Horizontal)
            .start_child(&self.navigation.widget)
            .end_child(&right)
            .resize_start_child(false)
            .shrink_start_child(false)
            .position(240)
            .build()
    }

    /// Follow the file list, and say what its rows do.
    fn connect_list(&self) {
        let weak = self.this.clone();
        self.canvas.connect_grid_changed(move || {
            if let Some(library) = weak.upgrade() {
                library.update_summary();
            }
        });
        let weak = self.this.clone();
        self.canvas.connect_row_activated(move |record| {
            if let Some(library) = weak.upgrade() {
                library.play(record);
            }
        });
        let weak = self.this.clone();
        self.canvas.set_row_menu(move || {
            let selected = weak
                .upgrade()
                .map_or(0, |library| library.canvas.read_grid(Grid::selected_count));
            let menu = gio::Menu::new();
            let files = count(selected, "File", "Files");
            menu.append(
                Some(&format!("Edit Tags of {files}…")),
                Some("win.edit-tags"),
            );
            menu.append(
                Some(&format!("Add {files} to Playlist")),
                Some("win.add-to-playlist"),
            );
            menu.append(Some(&format!("Play {files} Next")), Some("win.play-next"));
            menu.append(Some("Select All"), Some("grid.select-all"));
            menu.upcast()
        });
        // Whether there is a previous and a next song depends on the playlist.
        let weak = self.this.clone();
        self.player.playlist.canvas.connect_grid_changed(move || {
            if let Some(library) = weak.upgrade() {
                library.update_actions();
            }
        });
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
            // A folder under Locations is listed again. The index is not concerned.
            if let Some(Target::Place(folder)) = library.navigation.target() {
                library.list_place(Some(folder));
            } else if !library.navigation.open_drive() {
                library.ask_to_refresh_all();
            }
        });
        add("refresh-all", |library| library.ask_to_refresh_all());
        add("edit-tags", Self::edit_selection);
        add("remove-folder", |library| {
            if let Some(Target::Folder { root, .. }) = library.navigation.target() {
                glib::spawn_future_local(Rc::clone(library).remove_folder(root));
            }
        });
        add("find", |library| {
            library.search.grab_focus();
        });
        add("add-to-playlist", |library| library.add_to_playlist(false));
        add("play-next", |library| library.add_to_playlist(true));
        add("play-pause", |library| library.player.toggle());
        add("stop", |library| library.player.stop());
        add("previous", |library| library.player.previous());
        add("next", |library| library.player.next());
        add("shuffle", |library| library.player.change_shuffle());
        add("repeat", |library| {
            library.player.change_repeat();
            library.update_actions();
        });
        add("settings", |library| library.open_settings());
        // These are given the path of a folder, so that a menu command acts on the row it was
        // opened for.
        let add = |name: &str, run: fn(&Rc<Self>, PathBuf)| {
            let action = gio::SimpleAction::new(name, Some(&PathBuf::static_variant_type()));
            let library = Rc::downgrade(self);
            action.connect_activate(move |_, folder| {
                if let Some(library) = library.upgrade()
                    && let Some(folder) = folder.and_then(glib::Variant::get)
                {
                    run(&library, folder);
                }
            });
            window.add_action(&action);
        };
        // Goes to the folder if it is in a library.
        add("add-to-library", Self::show_folder);
        add("refresh-folder", |library, folder| {
            library.ask_to_refresh(&folder);
        });
        add("remove-from-library", |library, folder| {
            let root = library.state.borrow().locate(&folder);
            if let Some((root, _)) = root {
                glib::spawn_future_local(Rc::clone(library).remove_folder(root));
            }
        });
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
        let free = state.editor.is_none();
        let idle = state.ready && free;
        let selected = self.canvas.read_grid(Grid::selected_count) > 0;
        let target = self.navigation.target();
        let root = matches!(&target, Some(Target::Folder { path, .. })
            if path.as_os_str().is_empty());
        // A folder or drive under Locations needs no index.
        let place = matches!(target, Some(Target::Place(_) | Target::Drive(_)));
        let remove_queued = state
            .pending
            .iter()
            .any(|(kind, _)| *kind == Pending::Remove);
        let refreshable = idle && !state.roots.is_empty();
        // Before the stored playlist is there, songs would end up in front of it.
        let addable = selected && (state.ready || state.unavailable);
        let [playable, stoppable, previous, next] = self.player.offers();
        for (name, enabled) in [
            ("add-folder", idle),
            ("refresh", if place { free } else { refreshable }),
            ("refresh-all", refreshable),
            ("refresh-folder", refreshable),
            ("edit-tags", (idle || place && free) && selected),
            ("add-to-library", idle),
            ("remove-folder", idle && root && !remove_queued),
            ("remove-from-library", idle && !remove_queued),
            ("add-to-playlist", addable),
            ("play-next", addable),
            ("play-pause", playable),
            ("stop", stoppable),
            ("previous", previous),
            ("next", next),
            // The libraries are among what there is to choose about, so they have to be known.
            ("settings", free && state.ready),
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
    fn send(self: &Rc<Self>, job: Job) {
        let kind = Pending::of(&job);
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
            if kind.is_refresh() && !state.pending.iter().any(|(kind, _)| kind.is_refresh()) {
                state.to_read = 0;
                state.read = 0;
                state.failures.retain(|(root, _)| root.is_some());
            }
            state.pending.push_back((kind, stop));
        }
        self.start_polling();
        self.update_status();
    }

    fn start_polling(&self) {
        let mut state = self.state.borrow_mut();
        if state.poll.is_some() {
            return;
        }
        let library = self.this.clone();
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
        self.refresh_values(false);
        if received {
            self.update_status();
            self.update_actions();
        }
        let listing = self.poll_live();
        let mut state = self.state.borrow_mut();
        if state.pending.is_empty() && !listing {
            // Returning `Break` removes the source, so it must not be removed again.
            state.poll = None;
            return glib::ControlFlow::Break;
        }
        glib::ControlFlow::Continue
    }

    fn receive(self: &Rc<Self>, message: Message) {
        match message {
            Message::Opened {
                libraries,
                roots,
                entries,
                custom,
            } => {
                // The column settings name the custom tags' columns, so they load once the
                // grid has those.
                self.custom_tags.set(&custom);
                self.canvas
                    .configure_column_settings(self.paths.columns.clone());
                {
                    let mut state = self.state.borrow_mut();
                    state.ready = true;
                    state.libraries = libraries;
                    state.roots = roots;
                    state.entries = entries.into_iter().map(Rc::new).collect();
                    state.index_positions();
                    state.values_changed = true;
                }
                self.restore_playlist();
                self.show_folders();
                self.show_scope();
                let deferred = self.state.borrow_mut().deferred.take();
                if let Some(folder) = deferred {
                    self.show_folder(folder);
                }
            }
            Message::Unavailable(error) => {
                self.canvas
                    .configure_column_settings(self.paths.columns.clone());
                {
                    let mut state = self.state.borrow_mut();
                    state.jobs = None;
                    state.unavailable = true;
                }
                // Only Locations works without the index, and Settings could not show it.
                let mut layout = self.settings.borrow().navigation.clone();
                layout.show(Group::Locations);
                self.navigation.set_layout(layout);
                self.index_failed("Failed to open the library index", &error);
                self.restore_playlist();
                self.update_summary();
            }
            Message::Event(event) => self.apply(event),
            Message::Added(root) => {
                // The list in view, such as its library's, may show the folder's files once found.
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
                    state.failures.retain(|(known, _)| *known != Some(root));
                    state.forget(|entry| entry.root == root);
                }
                self.show_folders();
                self.refresh_values(true);
                // Any scope may have listed the forgotten files, so list it again.
                self.show_scope();
            }
            Message::NotRemoved(root) => {
                if let Some(library) = self.this.upgrade() {
                    glib::spawn_future_local(library.remove_folder(root));
                }
            }
            Message::Failed { adding, error } => {
                if !adding {
                    self.index_failed("Failed to update the library index", &error);
                } else if let Some(window) = self.window.upgrade() {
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
                self.refresh_values(true);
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
            Event::Moved(moved) => self.apply_moves(moved),
            Event::Listed(listing) => self.apply_listing(listing),
            Event::Forgotten(files) => {
                let files: HashSet<_> = files.into_iter().collect();
                self.state
                    .borrow_mut()
                    .forget(|entry| files.contains(&entry.id));
                self.show_folders();
                // Only a new list can be without files that the old one may have.
                self.show_scope();
            }
            Event::Spared(files) => {
                if let Some(library) = self.this.upgrade() {
                    glib::spawn_future_local(library.forget_spared(files));
                }
            }
            Event::Kept(files) => {
                let changed = {
                    let mut state = self.state.borrow_mut();
                    state.values_changed = true;
                    let files = files.into_iter();
                    files
                        .filter_map(|(id, kept)| state.replace(id, |entry| entry.kept = kept))
                        .collect()
                };
                self.update_rows(changed, Vec::new());
            }
            Event::Absent(changed) => {
                let changed = self.state.borrow_mut().set_presence(&changed);
                self.update_rows(changed, Vec::new());
            }
            Event::Read(batch) => {
                let changed = {
                    let mut state = self.state.borrow_mut();
                    // Reading the files of a closed editor is not part of a refresh's progress.
                    let front = state.pending.front();
                    if front.is_some_and(|(kind, _)| kind.is_refresh()) {
                        state.read += batch.len();
                    }
                    state.values_changed = true;
                    batch
                        .into_iter()
                        .filter_map(|(id, stamp, content)| {
                            state.replace(id, |entry| {
                                entry.stamp = Some(stamp);
                                entry.content = content;
                                entry.presence = Presence::Found;
                            })
                        })
                        .collect()
                };
                self.update_rows(changed, Vec::new());
            }
            Event::Failed {
                root,
                folder,
                error,
                changed,
            } => {
                let changed = {
                    let mut state = self.state.borrow_mut();
                    if let Some(root) = state.root(root).cloned() {
                        let what = if folder.as_os_str().is_empty() {
                            "library folder"
                        } else {
                            "folder"
                        };
                        let reason = access_reason(&error);
                        let reason = format!("Cannot access the {what}: {reason}");
                        let folder = root.folder(&folder);
                        let issue =
                            Issue::new("Failed to read", &folder, reason, error.to_string());
                        state.set_failures(root.id, &folder, [issue]);
                    }
                    state.set_presence(&changed)
                };
                self.update_rows(changed, Vec::new());
            }
            Event::Replaced(folders) => {
                if let Some(library) = self.this.upgrade() {
                    library.send(Job::Refresh(Refresh {
                        folders: Some(folders),
                        ..Refresh::default()
                    }));
                }
            }
            Event::Finished => {}
        }
    }

    /// Take what a scan of a folder found.
    fn apply_listing(&self, listing: Listing) {
        let (changed, added) = {
            let mut state = self.state.borrow_mut();
            state.to_read += listing.to_read;
            if let Some(root) = state.root(listing.root).cloned() {
                let unlisted = listing.unlisted.iter();
                let issues = unlisted.map(|item| unlisted_issue(&root.path, item));
                state.set_failures(root.id, &root.folder(&listing.folder), issues);
            }
            let changed = state.set_presence(&listing.changed);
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
            self.show_requested();
        }
    }

    /// Take the new paths of files that were moved or renamed.
    fn apply_moves(&self, moved: Vec<Moved>) {
        let changed = {
            let mut state = self.state.borrow_mut();
            let moved = moved.into_iter();
            moved
                .filter_map(|moved| {
                    state.replace(moved.file, |entry| {
                        entry.root = moved.root;
                        entry.path = moved.path;
                        entry.presence = moved.presence;
                    })
                })
                .collect()
        };
        self.update_rows(changed, Vec::new());
        self.show_requested();
    }

    /// Show new states of files in the list, and add new files that belong to its scope. Bring
    /// the folders in the navigation tree up to date with them.
    fn update_rows(&self, changed: Vec<Change>, added: Vec<Rc<Entry>>) {
        if changed.is_empty() && added.is_empty() {
            return;
        }
        let songs: Vec<_> = {
            let state = self.state.borrow();
            let song = |entry: &Rc<Entry>| {
                let folder = state.root(entry.root)?.path.as_path().into();
                let entry = Rc::clone(entry);
                Some(Song { folder, entry })
            };
            let songs = changed.iter();
            let songs = songs.filter_map(|change| Some((song(&change.old)?, song(&change.new)?)));
            songs.map(|(old, new)| (old.path(), new)).collect()
        };
        self.player.follow_all(&songs);
        let found = |entry: &Entry| entry.presence == Presence::Found;
        let mut presences = changed.iter();
        let moved =
            presences.any(|change| found(&change.old) != found(&change.new) || change.moved());
        if !added.is_empty() || moved {
            let reselected = self.show_folders();
            let unavailable = matches!(
                self.navigation.target(),
                Some(Target::Unavailable | Target::UnavailableIn { .. })
            );
            // Files that are found again leave the list of the unavailable ones at once.
            if reselected || moved && unavailable {
                self.show_scope();
                return;
            }
        }
        // A list of Locations shows no indexed files.
        let Some(scope) = self.navigation.scope() else {
            return;
        };
        let step = self.with_list(&scope, |list, _, rules| {
            self.with_files(|listed| list.follow(&changed, added, rules, listed))
        });
        match step {
            Step::Add(added) => {
                self.update_files(changed.into_iter().map(|change| change.new), added);
            }
            Step::StayEmpty => self.update_summary(),
            Step::Again => self.show_scope(),
        }
    }

    /// Work out what the list shows of `scope`, with all files and the rules that decide.
    fn with_list<R>(
        &self,
        scope: &index::Scope,
        work: impl FnOnce(&mut ListState, &[Rc<Entry>], Rules<'_>) -> R,
    ) -> R {
        let custom = self.custom_tags.current();
        let targets = self.targets(&custom);
        let mut order = self.order.borrow_mut();
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let in_scope = scope.filter(&state.roots, &state.entries, &mut order);
        let found = state
            .texts
            .filter(&state.query, &targets, &state.roots, &custom);
        let rules = Rules {
            in_scope: Box::new(in_scope),
            found: Box::new(found),
            limit: state.max_rows,
        };
        work(&mut state.list, &state.entries, rules)
    }

    /// Show the artists, albums and other values that files have by now in the navigation tree.
    /// While files are being read this happens now and then, unless it is to be done `at_once`.
    fn refresh_values(&self, at_once: bool) {
        let start = Instant::now();
        {
            let mut state = self.state.borrow_mut();
            let due = at_once || state.values_due.is_none_or(|due| due <= start);
            if !state.values_changed || !due {
                return;
            }
            state.values_changed = false;
        }
        self.relearn_order();
        self.navigation.refresh_values();
        self.follow_sort_order();
        // In a large library this takes a pass over all files.
        let pause = VALUES_INTERVAL.max(start.elapsed() * 20);
        self.state.borrow_mut().values_due = Some(Instant::now() + pause);
    }

    /// Forget which names files have and how they sort them.
    fn relearn_order(&self) {
        let order = SortOrder::new(self.custom_tags.current());
        self.order.replace(order);
    }

    /// Take what the library has beside the files again, as other definitions change what the files
    /// have in its place.
    fn follow_kept(&self) {
        let files: Vec<_> = {
            let state = self.state.borrow();
            let kept = state.entries.iter().filter(|entry| !entry.kept.is_empty());
            kept.map(|entry| entry.id).collect()
        };
        // Without the index, there is nothing to take.
        if let Some(kept) = self
            .custom_tags
            .kept(&files)
            .ok()
            .filter(|kept| !kept.is_empty())
        {
            self.apply(Event::Kept(kept));
        }
    }

    /// Show the values that files have under tags stored differently now, in the navigation tree
    /// and the list. Return whether the list was made again.
    fn follow_definitions(&self) -> bool {
        self.relearn_order();
        self.navigation.refresh_values();
        let tagged = matches!(self.navigation.scope(), Some(index::Scope::Tagged(_)));
        if tagged {
            self.show_scope();
        }
        tagged
    }

    /// Add the files that the chosen group of names has gained with new sort orders to the list,
    /// and count its files by those. Files that have left it stay in the list, as they do when
    /// their tags change.
    fn follow_sort_order(&self) {
        let Some(scope) = self.navigation.scope() else {
            return;
        };
        if !scope.follows_sort_order() {
            return;
        }
        let step = self.with_list(&scope, |list, entries, rules| {
            self.with_files(|listed| list.recount(entries, rules, listed))
        });
        let Step::Add(added) = step else {
            self.show_scope();
            return;
        };
        if !added.is_empty() {
            self.update_files([], added);
        }
        self.update_summary();
    }

    /// Bring the libraries and folders in the navigation tree up to date. Return whether its
    /// selected item changed.
    fn show_folders(&self) -> bool {
        let state = self.state.borrow();
        self.navigation.show(Shown {
            libraries: state.libraries.clone(),
            roots: state.roots.clone(),
            folders: folders(&state.roots, state.entries.iter().map(AsRef::as_ref)),
            unavailable: unavailable_folders(&state.roots, &state.entries),
        })
    }

    /// Show the files of the selected navigation item that the search finds, keeping those
    /// selected that were.
    fn show_scope(&self) {
        match self.navigation.target() {
            Some(Target::Locations | Target::Drive(_)) => return self.show_place(None),
            Some(Target::Place(folder)) => return self.show_place(Some(folder)),
            _ => {}
        }
        // Leaving Locations ends its listing.
        self.state.borrow_mut().live = None;
        let scope = self.navigation.scope();
        let (selected, cursor) = self.canvas.read_grid(|grid| {
            let Some(files) = grid.source::<Files>() else {
                return (Vec::new(), None);
            };
            let id = |record| files.entry(record).id;
            let selected: Vec<_> = grid.selected_records().into_iter().map(id).collect();
            (selected, grid.cursor_record().map(id))
        });
        let shown = if let Some(scope) = &scope {
            self.with_list(scope, ListState::list)
        } else {
            self.state.borrow_mut().list = ListState::default();
            Vec::new()
        };
        let custom = self.custom_tags.current();
        let files = Files::new(&self.state.borrow().roots, shown, custom);
        let records: Vec<_> = selected.iter().filter_map(|id| files.record(*id)).collect();
        let cursor = cursor.and_then(|id| files.record(id));
        let mut grid = Grid::with_row_selection(Box::new(files));
        grid.select_records(records, cursor);
        self.canvas.set_grid(grid);
        self.update_summary();
        self.update_issues();
        self.update_actions();
    }

    /// Show a folder. If no library folder contains it, it is first added to the selected
    /// library, or the library of the selected folder.
    ///
    /// A folder the index does not list yet, such as one created since the last refresh, is shown
    /// once a refresh finds it. Until then its library folder is shown. A folder requested while
    /// the index opens or the editor is open waits for them.
    fn show_folder(self: &Rc<Self>, folder: PathBuf) {
        if !self.state.borrow().ready || self.editor().is_some() {
            self.state.borrow_mut().deferred = Some(folder);
            return;
        }
        // The folder is shown whole, whatever the search asks for.
        self.end_search();
        let found = self.state.borrow().locate(&folder);
        let Some((root, path)) = found else {
            let library = self
                .navigation
                .library()
                .or_else(|| Some(self.state.borrow().libraries.first()?.id));
            if let Some(library) = library {
                self.state.borrow_mut().requested = Some(folder.clone());
                self.send(Job::Add(library, folder));
            }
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
        self.send(Job::Refresh(Refresh {
            folders: Some(vec![(root, PathBuf::new())]),
            ..Refresh::default()
        }));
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
        if self.navigation.target().as_ref() == Some(&target) || self.navigation.select(&target) {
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

    /// Ask which library folders to refresh, and how.
    fn ask_to_refresh_all(&self) {
        let (libraries, roots) = {
            let state = self.state.borrow();
            (state.libraries.clone(), state.roots.clone())
        };
        self.ask(&refresh::Folders::All(&libraries, &roots));
    }

    /// Ask how to refresh a folder in a library, given by its path.
    fn ask_to_refresh(&self, folder: &Path) {
        let (root, path) = {
            let state = self.state.borrow();
            let Some((id, path)) = state.locate(folder) else {
                return;
            };
            (state.root(id).expect("it has the folder").clone(), path)
        };
        self.ask(&refresh::Folders::Within(&root, &path));
    }

    fn ask(&self, folders: &refresh::Folders<'_>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let library = self.this.clone();
        refresh::open(window.upcast_ref(), folders, move |what| {
            if let Some(library) = library.upgrade() {
                library.send(Job::Refresh(what));
            }
        });
    }

    fn open_settings(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let known = Known {
            libraries: self.state.borrow().libraries.clone(),
            custom: self.custom_tags.current(),
        };
        // This decides nothing new, so what then differs on Apply is what the user changed.
        let settings = self.settings.borrow().complete(&known);
        self.settings.replace(settings.clone());
        let library = self.this.clone();
        let apply = move |from: &Settings, to: &Settings| match library.upgrade() {
            Some(library) => library.apply_settings(from, to),
            None => Ok(to.clone()),
        };
        settings::open(
            window.upcast_ref(),
            &self.paths.settings,
            settings,
            &known,
            &self.custom_tags,
            apply,
        );
    }

    /// Keep new settings that were made of `from` and put them to use, or change nothing if they
    /// cannot be stored. Returned are the settings as they are kept.
    fn apply_settings(&self, from: &Settings, to: &Settings) -> Result<Settings, String> {
        let mut settings = to.clone();
        let store = || to.store(&self.settings.borrow(), &self.paths.settings);
        if to.tags == from.tags {
            store()?;
        } else {
            let stored = self.custom_tags.store_with(&from.tags, &to.tags, store);
            stored.map_err(|error| error.to_string())?;
            settings.tags = self.custom_tags.current();
        }
        let old = self.settings.replace(settings.clone());
        let mut listed = false;
        // Include Subfolders can have been switched since, which holds until its default changes.
        if settings.subfolders != old.subfolders {
            listed |= self.navigation.set_library_subfolders(settings.subfolders);
        }
        if settings.navigation != old.navigation {
            listed |= self.navigation.set_layout(settings.navigation.clone());
        }
        self.player.set_replay_gain(settings.replay_gain);
        let custom = self.custom_tags.current();
        let searched = settings.search.targets(&custom) != old.search.targets(&custom);
        if searched {
            self.update_search_tip();
        }
        if listed {
            self.show_scope();
        } else if searched {
            self.follow_targets();
        }
        Ok(settings)
    }

    /// Add a name to those that the tag editor never splits.
    fn never_split(&self, name: &str) -> Result<(), String> {
        let old = self.settings.borrow().clone();
        let mut new = old.clone();
        new.splitting.whole.insert(name);
        self.apply_settings(&old, &new).map(drop)
    }

    /// Ask whether to forget missing files for which only the library has some values.
    async fn forget_spared(self: Rc<Self>, files: Vec<FileId>) {
        let (these, them) = match files.len() {
            1 => ("this file", "it"),
            _ => ("these files", "them"),
        };
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(format!(
                "Remove {} from the library?",
                count(files.len(), "missing file", "missing files"),
            ))
            .detail(format!(
                "The library has values that did not fit into the tags of {these}. They are \
                 nowhere else, and are lost if you remove {them}.",
            ))
            .buttons(["Keep", "Remove from Library"])
            .cancel_button(0)
            .default_button(0)
            .build();
        if dialog.choose_future(self.window.upgrade().as_ref()).await == Ok(1) {
            self.send(Job::Forget(files));
        }
    }

    async fn remove_folder(self: Rc<Self>, root: RootId) {
        let (path, files) = {
            let state = self.state.borrow();
            let files = state.entries.iter().filter(|entry| entry.root == root);
            let Some(root) = state.root(root) else {
                return;
            };
            (root.path.display().to_string(), files.count())
        };
        let mut detail = format!(
            "The library forgets {} in {path}. The files stay on disk, and adding the folder \
             again lists them anew.",
            count(files, "file", "files"),
        );
        let lost = match self.custom_tags.kept_in(root) {
            Ok(lost) => lost,
            Err(error) => {
                self.index_failed("Failed to read the library index", &error.to_string());
                self.update_issues();
                return;
            }
        };
        if !lost.is_empty() {
            let files = count(lost.len(), "file", "files");
            let lost = format!("\n\nOnly the library has some values of {files}. They are lost.");
            detail.push_str(&lost);
        }
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message("Remove this folder from the library?")
            .detail(detail)
            .buttons(["Cancel", "Remove from Library"])
            .cancel_button(0)
            .default_button(0)
            .build();
        if dialog.choose_future(self.window.upgrade().as_ref()).await != Ok(1) {
            return;
        }
        // A refresh may still be writing entries of the folder. Stop it first and start it
        // again once the folder is gone.
        let interrupted: Vec<_> = {
            let state = self.state.borrow();
            let refreshes = state.pending.iter().filter_map(|(kind, stop)| {
                let Pending::Refresh(what) = kind else {
                    return None;
                };
                stop.store(true, Ordering::Relaxed);
                Some(what.clone())
            });
            refreshes.collect()
        };
        self.send(Job::Remove(root, lost));
        for what in interrupted {
            self.send(Job::Refresh(what));
        }
        self.update_actions();
    }

    /// Play the file of a row.
    fn play(&self, record: RecordId) {
        self.canvas.read_grid(|grid| {
            if let Some(files) = grid.source::<Files>() {
                self.player.play(&files.song(record));
            }
        });
        self.update_actions();
    }

    /// Take up the playlist of the last time, with what the index knows of its files. Others, such
    /// as those from **Locations**, are read in the background.
    fn restore_playlist(&self) {
        // The custom tags have their columns by now, as in the file list.
        let columns = self.paths.playlist_columns.clone();
        let canvas = &self.player.playlist.canvas;
        canvas.configure_column_settings(columns);
        let mut unknown = Vec::new();
        self.player.playlist.restore(|files| {
            let state = self.state.borrow();
            let indexed = state.indexed(&files);
            let songs = files.iter().map(|path| {
                let entry = indexed.get(path).and_then(|id| {
                    let entry = &state.entries[*state.positions.get(id)?];
                    Some((entry, state.root(entry.root)?.path.as_path()))
                });
                if let Some((entry, folder)) = entry {
                    let (folder, entry) = (folder.into(), Rc::clone(entry));
                    return Song { folder, entry };
                }
                let song = live::unread_song(path);
                unknown.push(song.clone());
                song
            });
            songs.collect()
        });
        self.player.show_order();
        live::read_songs(unknown, Rc::downgrade(&self.player));
    }

    /// Add the selected files to the playlist in the order they are listed: at its end, or to be
    /// played next.
    fn add_to_playlist(&self, next: bool) {
        let songs = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>();
            let selected = grid.selected_records().into_iter();
            files.map(|files| selected.map(|record| files.song(record)).collect())
        });
        if !self.player.playlist.add(songs.unwrap_or_default(), next)
            && let Some(window) = self.window.upgrade()
        {
            gtk::AlertDialog::builder()
                .modal(true)
                .message("The playlist is full")
                .detail(format!("It can have {MAX_ROWS} songs. Nothing was added."))
                .build()
                .show(Some(&window));
        }
    }

    fn edit_selection(self: &Rc<Self>) {
        let files: Vec<_> = self.canvas.read_grid(|grid| {
            let Some(files) = grid.source::<Files>() else {
                return Vec::new();
            };
            grid.selected_records()
                .into_iter()
                .map(|record| (files.entry(record).clone(), files.path(record)))
                .collect()
        });
        let Some(window) = self.window.upgrade() else {
            return;
        };
        if files.is_empty() || self.editor().is_some() {
            return;
        }
        // A folder still waiting to be shown would change the list under the editor.
        self.state.borrow_mut().requested = None;
        let live = self.state.borrow().live.as_ref().map(|live| live.serial);
        let library = Rc::downgrade(self);
        let edited = files.iter().map(|(entry, path)| editor::File {
            path: path.clone(),
            indexed: live.is_none().then(|| (entry.id, entry.kept.clone())),
        });
        let edited = edited.collect();
        let files: Vec<_> = files
            .into_iter()
            .map(|(entry, path)| (entry.id, path))
            .collect();
        let settings = self.this.clone();
        let source = self.this.clone();
        let open: HashSet<_> = files
            .iter()
            .filter(|_| live.is_none())
            .map(|(id, _)| *id)
            .collect();
        let editor = editor::open_dialog(
            window.upcast_ref(),
            edited,
            &self.paths,
            &self.custom_tags,
            &self.settings.borrow(),
            move |canvas| {
                canvas.connect_never_split(move |name| match settings.upgrade() {
                    Some(library) => library.never_split(name),
                    None => Ok(()),
                });
                canvas.connect_library_words(move |words| {
                    let Some(library) = source.upgrade() else {
                        return;
                    };
                    let custom = library.custom_tags.current();
                    for entry in &library.state.borrow().entries {
                        // Open files already count, with their current edits.
                        if !open.contains(&entry.id) {
                            let values = entry.values(words.field, &custom);
                            words.count(&values.join(SEPARATOR));
                        }
                    }
                });
            },
            move |inodes| {
                if let Some(library) = library.upgrade() {
                    let files = files.into_iter().zip(inodes);
                    let files = files.map(|((file, path), inodes)| Edited { file, path, inodes });
                    library.editor_closed(files.collect(), live);
                }
            },
        );
        self.state.borrow_mut().editor = Some(editor.downgrade());
        self.update_actions();
    }

    /// Take the values now on disk for the files the editor had open. Saved values reach the
    /// index; discarded edits were never written. `live` is the live list the files were opened
    /// from, if they were not indexed files.
    fn editor_closed(self: &Rc<Self>, files: Vec<Edited>, live: Option<u64>) {
        self.state.borrow_mut().editor = None;
        if let Some(serial) = live {
            self.reread_live(serial, files);
        } else if !files.is_empty() {
            self.send(Job::Reread(files));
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
        let target = self.navigation.target();
        let in_scope = state.live.as_ref().map_or(state.list.in_scope, Live::total);
        let searched = (!state.query.is_empty()).then_some(in_scope);
        let listed = match (selected, searched) {
            (0, None) => format!("{name} · {}", count(total, "file", "files")),
            (0, Some(all)) => format!("{name} · {total} of {} found", count(all, "file", "files")),
            (_, None) => {
                let files = count(total, "file", "files");
                format!("{name} · {selected} of {files} selected")
            }
            (_, Some(_)) => {
                let files = count(total, "found file", "found files");
                format!("{name} · {selected} of {files} selected")
            }
        };
        let opening = !state.ready && state.jobs.is_some();
        let text = if target.is_some_and(|target| target.in_locations()) {
            let text = match &state.live {
                Some(live) => live.summary(&name, listed, state.max_rows),
                None => self.navigation.drive_status().unwrap_or_else(|| {
                    "Choose a folder under Locations to list its files".to_owned()
                }),
            };
            match &state.gone {
                Some(gone) => format!("{gone} is no longer available · {text}"),
                None => text,
            }
        } else if opening {
            "Opening the library…".to_owned()
        } else if state.unavailable {
            "The library could not be opened".to_owned()
        } else if state.roots.is_empty() {
            "Add a music folder to start your library".to_owned()
        } else if self.navigation.scope().is_none() {
            format!("Choose a row under {name} to list its files")
        } else if let Some(hidden) = state.list.hidden {
            let (files, advice) = if searched.is_some() {
                let files = count(hidden, "found file", "found files");
                (files, "Search for more words")
            } else {
                (count(hidden, "file", "files"), "Choose a row with fewer")
            };
            format!(
                "{name} has {files}, more than the {} a list can show. {advice}.",
                state.max_rows
            )
        } else {
            listed
        };
        drop(state);
        self.summary.set_text(&text);
        self.update_actions();
    }

    /// Keep something that went wrong with the index as an issue.
    fn index_failed(&self, failure: &'static str, error: &str) {
        let issue = Issue::new(failure, &self.paths.database, error, error);
        self.state.borrow_mut().failures.push((None, issue));
    }

    /// Light the issues button up for the issues there are now.
    fn update_issues(&self) {
        let issues = self.state.borrow().issues().len();
        self.issues.set_count(issues);
    }

    /// List the issues in their own window.
    fn list_issues(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let (issues, total) = {
            let state = self.state.borrow();
            let mut issues = state.issues();
            let total = issues.len();
            issues.truncate(state.max_rows);
            (issues, total)
        };
        let library = self.this.clone();
        issues::open(window.upcast_ref(), issues, total, move |files| {
            if let Some(library) = library.upgrade() {
                library.show_files(&files);
            }
        });
    }

    /// Select `files` in the list, scrolled into view. When the list in view does not have
    /// them all, every file is shown instead, unless there are more than a list shows.
    fn show_files(&self, files: &[FileId]) {
        let records = |files: &[FileId]| -> Vec<_> {
            self.canvas.read_grid(|grid| {
                let list = grid.source::<Files>();
                let records = files.iter().filter_map(|id| list?.record(*id));
                records.collect()
            })
        };
        let mut found = records(files);
        if found.len() < files.len() {
            self.end_search();
            found = records(files);
        }
        // Choosing all files lists them at once.
        if found.len() < files.len() && self.navigation.select(&Target::All) {
            found = records(files);
        }
        let cursor = found.first().copied();
        self.canvas
            .with_grid(|grid| grid.select_records(found, cursor));
        self.canvas.reveal_cursor();
        self.canvas.grab_focus();
    }

    /// Show the progress of the index thread, or nothing while it is idle.
    fn update_status(&self) {
        let text = {
            let state = self.state.borrow();
            let has =
                |wanted: fn(&Pending) -> bool| state.pending.iter().any(|(kind, _)| wanted(kind));
            let refreshing = has(Pending::is_refresh);
            if !state.ready && !state.pending.is_empty() {
                "Opening the library index".to_owned()
            } else if refreshing && state.to_read > 0 {
                format!(
                    "Refreshing · Reading tags: {} of {}",
                    state.read,
                    count(state.to_read, "file", "files")
                )
            } else if refreshing {
                "Refreshing · Looking for files".to_owned()
            } else if has(|kind| *kind == Pending::Reread) {
                "Reading the edited files".to_owned()
            } else {
                String::new()
            }
        };
        self.status.set_text(&text);
        self.update_issues();
    }

    /// Stop background work and save settings as the window closes.
    fn shut_down(&self) {
        let mut state = self.state.borrow_mut();
        for (_, stop) in &state.pending {
            stop.store(true, Ordering::Relaxed);
        }
        // The index thread ends after its current job once it has no more to receive.
        state.jobs = None;
        state.live = None;
        if let Some(poll) = state.poll.take() {
            poll.remove();
        }
        drop(state);
        self.mpris.take();
        self.player.close();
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

    /// Change an entry and return its old and new state, or `None` for an unknown file.
    fn replace(&mut self, id: FileId, change: impl FnOnce(&mut Entry)) -> Option<Change> {
        let slot = &mut self.entries[*self.positions.get(&id)?];
        let mut entry = Entry::clone(slot);
        change(&mut entry);
        let new = Rc::new(entry);
        let old = std::mem::replace(slot, Rc::clone(&new));
        Some(Change { old, new })
    }

    fn set_presence(&mut self, changed: &[(FileId, Presence)]) -> Vec<Change> {
        changed
            .iter()
            .filter_map(|&(id, presence)| self.replace(id, |entry| entry.presence = presence))
            .collect()
    }

    /// Drop the files that the index no longer has.
    fn forget(&mut self, gone: impl Fn(&Entry) -> bool) {
        self.entries.retain(|entry| !gone(entry));
        self.texts = Texts::default();
        self.index_positions();
        self.values_changed = true;
    }

    /// The context menu of a navigation item, if it has one. Its commands name the folder.
    fn menu(&self, target: &Target) -> Option<gio::Menu> {
        let item = |label: &str, action: &str, folder: &Path| {
            let item = gio::MenuItem::new(Some(label), None);
            item.set_action_and_target_value(Some(action), Some(&folder.to_variant()));
            item
        };
        let menu = gio::Menu::new();
        match target {
            Target::Folder { root, path } | Target::UnavailableIn { root, path } => {
                let folder = self.root(*root)?.folder(path);
                menu.append_item(&item("Refresh…", "win.refresh-folder", &folder));
                if path.as_os_str().is_empty() {
                    // Not in a section of its own. GTK adds the line between sections once the
                    // menu has its size, which then is too small.
                    let label = "Remove Folder from Library…";
                    menu.append_item(&item(label, "win.remove-from-library", &folder));
                }
            }
            Target::Place(folder) => {
                let label = if self.locate(folder).is_some() {
                    "Show in Library"
                } else {
                    "Add to Library"
                };
                menu.append_item(&item(label, "win.add-to-library", folder));
            }
            _ => return None,
        }
        Some(menu)
    }

    fn root(&self, id: RootId) -> Option<&Root> {
        self.roots.iter().find(|root| root.id == id)
    }

    /// Return the library folder containing `folder` and the folder's path within it.
    fn locate(&self, folder: &Path) -> Option<(RootId, PathBuf)> {
        self.roots.iter().find_map(|root| {
            let path = folder.strip_prefix(&root.path).ok()?;
            Some((root.id, path.to_owned()))
        })
    }

    /// Return the identities of the indexed files among `paths`. A path matches as it is written: a
    /// library folder's path, then the file's path within it.
    fn indexed<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a PathBuf>,
    ) -> HashMap<&'a PathBuf, FileId> {
        let within: Vec<_> = paths
            .into_iter()
            .filter_map(|path| {
                let (root, relative) = self.locate(path)?;
                Some((root, relative, path))
            })
            .collect();
        if within.is_empty() {
            return HashMap::new();
        }
        let roots: std::collections::HashSet<_> = within.iter().map(|(root, ..)| *root).collect();
        let files: HashMap<_, _> = self
            .entries
            .iter()
            .filter(|entry| roots.contains(&entry.root))
            .map(|entry| ((entry.root, entry.path.as_path()), entry.id))
            .collect();
        let found = within.into_iter().filter_map(|(root, relative, path)| {
            Some((path, *files.get(&(root, relative.as_path()))?))
        });
        found.collect()
    }

    /// Take what went wrong in the last refresh of a folder in the library folder `root`, in
    /// place of what did there before.
    fn set_failures(
        &mut self,
        root: RootId,
        folder: &Path,
        failures: impl IntoIterator<Item = Issue>,
    ) {
        self.failures
            .retain(|(known, issue)| *known != Some(root) || !issue.path().starts_with(folder));
        let failures = failures.into_iter().map(|issue| (Some(root), issue));
        self.failures.extend(failures);
    }

    /// What went wrong, each issue with the file it is about if a list can show that: with the
    /// index and the library folders, then in the folder in view under **Locations**, then with
    /// reading indexed files. A path that comes up in several of them is listed once.
    fn issues(&self) -> Vec<(Issue, Option<FileId>)> {
        let failures = self.failures.iter().map(|(_, issue)| (issue.clone(), None));
        let live = self.live.iter().flat_map(Live::issues);
        let indexed = self.entries.iter().filter_map(|entry| {
            let (reason, error) = entry.problem()?;
            let root = self.roots.iter().find(|root| root.id == entry.root)?;
            Some((
                Issue::new("Failed to read", root.folder(&entry.path), reason, error),
                Some(entry.id),
            ))
        });
        let mut known = HashSet::new();
        failures
            .chain(live)
            .chain(indexed)
            .filter(|(issue, _)| known.insert(issue.path().to_owned()))
            .collect()
    }
}

/// The issue of a subfolder or entry of `folder` that could not be listed.
fn unlisted_issue(folder: &Path, (path, error): &(PathBuf, io::Error)) -> Issue {
    let reason = format!("Cannot access it: {}", access_reason(error));
    Issue::new(
        "Failed to list",
        folder.join(path),
        reason,
        error.to_string(),
    )
}

#[cfg(test)]
pub(super) mod tests;
