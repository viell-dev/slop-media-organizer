//! The **Convert Files** window itself.

use std::{
    cell::{Cell as Shared, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    time::Duration,
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::convert::{
    Done, Encoding, Event, Fate, Place, Plan, Program, Recipe, Row, Search, Selection, Sound,
    Target, Work, noun,
};

use super::{
    Opening,
    table::{Cell, Table},
    widgets::Widgets,
};
use crate::ui::{
    appearance::Panel,
    dialog,
    editor::{DELIVERY_INTERVAL, count},
    icons::Icon,
    library::printable,
    session::Hold,
    soon,
};

/// How long the files can take to be read before the window says that they take a while.
const PATIENCE: Duration = Duration::from_millis(200);

/// How long nothing is typed before the window shows what the text comes to.
const PAUSE: Duration = Duration::from_millis(400);

const READING: &str = "Reading the files…";

const NO_PROGRAM: &str = "The app converts files with the program FFmpeg, which was not found. \
                          Install it, or click the gear above to say where it is.";

const NO_FORMAT: &str = "No format makes these files better or smaller without a loss. Turn on \
                         “Show all formats” to convert them anyway.";

pub(in crate::ui) struct ConvertFiles {
    window: glib::WeakRef<gtk::Window>,
    /// Whether it was shown. It may be closed again by now.
    shown: Shared<bool>,
    opening: Opening,
    state: RefCell<State>,
    table: Table,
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
    /// The formats in the list.
    offered: Vec<Target>,
    /// Whether the list of formats is being filled, which is no choice of the user.
    filling: bool,
    /// The folder that the user has chosen for the new files.
    folder: Option<PathBuf>,
    /// What the choices come to, once that is worked out.
    plan: Option<Plan>,
    running: Option<Running>,
}

/// A conversion that is going on.
struct Running {
    /// Stops it.
    stop: Arc<AtomicBool>,
    /// The files, by the rows of the table.
    rows: Vec<Row>,
    /// How much of each is done, from 0 to 1.
    parts: Vec<f64>,
    done: Vec<Done>,
    /// Those that failed, with the reason.
    failed: Vec<(usize, String)>,
    /// Those that lack something, with what that is.
    notes: Vec<(usize, String)>,
    _hold: Hold,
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
        table: Table::new(),
        widgets: Widgets::new(opening.choices.clone()),
        opening,
    });
    this.widgets.set_advanced(false);
    this.widgets.arrange(&content, &this.table);
    window.set_default_widget(Some(&this.widgets.commit));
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
        let widgets = &self.widgets;
        let click = |button: &gtk::Button, run: fn(&Rc<Self>)| {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| run(&this)
            ));
        };
        click(&widgets.settings, Self::open_settings);
        click(&widgets.choose, |this| {
            glib::spawn_future_local(Rc::clone(this).choose_folder());
        });
        click(&widgets.cancel, |this| {
            if let Some(window) = this.window() {
                window.close();
            }
        });
        click(&widgets.commit, Self::commit);
        click(&widgets.mode, |this| {
            this.widgets.set_advanced(!this.widgets.is_advanced());
            this.update();
        });
        widgets.format.connect_selected_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| {
                if !this.state.borrow().filling {
                    this.update();
                }
            }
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
        self.widgets.advanced.connect_changed(
            move || {
                if let Some(this) = chosen.upgrade() {
                    this.update();
                }
            },
            move || {
                let Some(this) = typed.upgrade() else { return };
                let serial = this.begin();
                let this = Rc::downgrade(&this);
                glib::timeout_add_local_once(PAUSE, move || {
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
        self.widgets.commit.set_sensitive(false);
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
        self.widgets.top.set_sensitive(false);
        glib::timeout_add_local_once(
            PATIENCE,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move || {
                    if this.state.borrow().known.is_none() {
                        this.table.fill(Vec::new());
                        this.widgets.say_instead(Some(READING));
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
        widgets.top.set_sensitive(true);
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
        let format = &self.widgets.format;
        let chosen = self.target();
        let mut state = self.state.borrow_mut();
        let Some((selection, search)) = &state.known else {
            return;
        };
        let program = search.program.as_ref();
        let targets = program.map_or_default(|program| program.targets.clone());
        let all = self.widgets.all.is_active();
        let targets = targets.into_iter();
        let targets: Vec<_> = targets
            .filter(|target| all || selection.suits(*target))
            .collect();
        let names: Vec<_> = targets.iter().map(|target| target.title()).collect();
        let kept = targets.iter().position(|target| Some(*target) == chosen);
        state.offered = targets;
        state.filling = true;
        drop(state);
        format.set_model(Some(&gtk::StringList::new(&names)));
        format.set_sensitive(!names.is_empty());
        let kept = kept.and_then(|index| u32::try_from(index).ok());
        format.set_selected(kept.unwrap_or(0));
        self.state.borrow_mut().filling = false;
        self.update();
    }

    fn target(&self) -> Option<Target> {
        let state = self.state.borrow();
        let selected = usize::try_from(self.widgets.format.selected()).ok()?;
        state.offered.get(selected).copied()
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
        let widgets = &self.widgets;
        let target = self.target();
        widgets.about.set_text(target.map_or_default(Target::about));
        let state = self.state.borrow();
        let Some((selection, search)) = &state.known else {
            return;
        };
        let broken = search.broken.iter();
        let broken = broken.map(|one| format!("\n\n{}: {}.", one.path.display(), one.reason));
        let instead = match (selection.trouble(), &search.program, target) {
            (Some(reason), ..) => Some(format!("{reason}.")),
            (_, None, _) => Some(broken.fold(NO_PROGRAM.to_owned(), |all, one| all + &one)),
            (.., None) => Some(NO_FORMAT.to_owned()),
            _ => None,
        };
        let selection = Arc::clone(selection);
        drop(state);
        let Some(target) = target.filter(|_| instead.is_none()) else {
            widgets.warn(&[]);
            self.table.fill(Vec::new());
            widgets.say_instead(instead.as_deref());
            self.show_count(&[]);
            return;
        };
        widgets.advanced.show(target, selection.is_mixed(target));
        let Some(place) = self.place() else {
            widgets.warn(&["Choose the folder for the new files.".to_owned()]);
            return;
        };
        let recipe = if widgets.is_advanced() {
            widgets.advanced.recipe(target)
        } else {
            Ok(Recipe::usual(target))
        };
        let recipe = match recipe {
            Ok(recipe) => recipe,
            Err(reason) => return widgets.warn(&[reason]),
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
        let widgets = &self.widgets;
        widgets.say_instead(None);
        let rows = plan.rows.iter().map(|row| cells(row, plan.recipe.encoding));
        self.table.fill(rows.collect());
        let texts = plan.trouble.iter().chain(&plan.warnings);
        widgets.warn(&texts.cloned().collect::<Vec<_>>());
        widgets.say_what_comes_along(plan.recipe.tags, plan.recipe.pictures);
        self.show_count(&plan.rows);
        widgets.commit.set_sensitive(plan.is_ready());
        self.state.borrow_mut().plan = Some(plan);
    }

    fn show_count(&self, rows: &[Row]) {
        let [one, several] = noun(rows).map(capitalized);
        let label = match rows.iter().filter(|row| row.to().is_some()).count() {
            0 => "Convert".to_owned(),
            converted => format!("Convert {}", count(converted, &one, &several)),
        };
        self.widgets.commit.set_label(&label);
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

    async fn choose_folder(self: Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title("Choose a Folder for the New Files")
            .modal(true)
            .build();
        if let Some(folder) = &self.state.borrow().folder {
            dialog.set_initial_folder(Some(&gio::File::for_path(folder)));
        }
        let window = self.window();
        let folder = dialog.select_folder_future(window.as_ref()).await;
        if let Some(folder) = folder.ok().and_then(|folder| folder.path()) {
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
        let widgets = &self.widgets;
        if widgets.is_advanced() {
            widgets.advanced.remember(plan.recipe.target());
        }
        widgets.top.set_sensitive(false);
        widgets.mode.set_visible(false);
        widgets.commit.set_visible(false);
        widgets.cancel.set_label("Stop");
        widgets.bar.set_visible(true);
        widgets.warn(&[]);
        if let Some(window) = self.window() {
            // This can take long, and the app can go on playing meanwhile.
            window.set_modal(false);
            // Otherwise, a second Enter would stop it.
            gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
        }
        let work = plan.work();
        let stop = Arc::<AtomicBool>::default();
        self.state.borrow_mut().running = Some(Running {
            stop: Arc::clone(&stop),
            parts: plan.rows.iter().map(|_| 0.0).collect(),
            rows: plan.rows,
            done: Vec::new(),
            failed: Vec::new(),
            notes: Vec::new(),
            _hold: Hold::new(self.window().as_ref(), "Files are being converted"),
        });
        glib::spawn_future_local(Rc::clone(self).run(work, program, stop));
    }

    async fn run(self: Rc<Self>, work: Work, program: Program, stop: Arc<AtomicBool>) {
        let (send, events) = mpsc::channel();
        let job = gio::spawn_blocking(move || {
            work.run(&program, &stop, |event| {
                let _ = send.send(event);
            });
        });
        loop {
            match events.try_recv() {
                Ok(event) => self.follow(event),
                Err(TryRecvError::Empty) => {
                    self.show_progress();
                    glib::timeout_future(DELIVERY_INTERVAL).await;
                }
                Err(TryRecvError::Disconnected) => break,
            }
        }
        // No program runs after this.
        let _ = job.await;
        let running = self.state.borrow_mut().running.take();
        if let Some(running) = running {
            self.end(&running);
        }
    }

    /// Take the news about a file.
    fn follow(&self, event: Event) {
        let mut state = self.state.borrow_mut();
        let Some(running) = &mut state.running else {
            return;
        };
        match event {
            Event::Progress(row, part) => {
                // Its tags are still to be written.
                let part = part.min(0.99);
                running.parts[row] = part;
                let cell = Cell::new(format!("{:.0}%", part * 100.0));
                self.table.set_last(row, [cell]);
            }
            Event::Done(row, result) => {
                running.parts[row] = 1.0;
                match result {
                    Ok(done) => {
                        let old = size(&running.rows[row]);
                        let new = glib::format_size(done.size);
                        let cell = Cell::new(format!("✓ {old} → {new}"));
                        self.table.set_last(row, [cell]);
                        if !done.notes.is_empty() {
                            running.notes.push((row, done.notes.join(" ")));
                        }
                        running.done.push(done);
                    }
                    Err(reason) => {
                        let what = Cell::new(capitalized(&reason)).class("error");
                        self.table
                            .set_last(row, [what, Cell::new("Failed").class("error")]);
                        running.failed.push((row, reason));
                    }
                }
            }
        }
    }

    fn show_progress(&self) {
        let state = self.state.borrow();
        let Some(running) = &state.running else {
            return;
        };
        let (mut all, mut done) = (0.0, 0.0);
        for (row, part) in running.rows.iter().zip(&running.parts) {
            if row.to().is_some() {
                let length = row.sound.as_ref().map(|sound| sound.length);
                let length = length.unwrap_or_default().as_secs_f64().max(1.0);
                all += length;
                done += length * part;
            }
        }
        let bar = &self.widgets.bar;
        bar.set_fraction(if all > 0.0 { done / all } else { 0.0 });
        let files = running.rows.iter().filter(|row| row.to().is_some()).count();
        let finished = running.done.len() + running.failed.len();
        let [one, several] = noun(&running.rows);
        let about = format!("{finished} of {} are done", count(files, one, several));
        if bar.tooltip_text().as_deref() != Some(&*about) {
            bar.set_tooltip_text(Some(&about));
            bar.update_property(&[Property::Label(&about)]);
        }
    }

    /// Stop what runs now, if anything does. The window stays until it has ended.
    fn stop(&self) -> bool {
        let state = self.state.borrow();
        state.reading.store(true, Ordering::Relaxed);
        if let Some(running) = &state.running {
            running.stop.store(true, Ordering::Relaxed);
            self.widgets.cancel.set_sensitive(false);
        }
        state.running.is_some()
    }

    /// Show what came of it. The window stays, as this can have taken long.
    fn end(&self, running: &Running) {
        let widgets = &self.widgets;
        let Running {
            rows,
            parts,
            done,
            failed,
            notes,
            ..
        } = running;
        let planned = rows.iter().zip(parts).enumerate();
        let planned = planned.filter(|(_, (row, _))| row.to().is_some());
        let mut left = 0;
        for (index, (_, part)) in planned {
            if *part < 1.0 {
                left += 1;
                self.table.set_last(index, [Cell::new("Stopped")]);
            }
        }
        let [one, several] = noun(rows);
        let files = count(done.len(), one, several);
        let verb = if done.len() == 1 { "was" } else { "were" };
        let mut text = format!("{files} {verb} converted.");
        if left > 0 {
            text = format!("Stopped. {text}");
        }
        widgets.note.set_text(&text);
        let name = |row: usize| printable(&rows[row].name);
        let failures = failed.iter();
        let failures = failures.map(|(row, reason)| format!("{}: {reason}.", name(*row)));
        let failures: Vec<_> = failures.collect();
        let title = count(failed.len(), one, several) + " could not be converted";
        widgets.say(&title, "error", &failures);
        let notes = notes.iter();
        let notes = notes.map(|(row, notes)| format!("{}: {notes}", name(*row)));
        let notes: Vec<_> = notes.collect();
        let title = count(notes.len(), "file lacks", "files lack") + " something of the original";
        widgets.say(&title, "warning", &notes);
        widgets.bar.set_visible(false);
        widgets.cancel.set_label("Close");
        widgets.cancel.set_sensitive(true);
        widgets.cancel.grab_focus();
        if !done.is_empty() {
            (self.opening.made)(Done::copies(done));
        }
    }
}

/// The name of a file as it is shown.
fn name(path: &Path) -> String {
    printable(&path.file_name().unwrap_or_default().to_string_lossy())
}

/// How large a file is now.
fn size(row: &Row) -> glib::GString {
    let sound = row.sound.as_ref().map(|sound| sound.size);
    let stamp = row.song.entry.stamp.map(|stamp| stamp.size);
    glib::format_size(sound.or(stamp).unwrap_or(0))
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// What the table says about a file before it is converted.
fn cells(row: &Row, encoding: Encoding) -> [Cell; 4] {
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
    [old, Cell::new(about), new, Cell::new(size)]
}
