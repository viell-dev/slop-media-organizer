//! The library window: libraries and their folders in a Navigation panel, their files in a list
//! that selects whole files, the tag editor opened on the selection, and the list of issues.
//! Folders outside the library are listed from **This device** in the same panel.
//!
//! The index lives on a background thread. The window keeps its own copy of the entries, shares
//! them with the file list, and updates both as the thread reports changes. The files of a
//! folder under **This device** are kept apart from them and never reach the index.

mod actions;
mod adding;
mod artwork;
mod converting;
mod deleting;
mod editing;
mod editor_playback;
mod equalizer;
mod forgetting;
mod instance;
mod languages;
mod libraries;
mod live;
mod marks;
#[cfg(not(windows))]
mod mpris;
mod navigation;
mod now_playing;
mod opening;
mod panels;
mod player;
mod playlist;
mod progress;
mod refresh;
mod remote;
mod renaming;
mod restarting;
mod rows;
mod samples;
mod save_later;
mod search;
#[cfg(windows)]
mod smtc;
mod subtracks;
mod updates;
mod video;
mod window;
mod worker;

use std::{
    cell::{OnceCell, RefCell},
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
use media_organizer::{
    folder::Columns,
    grid::{Grid, RecordId, Source},
    issues::{Issue, access_reason},
    library::{
        self as index, Change, Entry, Event, FileId, Files, ListState, Listing, Moved, Names,
        Playing, Presence, Query, Refresh, RenamedFiles, Root, RootId, Rules, Song, Songs,
        SortOrder, Step, Texts, choices, folders, unavailable_folders,
    },
    menu_entry::MenuEntry,
    player::Output,
    tags::{Custom, may_be_cd},
    tr, tr_count, tr_in,
    translation::Language,
};

#[cfg(not(windows))]
use self::mpris::Mpris as DesktopControls;
#[cfg(windows)]
use self::smtc::Smtc as DesktopControls;
use self::{
    deleting::Deleting,
    instance::Ending,
    live::Live,
    navigation::{Browse, Navigation, Shown, Target},
    opening::Opening,
    panels::Panels,
    player::PlayerBar,
    playlist::{At, PlaylistPanel},
    progress::Progress,
    renaming::Renames,
    updates::App,
    worker::{Job, Message},
};
pub(super) use self::{
    instance::Instance,
    navigation::{Group, Layout, Places},
    opening::Given,
};
use super::{
    MAX_ROWS,
    appearance::{Appearance, Style},
    canvas::Canvas,
    column_settings::{FileView, Table},
    computed::ComputedColumns,
    custom_tags::CustomTags,
    dialog,
    editor::{self, APP_NAME},
    file_manager,
    issues::{self, ListButton},
    settings::{self, Known, Pages, Settings},
    soon,
};
pub(super) use media_organizer::folder::printable_string as printable;

pub(super) use self::updates::Updates;

/// How often the window collects news from the index thread while it has work.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How often at most the navigation tree takes new field values while files are being read.
const VALUES_INTERVAL: Duration = Duration::from_secs(1);

/// Where the library keeps its data and settings, and where the sound goes.
#[derive(Clone, Debug)]
pub(super) struct Paths {
    /// The index database.
    pub(super) database: PathBuf,
    /// Why nobody knows whether another copy of the app has the index, which is not used then.
    pub(super) unusable: Option<String>,
    /// Column settings of the file list.
    pub(super) columns: PathBuf,
    /// Column settings of the tag editor.
    pub(super) editor_columns: PathBuf,
    /// The computed columns.
    pub(super) computed_columns: PathBuf,
    /// What the user chooses in **Settings**.
    pub(super) settings: PathBuf,
    /// The templates to rename files with.
    pub(super) templates: PathBuf,
    /// What is chosen for converting files.
    pub(super) converting: PathBuf,
    /// The folder for programs that the app uses, such as FFmpeg.
    pub(super) programs: PathBuf,
    /// Which template the tag wizard has.
    pub(super) wizard: PathBuf,
    /// Settings of the player.
    pub(super) player: PathBuf,
    /// How large the panels are, and which are open.
    panels: PathBuf,
    /// The songs of the playlist.
    pub(super) playlist: PathBuf,
    /// Column settings of the playlist.
    pub(super) playlist_columns: PathBuf,
    pub(super) output: Output,
    /// The service that knows whether the desktop prefers light or dark.
    pub(super) portal: &'static str,
    /// What **This device** lists.
    pub(super) places: Places,
    /// The copy of the app that runs, if it is one that can hear of newer versions.
    pub(super) copy: Option<App>,
    /// Its entry in the application menu, if it can have one.
    pub(super) menu_entry: Option<MenuEntry>,
}

impl Paths {
    /// The user's data and settings folders, unless an earlier version that is open has them.
    pub(super) fn user() -> Option<Self> {
        let [config, data] = instance::folders()?;
        let menu_entry = MenuEntry::running();
        if let Some(Err(error)) = menu_entry.as_ref().map(MenuEntry::renew) {
            eprintln!("{error}");
        }
        Some(Self {
            database: data.join(instance::INDEX),
            unusable: None,
            columns: config.join("library-columns.ini"),
            editor_columns: config.join("columns.ini"),
            computed_columns: config.join("computed-columns.ini"),
            settings: config.join("settings.ini"),
            templates: config.join("rename.ini"),
            converting: config.join("converting.ini"),
            programs: data.join("programs"),
            wizard: config.join("wizard.ini"),
            player: config.join("player.ini"),
            panels: config.join("panels.ini"),
            playlist: data.join("playlist.m3u8"),
            playlist_columns: config.join("playlist-columns.ini"),
            output: Output::Default,
            portal: "org.freedesktop.portal.Desktop",
            places: Places::system(),
            copy: App::running(),
            menu_entry,
        })
    }
}

fn build(app: &gtk::Application, paths: &Paths) -> (gtk::ApplicationWindow, Rc<Library>) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .build();
    dialog::fill_when_maximized(&window);
    let library = Library::new(&window, paths);
    library.install_actions(app, &window);
    file_manager::install(&window);
    library.connect_search();
    library.connect_samples();
    library.connect_drops(&window);
    library.player.connect_keys(&window);
    library.fill_header();
    window.set_titlebar(Some(&library.header));
    window.set_child(Some(&library.layout(&window)));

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
            let state = library.state.borrow();
            choices(state.files(), requests, &mut library.order.borrow_mut())
        })
    });
    let weak = Rc::downgrade(&library);
    library.navigation.set_menu(move |target| {
        let library = weak.upgrade()?;
        let deletable = !library.navigation.is_place(target);
        let menu = library.state.borrow().menu(target, deletable)?;
        Some(menu.upcast())
    });
    library.connect_list();
    window.connect_close_request({
        let library = Rc::clone(&library);
        move |_| {
            if let Some(editor) = library.editor() {
                if editor.is_visible() {
                    // The editor asks before discarding edits. Close the library afterwards.
                    editor.close();
                    return glib::Propagation::Stop;
                }
                // It is still reading files, and has nothing to lose.
                editor.destroy();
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
    /// What the list has in its middle while the library is empty.
    welcome: gtk::ScrolledWindow,
    /// The languages in it.
    languages: gtk::Box,
    search: gtk::SearchEntry,
    status: gtk::Label,
    issues: ListButton,
    report: gtk::Label,
    player: Rc<PlayerBar>,
    /// The file that the list marks as played.
    playing: RefCell<Option<Playing>>,
    /// The player as the desktop sees and controls it, until the window closes.
    desktop: RefCell<Option<Rc<DesktopControls>>>,
    paths: Paths,
    settings: RefCell<Settings>,
    style: Rc<Style>,
    /// The title bar, which has the window controls.
    header: gtk::HeaderBar,
    /// Offers newer versions, if the app can update itself.
    updates: Option<Rc<Updates>>,
    /// Takes what is left to do once the window has closed.
    ending: OnceCell<Rc<Ending>>,
    panels: OnceCell<Panels>,
    /// The custom tags, which the file list and the tag editor have columns for.
    custom_tags: Rc<CustomTags>,
    /// The computed columns, which only the file list and the playlist have.
    computed: Rc<ComputedColumns>,
    messages: Rc<Receiver<Message>>,
    /// The sort orders of artists and other names, learned from the files when they are needed.
    order: RefCell<SortOrder>,
    /// The files that the system passes to the app.
    opening: RefCell<Opening>,
    state: RefCell<State>,
}

#[derive(Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each can be true without the others"
)]
struct State {
    jobs: Option<Sender<(Job, Arc<AtomicBool>)>>,
    /// Jobs sent and not yet ended, the running one first, each with its cancel flag.
    pending: VecDeque<(Pending, Arc<AtomicBool>)>,
    poll: Option<glib::SourceId>,
    ready: bool,
    libraries: Vec<index::Library>,
    roots: Vec<Root>,
    /// Every indexed file, in the order of a list without a sort. Those that a refresh finds are
    /// at the end until it is over.
    entries: Vec<Rc<Entry>>,
    positions: HashMap<FileId, usize>,
    /// The songs within them.
    songs: Songs,
    /// Whether files were added or moved since they were put in order.
    unordered: bool,
    /// A folder to show once a refresh has found it, until the user navigates or opens the
    /// editor.
    requested: Option<PathBuf>,
    /// A folder to show once the index has opened, the editor has closed and no library folder is
    /// being removed, as that one can be in its way.
    deferred: Option<PathBuf>,
    /// Changes to libraries or folders running alongside the index thread.
    changing: usize,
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
    progress: Progress,
    /// What went wrong other than reading one file: with a library folder in its last refresh,
    /// or with the index itself.
    failures: Vec<(Option<RootId>, Issue)>,
    /// Whether the index could not be opened.
    unavailable: bool,
    editor: Option<glib::WeakRef<gtk::Window>>,
    playback: std::rc::Weak<editor_playback::Playback>,
    renames: Renames,
    /// The dialog that asks how to delete files, if it is open.
    deleting: std::rc::Weak<Deleting>,
    /// Whether a file was being played that is to be deleted, so that the next one follows.
    played_on: bool,
    /// The files of the chosen folder under **This device**, while one is chosen.
    live: Option<Live>,
    /// The number of live lists shown so far, which tells them apart.
    serial: u64,
    /// The name of a chosen folder under **This device** that went away, until another is chosen.
    gone: Option<String>,
}

/// What the index thread has to do.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Pending {
    Open,
    Refresh(Refresh),
    Remove,
    Forget,
    /// Reading the files of a closed editor again.
    Reread,
    Rename,
    /// Reading files that the app has made.
    Add,
    Delete,
}

impl Pending {
    fn of(job: &Job) -> Self {
        match job {
            Job::Refresh(what) => Self::Refresh(what.clone()),
            Job::Remove(..) | Job::RemoveLibrary(..) => Self::Remove,
            Job::Forget(_) => Self::Forget,
            Job::Reread(_) => Self::Reread,
            Job::Rename(_) => Self::Rename,
            Job::Add(_) => Self::Add,
            Job::Delete(..) => Self::Delete,
        }
    }

    fn is_refresh(&self) -> bool {
        matches!(self, Self::Refresh(_))
    }
}

impl Library {
    fn new(window: &gtk::ApplicationWindow, paths: &Paths) -> Rc<Self> {
        let settings = Settings::load(&paths.settings);
        let style = Style::new(paths.portal, settings.appearance);
        let search = settings.search.clone();
        let columns = [
            paths.columns.clone(),
            paths.editor_columns.clone(),
            paths.playlist_columns.clone(),
        ];
        let database = paths
            .unusable
            .clone()
            .map_or(Ok(paths.database.clone()), Err);
        let (jobs, messages) = worker::spawn(database, move || {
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
        let computed = ComputedColumns::load(paths.computed_columns.clone());
        canvas.follow_computed::<Files>(&computed);
        let summary = gtk::Label::new(None);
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
            PlaylistPanel::new(
                &custom_tags,
                &computed,
                paths.playlist.clone(),
                paths.player.clone(),
            ),
        );

        player.set_replay_gain(settings.replay_gain);
        player.set_crossfade(settings.crossfade);
        let state = State {
            jobs: Some(jobs),
            pending: VecDeque::from([(Pending::Open, Arc::default())]),
            max_rows: usize::try_from(MAX_ROWS).expect("the row limit fits usize"),
            ..State::default()
        };
        let new = |this: &std::rc::Weak<Self>, languages: gtk::Box| Self {
            this: this.clone(),
            window: window.downgrade(),
            canvas,
            navigation: Navigation::new(paths.places.clone(), settings.navigation.clone()),
            summary,
            welcome: adding::welcome(&languages),
            languages,
            search: search::field(),
            status: gtk::Label::builder()
                .hexpand(true)
                .xalign(1.0)
                .ellipsize(gtk::pango::EllipsizeMode::Start)
                .build(),
            issues: ListButton::issues(),
            report: gtk::Label::builder().xalign(0.0).build(),
            desktop: RefCell::new(DesktopControls::offer(window, &player)),
            player,
            playing: RefCell::default(),
            paths: paths.clone(),
            header: gtk::HeaderBar::builder()
                .show_title_buttons(settings.appearance.shows_controls())
                .build(),
            updates: paths
                .copy
                .clone()
                .map(|app| Updates::new(app, settings.updates, settings.channel)),
            ending: OnceCell::new(),
            panels: OnceCell::new(),
            settings: RefCell::new(settings),
            style,
            custom_tags,
            computed,
            messages: Rc::new(messages),
            order: RefCell::default(),
            opening: RefCell::default(),
            state: RefCell::new(state),
        };
        Rc::new_cyclic(|this| new(this, languages::list(this.clone())))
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
        self.canvas.set_context_menu(move |record| {
            let Some(library) = weak.upgrade() else {
                return gio::Menu::new().upcast();
            };
            // The click can have selected the first file just now, and an entry that is not
            // available yet does not get the focus.
            library.update_actions();
            library.canvas.read_grid(|grid| rows::menu(grid, record))
        });
        let weak = self.this.clone();
        self.player.now_playing.connect_followed(move |by, value| {
            if let Some(library) = weak.upgrade() {
                library.show_tagged(by, value);
            }
        });
        // Whether there is a previous and a next song depends on the playlist, and how the file
        // that is played looks in the list.
        let weak = self.this.clone();
        self.player.playlist.canvas.connect_grid_changed(move || {
            if let Some(library) = weak.upgrade() {
                library.update_actions();
                library.mark_playing();
            }
        });
        let weak = self.this.clone();
        self.player.stars.connect_rated(move |halves| {
            if let Some(library) = weak.upgrade() {
                library.rate(halves);
            }
        });
        let weak = self.this.clone();
        self.player.connect_changed(move || {
            // The player and the list that a file was opened in can be in the middle of a change.
            let weak = weak.clone();
            soon(move || {
                if let Some(library) = weak.upgrade() {
                    library.update_actions();
                    library.mark_playing();
                }
            });
        });
    }

    /// Show a new list of files.
    fn show_grid(&self, mut grid: Grid) {
        let playing = self.playing.borrow().clone();
        grid.update_marks(|files: &mut Files| files.set_playing(playing));
        self.canvas.set_files(grid, self.file_view());
    }

    /// The row from which the files are opened decides which columns both tables use.
    fn file_view(&self) -> FileView {
        let state = self.state.borrow();
        let library = match self.navigation.target() {
            Some(Target::Library(id)) => Some(id),
            Some(Target::Folder { root, .. }) => state.root(root).map(|root| root.library),
            _ => None,
        };
        FileView {
            additional: library.filter(|&id| state.additional_library(id).is_some()),
            libraries: state.libraries.iter().map(|library| library.id).collect(),
        }
    }

    /// Mark the file that is played in the list, which leaves the selection alone.
    fn mark_playing(&self) {
        let playing = self.player.playing();
        let playback = self.state.borrow().playback.upgrade();
        if let Some(playback) = playback {
            playback.follow(playing.as_ref());
        }
        if *self.playing.borrow() == playing {
            return;
        }
        self.playing.replace(playing.clone());
        self.canvas
            .with_grid(|grid| grid.update_marks(|files: &mut Files| files.set_playing(playing)));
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
                state.progress.restart();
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
        self.show_work();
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
            Message::Opened(index) => self.opened_index(index),
            Message::Unavailable(error) => {
                self.canvas
                    .configure_column_settings(Table::Files, self.paths.columns.clone());
                {
                    let mut state = self.state.borrow_mut();
                    state.jobs = None;
                    state.unavailable = true;
                }
                // Only This device works without the index, and Settings could not show it.
                let mut layout = self.settings.borrow().navigation.clone();
                layout.show(Group::Locations);
                self.navigation.set_layout(layout);
                self.index_failed(tr!("Failed to open the library index"), &error);
                self.restore_playlist(RenamedFiles::default());
                self.update_summary();
                self.open_early();
            }
            Message::Event(event) => self.apply(event),
            Message::Removed(root) => self.removed_folders(&HashSet::from([root])),
            Message::RemovedLibrary(id, roots) => {
                self.state
                    .borrow_mut()
                    .libraries
                    .retain(|known| known.id != id);
                self.removed_folders(&roots);
            }
            Message::NotRemovedLibrary(id) => {
                glib::spawn_future_local(Rc::clone(self).remove_library(id));
            }
            Message::NotRemoved(root) => {
                if let Some(library) = self.this.upgrade() {
                    glib::spawn_future_local(library.remove_folder(root));
                }
            }
            Message::Writing(progress) => {
                if let Some(window) = self.renaming() {
                    window.progress(progress);
                }
            }
            Message::Following(files) => self.follow_renamed(&files),
            Message::Renamed(renamed, last) => self.renamed(&renamed, last),
            Message::Retried(halfway, last) => self.retried(halfway, last),
            Message::Deleting(done) => self.deleting(done),
            Message::Deleted(deleted) => self.deleted(&deleted),
            Message::Failed(error) => {
                self.index_failed(tr!("Failed to update the library index"), &error);
            }
            Message::Done => {
                let (finished, idle) = {
                    let mut state = self.state.borrow_mut();
                    state.progress.end();
                    let finished = state.pending.pop_front().map(|(kind, _)| kind);
                    (finished, state.is_idle())
                };
                self.refresh_values(true);
                self.order_files();
                if finished == Some(Pending::Reread) {
                    // The edited rows move to where their new values sort, even after a failure
                    // part of the way.
                    self.canvas.with_grid(Grid::resort);
                }
                if idle {
                    // A requested folder that nothing found stays at its library folder.
                    self.state.borrow_mut().requested = None;
                }
                if finished == Some(Pending::Remove) {
                    self.show_deferred();
                }
            }
        }
    }

    /// Show the stored index.
    fn opened_index(self: &Rc<Self>, index: worker::Index) {
        // The column settings name the custom tags' columns, so they load once the
        // grid has those.
        self.custom_tags.set(&index.custom);
        self.canvas
            .configure_column_settings(Table::Files, self.paths.columns.clone());
        editor::show_new_tags(&self.custom_tags, self.paths.editor_columns.clone());
        {
            let mut state = self.state.borrow_mut();
            state.ready = true;
            state.libraries = index.libraries;
            state.roots = index.roots;
            state.entries = index.entries.into_iter().map(Rc::new).collect();
            state.index_positions();
            state.find_songs(&index.custom);
            state.values_changed = true;
            state.renames.last = index.last;
            state.renames.halfway = index.halfway;
        }
        self.restore_playlist(index.renamed.unwrap_or_default());
        self.show_names();
        self.show_folders();
        self.show_scope();
        self.show_deferred();
        self.open_early();
    }

    fn apply(&self, event: Event) {
        {
            // Reading the files of a closed editor again is not part of it.
            let mut state = self.state.borrow_mut();
            if state.is_refreshing() {
                state.progress.follow(&event);
            }
        }
        match event {
            Event::Moved(moved) => self.apply_moves(moved),
            Event::Added(files) | Event::Found(files) => self.add_files(Vec::new(), files),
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
                let changed: Vec<_> = {
                    let mut state = self.state.borrow_mut();
                    state.values_changed = true;
                    let batch = batch.into_iter();
                    let changed = batch.filter_map(|(id, stamp, content)| {
                        state.replace(id, |entry| {
                            entry.stamp = Some(stamp);
                            entry.content = content;
                            entry.presence = Presence::Found;
                        })
                    });
                    let changed: Vec<_> = changed.collect();
                    if state.is_refreshing() {
                        let files = changed.iter().map(|change| change.new.root);
                        state.progress.read(files);
                    }
                    changed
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
                        let reason = access_reason(&error);
                        let reason = if folder.as_os_str().is_empty() {
                            tr!("Cannot access the library folder: {reason}", reason)
                        } else {
                            tr!("Cannot access the folder: {reason}", reason)
                        };
                        let (folder, error) = (root.folder(&folder), error.to_string());
                        let issue = Issue::new(tr!("Failed to read"), &folder, reason, error);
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
            Event::Looking(_) | Event::Finished => {}
        }
    }

    /// Take what a scan of a folder found.
    fn apply_listing(&self, listing: Listing) {
        let changed = {
            let mut state = self.state.borrow_mut();
            if let Some(root) = state.root(listing.root).cloned() {
                let unlisted = listing.unlisted.iter();
                let issues = unlisted.map(|item| unlisted_issue(&root.path, item));
                state.set_failures(root.id, &root.folder(&listing.folder), issues);
            }
            state.set_presence(&listing.changed)
        };
        self.add_files(changed, listing.added);
    }

    /// Take the new files that a refresh has found, with what it has changed.
    fn add_files(&self, changed: Vec<Change>, added: Vec<Entry>) {
        let added: Vec<_> = added.into_iter().map(Rc::new).collect();
        {
            let mut state = self.state.borrow_mut();
            for entry in &added {
                let position = state.entries.len();
                state.positions.insert(entry.id, position);
                state.entries.push(Rc::clone(entry));
            }
            state.unordered |= !added.is_empty();
        }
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
            state.unordered |= !moved.is_empty();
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

    /// Put files that a refresh has added or moved where they belong, also in the list in view.
    fn order_files(&self) {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        if !std::mem::take(&mut state.unordered) {
            return;
        }
        index::sort_files(&mut state.entries, &state.roots);
        state.index_positions();
        // A list of This device has its own files.
        if state.live.is_some() {
            return;
        }
        let place = |entry: &Entry| (state.positions.get(&entry.id.file()), entry.id);
        self.canvas.with_grid(|grid| {
            let order = grid.source::<Files>().map(|files| {
                let mut records: Vec<_> = (0..files.records()).map(RecordId).collect();
                records.sort_by_key(|&record| place(files.entry(record)));
                records
            });
            if let Some(order) = order {
                grid.rearrange(order);
            }
        });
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
            let songs = songs.map(|(old, new)| (old.path(), new));
            // Where the app has given files other names, the playlist has these already. Another one
            // can have the old name by now.
            songs
                .filter(|(old, new)| !state.renames.has_followed(old, &new.path()))
                .collect()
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
        // A list of This device shows no indexed files.
        let Some(scope) = self.scope() else {
            return;
        };
        let step = self.with_list(&scope, |list, _, rules| {
            self.with_files(|listed| list.follow(&changed, added, rules, listed))
        });
        match step {
            Step::Add(added) => {
                let changed = changed.into_iter();
                let rows =
                    changed.flat_map(|change| [change.new].into_iter().chain(change.new_songs));
                self.update_files(rows, added);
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
        let in_scope = scope.filter(&state.roots, &state.entries, &state.songs, &mut order);
        let below = state.lists_below(scope);
        let found = state
            .texts
            .filter(&state.query, &targets, &state.roots, &custom);
        let rules = Rules {
            in_scope: Box::new(in_scope),
            found: Box::new(found),
            limit: state.max_rows,
            songs: &state.songs,
            below,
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

    /// List every file that has this value, whatever the search asks for.
    fn show_tagged(&self, by: Browse, value: &str) {
        let target = {
            let mut order = self.order.borrow_mut();
            if let Some(field) = by.sorted_by() {
                order.learn(field, self.state.borrow().files());
            }
            by.with(value, &order)
        };
        self.end_search();
        if let Some(target) = target
            && self.navigation.select(&target)
            && let Some(panels) = self.panels.get()
        {
            // Without it, nothing would say which files these are.
            panels.open("navigation");
        }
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
        let tagged = matches!(self.scope(), Some(index::Scope::Tagged(_)));
        if tagged {
            self.show_scope();
        }
        tagged
    }

    /// Find the songs within all files again with other definitions, which let other lists count.
    fn find_songs(&self, custom: &Custom) {
        let mut state = self.state.borrow_mut();
        state.find_songs(custom);
        if let Some(live) = &mut state.live {
            live.find_songs(custom);
        }
    }

    /// List the files in view again with the songs that they have now.
    fn show_again(&self) {
        let live = self.state.borrow().live.is_some();
        if live {
            self.show_found(self.selected());
        } else {
            self.show_scope();
        }
    }

    /// Add the files that the chosen group of names has gained with new sort orders to the list,
    /// and count its files by those. Files that have left it stay in the list, as they do when
    /// their tags change.
    fn follow_sort_order(&self) {
        let Some(scope) = self.scope() else {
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

    /// The indexed files of the chosen row.
    fn scope(&self) -> Option<index::Scope> {
        self.navigation
            .scope(self.settings.borrow().subfolders.library)
    }

    /// Show the files of the selected navigation item that the search finds, keeping those
    /// selected that were.
    fn show_scope(&self) {
        match self.navigation.target() {
            Some(Target::Locations | Target::Drive(_)) => return self.show_place(None),
            Some(Target::Place(folder)) => return self.show_place(Some(folder)),
            _ => {}
        }
        // Leaving This device ends its listing.
        let was_live = self.state.borrow_mut().live.take().is_some();
        let scope = self.scope();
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
        let columns = self.columns();
        let files = {
            let state = self.state.borrow();
            if scope.is_some_and(|scope| state.lists_below(&scope)) {
                Files::with_songs_below(&state.roots, shown, columns)
            } else {
                Files::new(&state.roots, shown, columns)
            }
        };
        let records: Vec<_> = selected.iter().filter_map(|id| files.record(*id)).collect();
        let cursor = cursor.and_then(|id| files.record(id));
        let mut grid = Grid::with_row_selection(Box::new(files));
        if !was_live {
            self.canvas
                .read_grid(|before| grid.restore_expansion(before));
        }
        grid.select_records(records, cursor);
        self.show_grid(grid);
        self.update_summary();
        self.update_issues();
    }

    /// The columns of the file list.
    fn columns(&self) -> Columns {
        Columns::new(self.custom_tags.current()).with_computed(self.computed.current())
    }

    /// Show a folder. If no library folder contains it, it is first added to the selected
    /// library, or the library of the selected folder.
    ///
    /// A folder the index does not list yet, such as one created since the last refresh, is shown
    /// once a refresh finds it. Until then its library folder is shown. A folder requested while
    /// the index opens, the editor is open or a library folder is being removed waits for them.
    fn show_folder(self: &Rc<Self>, folder: PathBuf) {
        let ready = {
            let state = self.state.borrow();
            state.ready && !state.is_removing()
        };
        if !ready || self.editor().is_some() {
            self.state.borrow_mut().deferred = Some(folder);
            return;
        }
        let found = self.state.borrow().locate(&folder);
        let Some((root, path)) = found else {
            return self.add_new(self.navigation.library(), vec![folder]);
        };
        // The folder is shown whole, whatever the search asks for.
        self.end_search();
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

    /// Show the folder that had to wait, if there is one.
    fn show_deferred(self: &Rc<Self>) {
        let deferred = self.state.borrow_mut().deferred.take();
        if let Some(folder) = deferred {
            self.show_folder(folder);
        }
    }

    /// Call the library folders by their names in the lists too. One that is added or removed can
    /// change those of the others.
    fn show_names(&self) {
        let names = Names::new(&self.state.borrow().roots);
        self.player.playlist.set_names(names.clone());
        // A list of This device has a folder of its own.
        if self.state.borrow().live.is_some() {
            return;
        }
        self.canvas.with_grid(|grid| {
            if grid.update_source(|files: &mut Files| files.set_names(names)) == Some(true) {
                grid.resort();
            }
        });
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
        if let Some(window) = self.window.upgrade() {
            self.open_settings_over(window.upcast_ref(), || {});
        }
    }

    /// Open the settings over a window. `applied` runs each time that others are in use.
    fn open_settings_over(&self, window: &gtk::Window, applied: impl Fn() + 'static) -> Pages {
        let known = Known {
            libraries: self.state.borrow().libraries.clone(),
            custom: self.custom_tags.current(),
            updates: self.updates.clone(),
            menu_entry: self.paths.menu_entry.clone(),
            programs: self.paths.programs.clone(),
            restart: self.restarts_from(window),
        };
        // This decides nothing new, so what then differs on Apply is what the user changed.
        let settings = self.settings.borrow().complete(&known);
        self.settings.replace(settings.clone());
        let library = self.this.clone();
        let apply = move |from: &Settings, to: &Settings| match library.upgrade() {
            Some(library) => library.apply_settings(from, to).inspect(|_| applied()),
            None => Ok(to.clone()),
        };
        let library = self.this.clone();
        let show = move |appearance: Appearance| {
            if let Some(library) = library.upgrade() {
                library.style.show(appearance);
                library
                    .header
                    .set_show_title_buttons(appearance.shows_controls());
            }
        };
        settings::open(
            window,
            &self.paths.settings,
            settings,
            &known,
            &self.custom_tags,
            apply,
            show,
        )
    }

    /// Keep new settings that were made of `from` and put them to use, or change nothing if they
    /// cannot be stored. Returned are the settings as they are kept.
    fn apply_settings(&self, from: &Settings, to: &Settings) -> Result<Settings, String> {
        let mut settings = to.clone();
        let store = || {
            let store = || to.store(&self.settings.borrow(), &self.paths.settings);
            match &self.paths.menu_entry {
                Some(entry) if to.in_menu != from.in_menu => entry.set_with(to.in_menu, store),
                _ => store(),
            }
        };
        if to.tags == from.tags {
            store()?;
        } else {
            let stored = self.custom_tags.store_with(&from.tags, &to.tags, store);
            stored.map_err(|error| error.to_string())?;
            settings.tags = self.custom_tags.current();
        }
        let old = self.settings.replace(settings.clone());
        let mut listed = match self.navigation.target() {
            Some(Target::Folder { .. } | Target::UnavailableIn { .. }) => {
                settings.subfolders.library != old.subfolders.library
            }
            Some(Target::Place(_)) => settings.subfolders.device != old.subfolders.device,
            _ => false,
        };
        if settings.navigation != old.navigation {
            listed |= self.navigation.set_layout(settings.navigation.clone());
        }
        self.player.set_replay_gain(settings.replay_gain);
        self.player.set_crossfade(settings.crossfade);
        if let Some(updates) = &self.updates {
            updates.set_wanted(settings.updates, settings.channel);
        }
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

    async fn remove_folder(self: Rc<Self>, root: RootId) {
        let (path, files) = {
            let state = self.state.borrow();
            let files = state.entries.iter().filter(|entry| entry.root == root);
            let Some(root) = state.root(root) else {
                return;
            };
            (root.path.display().to_string(), files.count())
        };
        let mut detail = tr_count!(
            "The library forgets {files} file in {path}. The file stays on disk, and adding the \
             folder again lists it anew.",
            "The library forgets {files} files in {path}. The files stay on disk, and adding the \
             folder again lists them anew.",
            files,
            path
        );
        let lost = match self.custom_tags.kept_in(root) {
            Ok(lost) => lost,
            Err(error) => {
                self.index_failed(tr!("Failed to read the library index"), &error.to_string());
                self.update_issues();
                return;
            }
        };
        if !lost.is_empty() {
            detail.push_str("\n\n");
            detail.push_str(&lost_values(lost.len()));
        }
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(tr!("Remove this folder from the library?"))
            .detail(detail)
            .buttons([tr!("Cancel"), tr!("Remove from Library")])
            .cancel_button(0)
            .default_button(0)
            .build();
        if dialog.choose_future(self.window.upgrade().as_ref()).await != Ok(1) {
            return;
        }
        // A refresh may still be writing entries of the folder. Stop it first and start it
        // again once the folder is gone.
        self.remove(Job::Remove(root, lost));
    }

    fn remove(self: &Rc<Self>, job: Job) {
        let interrupted = self.interrupt_refreshes();
        self.send(job);
        for what in interrupted {
            self.send(Job::Refresh(what));
        }
        self.update_actions();
    }

    /// Stop every refresh that is not done yet. Returned is what they were to do.
    fn interrupt_refreshes(&self) -> Vec<Refresh> {
        let state = self.state.borrow();
        let refreshes = state.pending.iter().filter_map(|(kind, stop)| {
            let Pending::Refresh(what) = kind else {
                return None;
            };
            stop.store(true, Ordering::Relaxed);
            Some(what.clone())
        });
        refreshes.collect()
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
    /// as those from **This device**, are read in the background. Files that were `renamed` since are
    /// looked for under their new paths.
    fn restore_playlist(&self, renamed: RenamedFiles) {
        // The custom tags have their columns by now, as in the file list.
        let columns = self.paths.playlist_columns.clone();
        let canvas = &self.player.playlist.canvas;
        canvas.configure_column_settings(Table::Playlist, columns);
        let mut unknown = Vec::new();
        self.player.playlist.restore(|files, when| {
            let now = renaming::new_paths(renamed, when);
            let files = files.iter().map(|file| now.get(file).unwrap_or(file));
            let files: Vec<_> = files.cloned().collect();
            self.songs_of(&files, &mut unknown)
        });
        self.player.show_order();
        live::read_songs(unknown, Rc::downgrade(&self.player));
    }

    /// Songs for the playlist with what the index knows of these files. The `unknown` ones are still to
    /// be [read](live::read_songs).
    fn songs_of(&self, files: &[PathBuf], unknown: &mut Vec<Song>) -> Vec<Song> {
        let state = self.state.borrow();
        let indexed = state.indexed(files);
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
    }

    /// Add songs to the playlist. Return whether it has room for them.
    fn add_to_playlist(&self, songs: Vec<Song>, at: At) -> bool {
        let is_added = self.player.playlist.add(songs, at);
        if !is_added {
            let detail = tr!(
                "It can have {most} files. Nothing was added.",
                most = MAX_ROWS
            );
            self.refuse(tr!("The playlist is full"), &detail);
        }
        is_added
    }

    /// Say that something was not done, and why.
    fn refuse(&self, message: &str, reason: &str) {
        if let Some(window) = self.window.upgrade() {
            dialog::refuse(window.upcast_ref(), message, reason);
        }
    }

    fn update_summary(&self) {
        let state = self.state.borrow();
        let name = self.navigation.name();
        let target = self.navigation.target();
        let in_scope = state.live.as_ref().map_or(state.list.in_scope, Live::total);
        let searched = (!state.query.is_empty()).then_some(in_scope);
        let listed = self
            .canvas
            .read_grid(|grid| rows::summary(grid, &name, searched));
        let opening = !state.ready && state.jobs.is_some();
        let in_locations = target.as_ref().is_some_and(Target::in_locations);
        // Neither the whole collection nor a library has anything to list without a folder.
        let has_folder = match &target {
            Some(Target::Library(id)) => state.roots.iter().any(|root| root.library == *id),
            _ => !state.roots.is_empty(),
        };
        let is_empty = !opening && !state.unavailable && !has_folder;
        self.welcome.set_visible(is_empty && !in_locations);
        self.languages
            .set_visible(state.roots.is_empty() && Language::ALL.len() > 1);
        let text = if in_locations {
            let text = match &state.live {
                Some(live) => live.summary(&name, listed, state.max_rows),
                None => self.navigation.drive_status().unwrap_or_else(|| {
                    tr!("Choose a folder under This device to list its files").to_owned()
                }),
            };
            match &state.gone {
                Some(gone) => tr!(
                    // Translators: {gone} is the previous folder. {text} describes the current one.
                    "{gone} is no longer available · {text}",
                    gone,
                    text
                ),
                None => text,
            }
        } else if opening {
            tr!("Opening the library…").to_owned()
        } else if state.unavailable {
            tr!("The library could not be opened").to_owned()
        } else if is_empty {
            name
        } else if self.scope().is_none() {
            tr!("Choose a row under {name} to list its files", name)
        } else if let Some(hidden) = state.list.hidden {
            let limit = state.max_rows;
            if searched.is_some() {
                tr_count!(
                    "{name} has {hidden} found file, more than the {limit} a list can show. \
                     Search for more words.",
                    "{name} has {hidden} found files, more than the {limit} a list can show. \
                     Search for more words.",
                    hidden,
                    name,
                    limit,
                )
            } else {
                tr_count!(
                    "{name} has {hidden} file, more than the {limit} a list can show. \
                     Choose a row with fewer.",
                    "{name} has {hidden} files, more than the {limit} a list can show. \
                     Choose a row with fewer.",
                    hidden,
                    name,
                    limit,
                )
            }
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
        let title = issues::LIBRARY_TITLE;
        issues::open(window.upcast_ref(), title, issues, total, move |files| {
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
                tr!("Opening the library index").to_owned()
            } else if refreshing {
                state.progress.text()
            } else if has(|kind| *kind == Pending::Reread) {
                tr!("Reading the edited files").to_owned()
            } else if has(|kind| *kind == Pending::Rename) {
                tr!("Renaming files").to_owned()
            } else if has(|kind| *kind == Pending::Add) {
                tr!("Reading the new files").to_owned()
            } else if has(|kind| *kind == Pending::Delete) {
                tr!("Deleting files").to_owned()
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
        // The index thread ends after its current job once it has no more to receive. New files are
        // all that would be lost with the next ones, so somebody has to listen for them.
        state.jobs = None;
        if state.pending.iter().any(|(kind, _)| *kind == Pending::Add)
            && let Some(ending) = self.ending.get()
        {
            ending.index.set(Some(Rc::clone(&self.messages)));
        }
        state.live = None;
        if let Some(poll) = state.poll.take() {
            poll.remove();
        }
        drop(state);
        self.desktop.take();
        self.player.close();
        self.canvas.flush_column_settings();
        if let Some(panels) = self.panels.get() {
            panels.save.flush();
        }
    }
}

impl State {
    /// Whether nothing is being done with the index.
    fn is_idle(&self) -> bool {
        self.pending.is_empty() && self.changing == 0
    }

    /// Whether a library folder is to be removed.
    fn is_removing(&self) -> bool {
        let mut pending = self.pending.iter();
        pending.any(|(kind, _)| *kind == Pending::Remove)
    }

    /// Whether the list of a scope has the songs within a file below it. Where files are looked for
    /// by what they have, each song is a row of its own.
    fn lists_below(&self, scope: &index::Scope) -> bool {
        self.query.is_empty() && !matches!(scope, index::Scope::Tagged(_))
    }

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
        let old_songs = self.songs.learn(&new);
        let new_songs = self.songs.of(id).to_vec();
        Some(Change {
            old,
            new,
            old_songs,
            new_songs,
        })
    }

    /// Find the songs within all files, with the definitions that say which lists count.
    fn find_songs(&mut self, custom: &Custom) {
        self.songs = Songs::new(custom.clone());
        for entry in &self.entries {
            self.songs.learn(entry);
        }
    }

    /// The files of the index, each followed by the songs within it.
    fn files(&self) -> impl Iterator<Item = &Rc<Entry>> + Clone {
        self.songs.among(&self.entries)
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
        let custom = self.songs.custom().clone();
        self.find_songs(&custom);
        self.texts = Texts::default();
        self.index_positions();
        self.values_changed = true;
    }

    /// The context menu of a navigation item. A folder under This device can be deletable.
    fn menu(&self, target: &Target, deletable: bool) -> Option<gio::Menu> {
        let item = |label: &str, action: &str, folder: &Path| {
            let item = gio::MenuItem::new(Some(label), None);
            item.set_action_and_target_value(Some(action), Some(&folder.to_variant()));
            item
        };
        let menu = gio::Menu::new();
        if target.can_play() {
            let play = tr_in!("command", "Play");
            menu.append(Some(play), Some("win.play-listed"));
            let add = tr!("Add to Playlist");
            menu.append(Some(add), Some("win.add-listed-to-playlist"));
        }
        match target {
            Target::All | Target::Library(_) => {
                menu.append(Some(tr!("New Library")), Some("win.new-library"));
                if let Target::Library(id) = target {
                    menu.append(Some(tr!("Add Folder")), Some("win.add-folder"));
                    let command = |label, action| {
                        let item = gio::MenuItem::new(Some(label), None);
                        item.set_action_and_target_value(Some(action), Some(&id.0.to_variant()));
                        menu.append_item(&item);
                    };
                    command(tr!("Rename Library"), "win.rename-library");
                    if self.additional_library(*id).is_some() {
                        command(tr!("Remove Library"), "win.remove-library");
                    }
                }
            }
            Target::Folder { root, path } | Target::UnavailableIn { root, path } => {
                let folder = self.root(*root)?.folder(path);
                menu.append_item(&item(tr!("Refresh"), "win.refresh-folder", &folder));
                menu.append_item(&file_manager::open_item(&folder));
                if path.as_os_str().is_empty() {
                    // Not in a section of its own. GTK adds the line between sections once the
                    // menu has its size, which then is too small.
                    if self.libraries.len() > 1 {
                        let label = tr!("Move to Library");
                        menu.append_item(&item(label, "win.move-to-library", &folder));
                    }
                    let label = tr!("Remove Folder from Library");
                    menu.append_item(&item(label, "win.remove-from-library", &folder));
                }
                // Under Unavailable files, the row does not show the files that would go.
                if matches!(target, Target::Folder { .. }) {
                    let label = tr!("Delete Folder");
                    menu.append_item(&item(label, "win.delete-folder", &folder));
                }
            }
            Target::Place(folder) => {
                let is_disc = may_be_cd(folder);
                if is_disc {
                    let label = tr!(
                        // Translators: To rip is to make files of the songs on a music CD.
                        "Rip All Songs"
                    );
                    menu.append(Some(label), Some("win.rip-listed"));
                }
                // A music CD cannot be in the library. On Windows, only the drive knows that it is
                // one. The window must not wait for that, so the library says it there. The command
                // above is off for a disc that turns out to have no songs.
                if is_disc && cfg!(unix) {
                    return Some(menu);
                }
                let label = if self.locate(folder).is_some() {
                    tr!("Show in Library")
                } else {
                    tr!("Add to Library")
                };
                menu.append_item(&item(label, "win.add-to-library", folder));
                menu.append_item(&file_manager::open_item(folder));
                if deletable {
                    let label = tr!("Delete Folder");
                    menu.append_item(&item(label, "win.delete-folder", folder));
                }
            }
            _ => {}
        }
        (menu.n_items() > 0).then_some(menu)
    }

    /// The first library in creation order stays and shares its columns with the collection.
    fn additional_library(&self, id: index::LibraryId) -> Option<&index::Library> {
        self.libraries.iter().skip(1).find(|item| item.id == id)
    }

    fn root(&self, id: RootId) -> Option<&Root> {
        self.roots.iter().find(|root| root.id == id)
    }

    /// Return the library folder containing `folder` and the folder's path within it.
    fn locate(&self, folder: &Path) -> Option<(RootId, PathBuf)> {
        self.roots.iter().find_map(|root| {
            let path = crate::paths::within(folder, &root.path)?;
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
    /// index and the library folders, then in the folder in view under **This device**, then with
    /// indexed files. A path that comes up in several of them is listed once.
    fn issues(&self) -> Vec<(Issue, Option<FileId>)> {
        let failures = self.failures.iter().map(|(_, issue)| issue.clone());
        let failures = failures.chain(self.halfway_issue());
        let failures = failures.map(|issue| (issue, None));
        let live = self.live.iter().flat_map(Live::issues);
        let indexed = self.entries.iter().filter_map(|entry| {
            let root = self.roots.iter().find(|root| root.id == entry.root)?;
            let issue = file_issue(entry, &self.songs, || root.folder(&entry.path))?;
            Some((issue, Some(entry.id)))
        });
        let mut known = HashSet::new();
        failures
            .chain(live)
            .chain(indexed)
            .filter(|(issue, _)| known.insert(issue.path().to_owned()))
            .collect()
    }
}

/// What a user is told before the library forgets files with values that only it has.
fn lost_values(files: usize) -> String {
    tr_count!(
        "Only the library has some values of {files} file. They are lost.",
        "Only the library has some values of {files} files. They are lost.",
        files
    )
}

/// What is wrong with a file that was found: that it could not be read, or what does not fit in the
/// lists of subtracks that it has.
fn file_issue(entry: &Entry, songs: &Songs, path: impl FnOnce() -> PathBuf) -> Option<Issue> {
    if let Some((reason, error)) = entry.problem() {
        return Some(Issue::new(tr!("Failed to read"), path(), reason, error));
    }
    let found = entry.presence == Presence::Found;
    let mismatch = songs.mismatch(entry.id).filter(|_| found)?;
    let reason = &*mismatch.reason;
    let detail = mismatch.detail.as_deref().unwrap_or(reason);
    // Translators: The user is to do this, as something about the subtracks of a file is unclear.
    let failure = tr!("Check subtracks");
    Some(Issue::new(failure, path(), reason, detail))
}

/// The issue of a subfolder or entry of `folder` that could not be listed.
fn unlisted_issue(folder: &Path, (path, error): &(PathBuf, io::Error)) -> Issue {
    let reason = tr!("Cannot access it: {reason}", reason = access_reason(error));
    Issue::new(
        tr!("Failed to list"),
        folder.join(path),
        reason,
        error.to_string(),
    )
}

#[cfg(test)]
pub(super) mod tests;
