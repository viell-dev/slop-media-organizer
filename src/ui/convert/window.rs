//! The **Convert Files** window itself.

use std::{
    cell::{Cell as Shared, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::convert::{
    Done, Encoding, Event, Fate, Place, Plan, Row, Search, Selection, Sound, Target, noun,
};

use super::{
    Opening, capitalized, choose_folder,
    common::Common,
    no_program,
    running::{News, Running, run},
    table::{Cell, Columns, Table},
    widgets::Widgets,
};
use crate::ui::{appearance::Panel, dialog, editor::count, icons::Icon, library::printable, soon};

const COLUMNS: Columns = &[
    ("File", Some(12), true),
    ("Sound", None, false),
    ("New file", Some(12), true),
    ("Size", Some(26), false),
];

/// How long the files can take to be read before the window says that they take a while.
const PATIENCE: Duration = Duration::from_millis(200);

const READING: &str = "Reading the files…";

const NO_FORMAT: &str = "No format makes these files better or smaller without a loss. Turn on \
                         “Show all formats” to convert them anyway.";

pub(in crate::ui) struct ConvertFiles {
    window: glib::WeakRef<gtk::Window>,
    /// Whether it was shown. It may be closed again by now.
    shown: Shared<bool>,
    opening: Opening,
    state: RefCell<State>,
    table: Table,
    common: Common,
    widgets: Widgets,
}

#[derive(Default)]
struct State {
    /// Counts what is worked out in the background, so that only the last result is taken.
    serial: u64,
    /// Stops the reading of the files.
    reading: Arc<AtomicBool>,
    /// The files and what converts them, once they are read.
    known: Option<(Arc<Selection>, Search)>,
    /// The folder that the user has chosen for the new files.
    folder: Option<PathBuf>,
    /// What the choices come to, once that is worked out.
    plan: Option<Plan>,
    running: Option<Running>,
}

/// Open the window on files. `closed` runs once it has closed.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    opening: Opening,
    closed: impl FnOnce() + 'static,
) -> Rc<ConvertFiles> {
    let (window, content) = dialog::titled(parent, Icon::Convert, "Convert Files", 880);
    // Enough for the advanced view with a warning, as some systems do not let a window grow later.
    window.set_default_height(720);
    dialog::set_panel(&window, Panel::Files);
    let this = Rc::new(ConvertFiles {
        window: window.downgrade(),
        shown: Shared::new(false),
        state: RefCell::default(),
        table: Table::new("Files to convert", COLUMNS),
        common: Common::new(opening.choices.clone()),
        widgets: Widgets::new(),
        opening,
    });
    let grid = this.widgets.grid(&this.common);
    this.common.arrange(&content, &grid, &this.table);
    this.common.commit.set_label("Convert");
    window.set_default_widget(Some(&this.common.commit));
    this.connect();
    this.connect_advanced();
    this.read();
    let closed = Shared::new(Some(closed));
    let held = Rc::clone(&this);
    window.connect_close_request(move |_| {
        if held.stop() {
            return glib::Propagation::Stop;
        }
        if let Some(closed) = closed.take() {
            soon(closed);
        }
        glib::Propagation::Proceed
    });
    this
}

impl ConvertFiles {
    pub(in crate::ui) fn window(&self) -> Option<gtk::Window> {
        self.window.upgrade()
    }

    fn present(&self) {
        if !self.shown.replace(true)
            && let Some(window) = self.window()
        {
            window.present();
        }
    }

    fn connect(self: &Rc<Self>) {
        let (common, widgets) = (&self.common, &self.widgets);
        let click = |button: &gtk::Button, run: fn(&Rc<Self>)| {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| run(&this)
            ));
        };
        click(&common.settings, Self::open_settings);
        click(&widgets.choose, |this| {
            glib::spawn_future_local(Rc::clone(this).ask_for_folder());
        });
        click(&common.cancel, |this| {
            if let Some(window) = this.window() {
                window.close();
            }
        });
        click(&common.commit, Self::commit);
        click(&common.mode, |this| {
            this.common.set_advanced(!this.common.is_advanced());
            this.update();
        });
        common.formats.connect_chosen(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move || this.update()
        ));
        widgets.all.connect_toggled(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| this.offer()
        ));
        for option in [&widgets.beside, &widgets.converted, &widgets.elsewhere] {
            option.connect_toggled(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |option| {
                    if option.is_active() {
                        this.update();
                    }
                }
            ));
        }
    }

    /// Follow what is chosen in the advanced view.
    fn connect_advanced(self: &Rc<Self>) {
        let [chosen, typed] = [(); 2].map(|()| Rc::downgrade(self));
        self.common.advanced.connect_changed(
            move || {
                if let Some(this) = chosen.upgrade() {
                    this.update();
                }
            },
            move || {
                let Some(this) = typed.upgrade() else { return };
                let serial = this.begin();
                let this = Rc::downgrade(&this);
                glib::timeout_add_local_once(super::PAUSE, move || {
                    if let Some(this) = this.upgrade()
                        && this.is_last(serial)
                    {
                        this.update();
                    }
                });
            },
        );
    }

    /// Start something in the background, whose result is only taken if nothing else starts.
    fn begin(&self) -> u64 {
        let mut state = self.state.borrow_mut();
        state.serial += 1;
        state.plan = None;
        self.common.commit.set_sensitive(false);
        state.serial
    }

    fn is_last(&self, serial: u64) -> bool {
        self.state.borrow().serial == serial
    }

    /// Read the files and look for a program, as the settings are now.
    fn read(self: &Rc<Self>) {
        let serial = self.begin();
        let stop = Arc::<AtomicBool>::default();
        {
            let mut state = self.state.borrow_mut();
            state.known = None;
            let before = std::mem::replace(&mut state.reading, Arc::clone(&stop));
            before.store(true, Ordering::Relaxed);
        }
        self.common.top.set_sensitive(false);
        glib::timeout_add_local_once(
            PATIENCE,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move || {
                    if this.state.borrow().known.is_none() {
                        this.table.fill(Vec::new());
                        this.common.say_instead(Some(READING));
                        this.present();
                    }
                }
            ),
        );
        let settings = (self.opening.settings)();
        let songs = self.opening.songs.clone();
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            // A program can take its time at the first start.
            let search = gio::spawn_blocking(move || {
                Search::new(settings.program.as_deref(), &settings.programs)
            });
            let selection =
                gio::spawn_blocking(move || Selection::new(songs, settings.files, &stop));
            let search = search.await.expect("looking for a program does not panic");
            let selection = selection.await.expect("reading files does not panic");
            if let Some(this) = this.upgrade()
                && let Some(selection) = selection
                && this.is_last(serial)
            {
                this.known(Arc::new(selection), search);
            }
        });
    }

    fn known(self: &Rc<Self>, selection: Arc<Selection>, search: Search) {
        let widgets = &self.widgets;
        self.common.top.set_sensitive(true);
        let in_libraries = selection.is_in_libraries();
        widgets.converted.set_sensitive(in_libraries);
        widgets.converted.set_tooltip_text(
            (!in_libraries).then_some("Not all of these files are in a library folder"),
        );
        if !in_libraries && widgets.converted.is_active() {
            widgets.beside.set_active(true);
        }
        self.state.borrow_mut().known = Some((selection, search));
        self.offer();
        self.present();
    }

    /// List the formats that make sense, or all of them.
    fn offer(self: &Rc<Self>) {
        let state = self.state.borrow();
        let Some((selection, search)) = &state.known else {
            return;
        };
        let program = search.program.as_ref();
        let targets = program.map_or_default(|program| program.targets.clone());
        let all = self.widgets.all.is_active();
        let targets = targets.into_iter();
        let targets = targets.filter(|target| all || selection.suits(*target));
        let targets = targets.collect();
        drop(state);
        self.common.formats.offer(targets);
        self.update();
    }

    /// Where the new files go, unless the user still has to say that.
    fn place(&self) -> Option<Place> {
        let widgets = &self.widgets;
        if widgets.beside.is_active() {
            Some(Place::Beside)
        } else if widgets.converted.is_active() {
            Some(Place::Converted)
        } else {
            self.state.borrow().folder.clone().map(Place::Folder)
        }
    }

    /// Work out what the choices come to, and show that.
    fn update(self: &Rc<Self>) {
        let serial = self.begin();
        let common = &self.common;
        let target = common.formats.chosen();
        self.widgets
            .about
            .set_text(target.map_or_default(Target::about));
        let state = self.state.borrow();
        let Some((selection, search)) = &state.known else {
            return;
        };
        let instead = match (selection.trouble(), &search.program, target) {
            (Some(reason), ..) => Some(format!("{reason}.")),
            (_, None, _) => Some(no_program(search)),
            (.., None) => Some(NO_FORMAT.to_owned()),
            _ => None,
        };
        let selection = Arc::clone(selection);
        drop(state);
        let Some(target) = target.filter(|_| instead.is_none()) else {
            common.warn(&[]);
            self.table.fill(Vec::new());
            common.say_instead(instead.as_deref());
            self.show_count(&[]);
            return;
        };
        common.advanced.show(target, selection.is_mixed(target));
        let Some(place) = self.place() else {
            common.warn(&["Choose the folder for the new files.".to_owned()]);
            return;
        };
        let recipe = match common.recipe(target) {
            Ok(recipe) => recipe,
            Err(reason) => return common.warn(&[reason]),
        };
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let plan = gio::spawn_blocking(move || selection.plan(recipe, &place));
            let plan = plan.await.expect("planning does not panic");
            if let Some(this) = this.upgrade()
                && this.is_last(serial)
            {
                this.show(plan);
            }
        });
    }

    fn show(&self, plan: Plan) {
        let common = &self.common;
        common.say_instead(None);
        let rows = plan.rows.iter().map(|row| cells(row, plan.recipe.encoding));
        self.table.fill(rows.collect());
        let texts = plan.trouble.iter().chain(&plan.warnings);
        common.warn(&texts.cloned().collect::<Vec<_>>());
        let what = what_comes_along(plan.recipe.tags, plan.recipe.pictures);
        let note = format!("{what} The files that are there stay as they are.");
        common.note.set_text(&note);
        self.show_count(&plan.rows);
        common.commit.set_sensitive(plan.is_ready());
        self.state.borrow_mut().plan = Some(plan);
    }

    fn show_count(&self, rows: &[Row]) {
        let [one, several] = noun(rows).map(capitalized);
        let label = match rows.iter().filter(|row| row.to().is_some()).count() {
            0 => "Convert".to_owned(),
            converted => format!("Convert {}", count(converted, &one, &several)),
        };
        self.common.commit.set_label(&label);
    }

    fn open_settings(self: &Rc<Self>) {
        let Some(window) = self.window() else { return };
        let this = Rc::downgrade(self);
        let changed = move || {
            if let Some(this) = this.upgrade() {
                this.read();
            }
        };
        (self.opening.change)(&window, Box::new(changed));
    }

    async fn ask_for_folder(self: Rc<Self>) {
        let folder = self.state.borrow().folder.clone();
        if let Some(folder) = choose_folder(self.window().as_ref(), folder).await {
            self.set_folder(folder);
        }
    }

    fn set_folder(self: &Rc<Self>, folder: PathBuf) {
        let widgets = &self.widgets;
        widgets
            .folder
            .set_text(&printable(&folder.to_string_lossy()));
        self.state.borrow_mut().folder = Some(folder);
        if widgets.elsewhere.is_active() {
            self.update();
        } else {
            widgets.elsewhere.set_active(true);
        }
    }

    fn commit(self: &Rc<Self>) {
        let (plan, program) = {
            let mut state = self.state.borrow_mut();
            let known = state.known.as_ref();
            let program = known.and_then(|(_, search)| search.program.clone());
            let Some((plan, program)) = state.plan.take().zip(program) else {
                return;
            };
            (plan, program)
        };
        let window = self.window();
        self.common.start(window.as_ref(), plan.recipe.target());
        let work = plan.work();
        let running = Running::new(plan, window.as_ref(), "Files are being converted");
        let stop = running.signal();
        self.state.borrow_mut().running = Some(running);
        let this = Rc::clone(self);
        glib::spawn_future_local(async move {
            run(work, program, stop, |event| this.follow(event)).await;
            let running = this.state.borrow_mut().running.take();
            if let Some(running) = running {
                this.end(&running);
            }
        });
    }

    /// Take the news about a file, or show how far all of them are.
    fn follow(&self, event: Option<Event>) {
        let mut state = self.state.borrow_mut();
        let Some(running) = &mut state.running else {
            return;
        };
        let Some(event) = event else {
            return running.show_in(&self.common.bar);
        };
        running.take(event, |index, row, news| match news {
            News::Part(part) => {
                let cell = Cell::new(format!("{:.0}%", part * 100.0));
                self.table.set_last(index, [cell]);
            }
            News::Done(done) => {
                let new = glib::format_size(done.size);
                let cell = Cell::new(format!("✓ {} → {new}", size(row)));
                self.table.set_last(index, [cell]);
            }
            News::Failed(reason) => {
                let what = Cell::new(capitalized(reason)).class("error");
                let failed = Cell::new("Failed").class("error");
                self.table.set_last(index, [what, failed]);
            }
        });
    }

    /// Stop what runs now, if anything does. The window stays until it has ended.
    fn stop(&self) -> bool {
        let state = self.state.borrow();
        state.reading.store(true, Ordering::Relaxed);
        if let Some(running) = &state.running {
            running.stop();
            self.common.cancel.set_sensitive(false);
        }
        state.running.is_some()
    }

    /// Show what came of it. The window stays, as this can have taken long.
    fn end(&self, running: &Running) {
        for row in running.left() {
            self.table.set_last(row, [Cell::new("Stopped")]);
        }
        running.sum_up("converted", &self.common);
        self.common.end();
        if !running.done.is_empty() {
            (self.opening.made)(Done::copies(&running.done));
        }
    }
}

/// What the new files get besides the sound.
fn what_comes_along(tags: bool, pictures: bool) -> &'static str {
    match (tags, pictures) {
        (true, true) => "Tags and pictures are copied.",
        (true, false) => "Tags are copied, but no pictures.",
        (false, true) => "Pictures are copied, but no tags.",
        (false, false) => "Neither tags nor pictures are copied.",
    }
}

/// The name of a file as it is shown.
fn name(path: &Path) -> String {
    printable(&path.file_name().unwrap_or_default().to_string_lossy())
}

/// How large a file is now, unless it is missing.
fn size(row: &Row) -> glib::GString {
    let sound = row.sound.as_ref().map(|sound| sound.size);
    let stamp = row.song.entry.stamp.map(|stamp| stamp.size);
    sound.or(stamp).map_or_default(glib::format_size)
}

/// What the table says about a file before it is converted.
fn cells(row: &Row, encoding: Encoding) -> Vec<Cell> {
    let at = |cell: Cell, path: &Path| cell.tip(printable(&path.to_string_lossy()));
    let old = size(row);
    let sound = row.sound.as_ref();
    let mut about = sound.map_or_default(Sound::about);
    let (new, size) = match &row.fate {
        Fate::Convert(to) => {
            if let Some(change) = sound.and_then(|sound| sound.becomes(encoding)) {
                about = format!("{about} → {change}");
            }
            let new = glib::format_size(row.size);
            (at(Cell::new(name(to)), to), format!("{old} → about {new}"))
        }
        Fate::LeftOut(reason) => (Cell::new(reason.clone()).class("dim-label"), old.into()),
    };
    let old = at(Cell::new(printable(&row.name)), &row.song.path);
    vec![old, Cell::new(about), new, Cell::new(size)]
}
