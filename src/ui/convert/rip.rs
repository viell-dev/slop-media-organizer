//! The **Rip Songs** window, which makes files of the songs on a music CD.

mod tags;
mod widgets;

use std::{
    cell::{Cell as Shared, OnceCell, RefCell},
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    cd::{Outcome, Progress},
    convert::{
        Disc, Done, Event, Fate, Naming, Place, Plan, Ripping, Row, Search, Selection, Target,
    },
    folder::clock,
    tags::{Custom, Field, SEPARATOR},
    tr, tr_count, tr_in,
};

use self::{tags::Tags, widgets::Widgets};
use super::{
    PAUSE, RipOpening, capitalized, choose_folder,
    common::Common,
    no_program, places,
    running::{News, Running, run},
    table::{Cell, Table},
};
use crate::ui::{
    appearance::Panel, dialog, icons::Icon, key_file, library::printable, rename::Templates, soon,
};

/// Which places with uncertain sound are named, if there are many.
const MOST_PLACES: usize = 5;

/// The part of the file with the choices of the last time.
const GROUP: &str = "Rip Songs";
/// The folder that is not the one for new files.
const FOLDER: &str = "folder";
const IN_LIBRARY: &str = "in-library-folder";
/// The library folder whose folder for new files it was.
const LIBRARY: &str = "library-folder";
const NAMES: &str = "names";
const FORMAT: &str = "format";
const AGAIN: &str = "until-two-are-the-same";
const TREBLE: &str = "treble-down";

pub(in crate::ui) struct RipSongs {
    window: glib::WeakRef<gtk::Window>,
    opening: RipOpening,
    /// The disc with the tags of its songs, once it was looked at.
    disc: OnceCell<(Arc<Disc>, Tags)>,
    state: RefCell<State>,
    /// Whether the entries get their texts from the tags, which is no input of the user.
    filling: Shared<bool>,
    /// Whether the entries have texts that the songs do not have yet.
    typed: Shared<bool>,
    /// The album and the artist of the songs when the entries last had the same.
    known: RefCell<Option<Texts>>,
    table: Table,
    common: Common,
    widgets: Widgets,
}

/// The album and the artist, unless the songs have several.
type Texts = [Option<String>; 2];

struct State {
    /// Counts what is worked out in the background, so that only the last result is taken.
    serial: u64,
    /// Counts the searches for a program in the same way.
    searches: u64,
    search: Option<Search>,
    /// Why there is no disc.
    trouble: Option<String>,
    templates: Templates,
    /// The folder that is offered besides those for new files, unless there is none yet.
    folder: Option<PathBuf>,
    /// The format of the last time.
    format: Option<Target>,
    plan: Option<Plan>,
    running: Option<Running>,
}

/// Open the window on songs of a CD. `closed` runs once it has closed.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    opening: RipOpening,
    closed: impl FnOnce() + 'static,
) -> gtk::Window {
    let (window, content) = dialog::titled(parent, Icon::Disc, tr!("Rip Songs"), 960);
    // Enough for the advanced view, as some systems do not let a window grow later.
    dialog::set_height(&window, 720);
    dialog::set_panel(&window, Panel::Files);
    let state = remembered(&opening);
    let libraries = opening.libraries.iter().map(|(_, name)| &**name);
    let widgets = Widgets::new(&libraries.collect::<Vec<_>>());
    let this = Rc::new(RipSongs {
        window: window.downgrade(),
        disc: OnceCell::new(),
        state: RefCell::new(state),
        filling: Shared::new(false),
        typed: Shared::new(false),
        known: RefCell::default(),
        table: Table::new(
            tr!("Songs to rip"),
            &[
                (Field::TrackNumber.display_name(), None, false),
                (Field::Title.display_name(), Some(14), true),
                (tr!("Length"), None, false),
                (tr_in!("column", "New file"), Some(28), true),
                (
                    tr_in!(
                        // Translators: How ripping a song goes, or how it went.
                        "column", "State"
                    ),
                    Some(28),
                    false,
                ),
            ],
        ),
        common: Common::new(opening.choices.clone()),
        widgets,
        opening,
    });
    let grid = this.widgets.grid(&this.common);
    this.common.arrange(&content, &grid, &this.table);
    window.set_default_widget(Some(&this.common.commit));
    this.show_choices();
    this.connect();
    this.connect_texts();
    this.begin();
    this.common.commit.set_label(tr!("Rip"));
    this.common.say_instead(Some(reading_disc()));
    this.common.top.set_sensitive(false);
    this.find_program();
    this.look_at_disc();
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
    window.present();
    window
}

/// The choices of the last time. At first, songs go to folders for their albums, and what is
/// offered instead of the folder for new files is the first library folder.
fn remembered(opening: &RipOpening) -> State {
    let mut templates = Templates::load(opening.templates.clone());
    let file = key_file::read(&opening.choices);
    let text = |key| file.string(GROUP, key).ok().map(String::from);
    let names = text(NAMES);
    let place = templates.all().position(|template| match &names {
        Some(name) => template.name == *name,
        None => !template.folders.is_empty(),
    });
    templates.choose(place.unwrap_or(0));
    let format = text(FORMAT);
    let mut formats = Target::ALL.into_iter();
    State {
        serial: 0,
        searches: 0,
        search: None,
        trouble: None,
        templates,
        folder: text(FOLDER)
            .map(PathBuf::from)
            .or_else(|| Some(opening.libraries.first()?.0.clone()))
            .or_else(|| glib::user_special_dir(glib::UserDirectory::Music)),
        format: formats.find(|target| Some(target.title()) == format.as_deref()),
        plan: None,
        running: None,
    }
}

impl RipSongs {
    fn window(&self) -> Option<gtk::Window> {
        self.window.upgrade()
    }

    /// Whether the song with this number is to be ripped.
    fn takes(&self, number: u8) -> bool {
        let songs = self.opening.songs.as_ref();
        songs.is_none_or(|songs| songs.contains(&number))
    }

    /// Show the choices of the last time.
    fn show_choices(&self) {
        let state = self.state.borrow();
        let names: Vec<_> = state.templates.titles().collect();
        let names = gtk::StringList::new(&names);
        self.widgets.names.set_model(Some(&names));
        let chosen = u32::try_from(state.templates.index()).unwrap_or(0);
        self.widgets.names.set_selected(chosen);
        let file = key_file::read(&self.opening.choices);
        self.show_places(&file, state.folder.as_deref());
        let again = file.boolean(GROUP, AGAIN).unwrap_or(true);
        self.widgets.again.set_active(again);
        let treble = file.boolean(GROUP, TREBLE).unwrap_or(true);
        self.widgets.treble.set_active(treble);
    }

    fn show_places(&self, file: &glib::KeyFile, folder: Option<&Path>) {
        let Widgets {
            places, libraries, ..
        } = &self.widgets;
        if let Some(folder) = folder {
            places.show_folder(folder);
        }
        let known = &self.opening.libraries;
        let in_library = file.boolean(GROUP, IN_LIBRARY).ok();
        // Versions without the choice only stored a folder. That was the first library folder
        // unless the user chose another one.
        let key = if in_library.is_some() {
            LIBRARY
        } else {
            FOLDER
        };
        let last = file.string(GROUP, key).ok();
        let is_first = last.is_none();
        let last = last.and_then(|last| {
            let mut known = known.iter();
            known.position(|(folder, _)| folder == Path::new(&*last))
        });
        let in_library = in_library.unwrap_or(is_first || last.is_some());
        libraries.set_selected(last.and_then(|last| u32::try_from(last).ok()).unwrap_or(0));
        let none = known
            .is_empty()
            .then_some(tr!("There is no library folder yet"));
        places.offer_incoming(none);
        let in_library = in_library && none.is_none();
        places.incoming.set_active(in_library);
        places.elsewhere.set_active(!in_library);
    }

    /// The library folder whose folder for new files the songs go to, if that is chosen.
    fn library(&self) -> Option<&Path> {
        let Widgets {
            places, libraries, ..
        } = &self.widgets;
        let chosen = usize::try_from(libraries.selected()).ok();
        let chosen = chosen.filter(|_| places.incoming.is_active())?;
        let (folder, _) = self.opening.libraries.get(chosen)?;
        Some(folder)
    }

    /// The folder around those of the template.
    fn folder(&self) -> PathBuf {
        let folder = self.library().map(Path::to_owned);
        let folder = folder.or_else(|| self.state.borrow().folder.clone());
        folder.unwrap_or_default()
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
        click(&widgets.look_up, Self::look_up);
        click(&widgets.places.choose, |this| {
            glib::spawn_future_local(Rc::clone(this).ask_for_folder());
        });
        common.formats.connect_chosen(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move || this.update()
        ));
        let options = &widgets.places;
        places::connect_chosen(
            &[&options.incoming, &options.elsewhere],
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move || this.update()
            ),
        );
        widgets.libraries.connect_selected_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| places::take(&this.widgets.places.incoming, || this.update())
        ));
        widgets.names.connect_selected_notify(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |names| {
                let chosen = usize::try_from(names.selected()).unwrap_or(usize::MAX);
                this.state.borrow_mut().templates.choose(chosen);
                this.update();
            }
        ));
    }

    /// Follow what is typed, a moment later.
    fn connect_texts(self: &Rc<Self>) {
        let [chosen, options] = [(); 2].map(|()| Rc::downgrade(self));
        let update = move || {
            if let Some(this) = chosen.upgrade() {
                this.update();
            }
        };
        let later = move || {
            if let Some(this) = options.upgrade() {
                this.update_later();
            }
        };
        self.common.advanced.connect_changed(update, later);
        for entry in [&self.widgets.album, &self.widgets.artist] {
            entry.connect_changed(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| {
                    if !this.filling.get() {
                        this.typed.set(true);
                        this.update_later();
                    }
                }
            ));
            entry.connect_activate(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| this.look_up()
            ));
        }
    }

    /// Show what the choices come to once nothing is typed for a moment.
    fn update_later(self: &Rc<Self>) {
        let serial = self.begin();
        let this = Rc::downgrade(self);
        glib::timeout_add_local_once(PAUSE, move || {
            if let Some(this) = this.upgrade()
                && this.is_last(serial)
            {
                this.update();
            }
        });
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

    /// Look for the program that makes the files, as the settings are now.
    fn find_program(self: &Rc<Self>) {
        self.begin();
        let search = {
            let mut state = self.state.borrow_mut();
            state.search = None;
            state.searches += 1;
            state.searches
        };
        let settings = (self.opening.settings)();
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let found = gio::spawn_blocking(move || {
                Search::new(settings.program.as_deref(), &settings.programs)
            });
            let found = found.await.expect("looking for a program does not panic");
            let this = this.upgrade();
            let Some(this) = this.filter(|this| this.state.borrow().searches == search) else {
                return;
            };
            let targets = found.program.as_ref();
            let targets = targets.map_or_default(|program| program.targets.clone());
            this.state.borrow_mut().search = Some(found);
            this.common.formats.offer(targets, None);
            let format = this.state.borrow_mut().format.take();
            if let Some(format) = format {
                this.common.formats.choose(format);
            }
            this.update();
        });
    }

    fn look_at_disc(self: &Rc<Self>) {
        let custom = tags::definitions(&(self.opening.settings)().files.custom);
        let look = Arc::clone(&self.opening.disc);
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let disc = gio::spawn_blocking(move || {
                let disc = look()?;
                let songs = tags::read(&disc, &custom);
                Ok::<_, String>((Arc::new(disc), songs, custom))
            });
            let disc = disc.await.expect("looking at a disc does not panic");
            let Some(this) = this.upgrade() else { return };
            match disc {
                Ok((disc, songs, custom)) => {
                    let tags = Tags::new(&disc, songs, custom, (this.opening.tags)());
                    tags.set_status(&this.common.note);
                    let changed = Rc::downgrade(&this);
                    tags.connect_changed(move || {
                        if let Some(this) = changed.upgrade() {
                            this.show_texts();
                            this.update();
                        }
                    });
                    let is_raised = disc
                        .songs()
                        .any(|song| song.emphasis && this.takes(song.number));
                    this.widgets.treble.set_visible(is_raised);
                    let _ = this.disc.set((disc, tags));
                    this.common.top.set_sensitive(true);
                    this.show_texts();
                }
                Err(reason) => {
                    let trouble = tr!("The CD cannot be read: {reason}.", reason);
                    this.state.borrow_mut().trouble = Some(trouble);
                }
            }
            this.update();
        });
    }

    /// Show the album and the artist that the songs have now, if something else than the entries has
    /// changed them.
    fn show_texts(&self) {
        let Some((_, tags)) = self.disc.get().filter(|_| !self.typed.get()) else {
            return;
        };
        let texts = tags.texts();
        if self.known.borrow().as_ref() == Some(&texts) {
            return;
        }
        self.filling.set(true);
        for (entry, text) in [&self.widgets.album, &self.widgets.artist]
            .into_iter()
            .zip(&texts)
        {
            let several = tr_in!(
                // Translators: An entry shows this if the songs have different albums or artists.
                "different values",
                "Several"
            );
            entry.set_placeholder_text(text.is_none().then_some(several));
            entry.set_text(text.as_deref().unwrap_or_default());
        }
        self.filling.set(false);
        self.known.replace(Some(texts));
    }

    /// Give the songs what was typed.
    fn take_texts(&self) {
        let Some((_, tags)) = self.disc.get().filter(|_| self.typed.replace(false)) else {
            return;
        };
        // There is a space at the end while more is typed.
        let [album, artist] =
            [&self.widgets.album, &self.widgets.artist].map(|entry| entry.text().trim().to_owned());
        let [old_album, old_artist] = tags.texts().map(Option::unwrap_or_default);
        if old_album != album {
            tags.set_album(&album);
        }
        if old_artist != artist {
            tags.set_artist(&artist);
        }
        self.known.replace(Some(tags.texts()));
    }

    fn look_up(self: &Rc<Self>) {
        self.take_texts();
        if let Some((window, (_, tags))) = self.window().zip(self.disc.get()) {
            tags.look_up(&window);
        }
    }

    /// Work out what the choices come to, and show that.
    fn update(self: &Rc<Self>) {
        self.take_texts();
        let serial = self.begin();
        let common = &self.common;
        let state = self.state.borrow();
        if state.running.is_some() {
            return;
        }
        let target = common.formats.chosen();
        let instead = match (&state.trouble, &state.search, self.disc.get()) {
            (Some(trouble), ..) => Some(trouble.clone()),
            (_, Some(search), _) if search.program.is_none() => Some(no_program(search)),
            (.., None) | (_, None, _) => Some(reading_disc().to_owned()),
            (.., Some((disc, _))) => {
                let mut songs = disc.songs();
                let is_there = songs.any(|song| self.takes(song.number));
                let none = tr!("The CD in the drive now does not have these songs.");
                (!is_there).then(|| none.to_owned())
            }
        };
        common.say_instead(instead.as_deref());
        let ready = target.zip(self.disc.get()).filter(|_| instead.is_none());
        let Some((target, (disc, tags))) = ready else {
            common.warn(&[]);
            self.table.fill(Vec::new());
            return;
        };
        common.advanced.show(target, false);
        let folder = self.folder();
        let incoming = self.library().is_some();
        let recipe = match common.recipe(target) {
            Ok(recipe) => recipe,
            Err(reason) => return common.warn(&[reason]),
        };
        let template = state.templates.chosen().clone();
        drop(state);
        let mut texts = tags.chosen().texts;
        let numbers = match &self.opening.songs {
            Some(songs) => songs.clone(),
            None => disc.songs().map(|song| song.number).collect(),
        };
        let songs = numbers.into_iter();
        let songs: Vec<_> = songs
            .map(|number| (number, texts.remove(&number).unwrap_or_default()))
            .collect();
        let settings = (self.opening.settings)().files;
        let disc = Arc::clone(disc);
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let plan = gio::spawn_blocking(move || {
                let naming = Naming {
                    template: &template,
                    recipe: &recipe,
                    folder: &folder,
                    incoming,
                };
                let selection = Selection::of_disc(&disc, &songs, naming, settings);
                let place = Place::Folder(folder);
                selection.plan(recipe, &place)
            });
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
        let folder = self.folder();
        let rows = plan.rows.iter().map(|row| cells(row, &folder));
        self.table.fill(rows.collect());
        let texts = plan.trouble.iter().chain(&plan.warnings);
        common.warn(&texts.cloned().collect::<Vec<_>>());
        let label = match plan.rows.iter().filter(|row| row.to().is_some()).count() {
            0 => tr!("Rip").to_owned(),
            songs => tr_count!("Rip {songs} Song", "Rip {songs} Songs", songs),
        };
        common.commit.set_label(&label);
        common.commit.set_sensitive(plan.is_ready());
        self.state.borrow_mut().plan = Some(plan);
    }

    fn open_settings(self: &Rc<Self>) {
        let Some(window) = self.window() else { return };
        let this = Rc::downgrade(self);
        let changed = move || {
            if let Some(this) = this.upgrade() {
                this.find_program();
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
        let places = &self.widgets.places;
        places.show_folder(&folder);
        self.state.borrow_mut().folder = Some(folder);
        places::take(&places.elsewhere, || self.update());
    }

    /// Keep the choices for the next time.
    fn remember(&self, target: Target) {
        let state = self.state.borrow();
        let stored = key_file::change(&self.opening.choices, |file| {
            let library = self.library();
            file.set_boolean(GROUP, IN_LIBRARY, library.is_some());
            let (key, folder) = match library {
                Some(library) => (LIBRARY, Some(library)),
                None => (FOLDER, state.folder.as_deref()),
            };
            // The other ways to write a path would not lead back to it.
            if let Some(folder) = folder.and_then(Path::to_str) {
                file.set_string(GROUP, key, folder);
            }
            file.set_string(GROUP, NAMES, &state.templates.chosen().name);
            file.set_string(GROUP, FORMAT, target.title());
            file.set_boolean(GROUP, AGAIN, self.widgets.again.is_active());
            file.set_boolean(GROUP, TREBLE, self.widgets.treble.is_active());
        });
        if let Err(error) = stored {
            eprintln!("Could not save the choices for ripping: {error}");
        }
    }

    fn commit(self: &Rc<Self>) {
        let (plan, program) = {
            let mut state = self.state.borrow_mut();
            let search = state.search.as_ref();
            let program = search.and_then(|search| search.program.clone());
            let Some((plan, program)) = state.plan.take().zip(program) else {
                return;
            };
            (plan, program)
        };
        let Some((disc, tags)) = self.disc.get() else {
            return;
        };
        let target = plan.recipe.target();
        self.remember(target);
        let window = self.window();
        self.common.start(window.as_ref(), target);
        let work = plan.rip(Ripping {
            disc: Arc::clone(disc),
            again: self.widgets.again.is_active(),
            raw: !self.widgets.treble.is_active(),
            pictures: tags.chosen().pictures,
        });
        let running = Running::new(plan, window.as_ref(), tr!("Songs are being ripped"));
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

    /// Take the news about a song, or show how far all of them are.
    fn follow(&self, event: Option<Event>) {
        let mut state = self.state.borrow_mut();
        let Some(running) = &mut state.running else {
            return;
        };
        let Some(event) = event else {
            return running.show_in(&self.common.bar);
        };
        running.take(event, |index, _, news| {
            let cell = match news {
                News::Part(progress) => Cell::new(so_far(progress)),
                News::Failed(reason) => Cell::new(capitalized(reason)).class("error"),
                News::Done(done) => match done.reading.as_ref().map(told) {
                    Some((text, true)) => Cell::new(format!("✓ {text}")),
                    Some((text, false)) => Cell::new(format!("⚠ {text}")).class("warning"),
                    None => Cell::new("✓"),
                },
            };
            self.table.set_last(index, [cell]);
        });
    }

    /// Stop what runs now, if anything does. The window stays until it has ended.
    fn stop(&self) -> bool {
        let state = self.state.borrow();
        if let Some(running) = &state.running {
            running.stop();
            self.common.cancel.set_sensitive(false);
        }
        state.running.is_some()
    }

    /// Show what came of it. The window stays, as this can have taken long.
    fn end(&self, running: &Running) {
        for row in running.left() {
            self.table.set_last(row, [Cell::new(tr!("Stopped"))]);
        }
        running.sum_up(&self.common);
        let doubtful = running.done.iter().filter_map(|done| {
            let (text, _) = done.reading.as_ref().map(told).filter(|(_, good)| !good)?;
            let name = done.to.file_name().unwrap_or_default().to_string_lossy();
            Some(format!("{}: {text}.", printable(&name)))
        });
        let doubtful: Vec<_> = doubtful.collect();
        let title = tr_count!(
            "{songs} song has places where the sound is uncertain or missing",
            "{songs} songs have places where the sound is uncertain or missing",
            songs = doubtful.len()
        );
        self.common.say(&title, "warning", &doubtful);
        self.common.end();
        if !running.done.is_empty() {
            (self.opening.made)(Done::copies(&running.done));
        }
    }
}

fn reading_disc() -> &'static str {
    tr!("Reading the CD…")
}

/// What the table says about a song before it is ripped.
fn cells(row: &Row, folder: &Path) -> Vec<Cell> {
    let number = row.track.map_or_default(|number| number.to_string());
    let custom = Custom::default();
    let title = row.song.entry.values(Field::Title, &custom);
    let length = row
        .sound
        .as_ref()
        .map_or_default(|sound| clock(sound.length.as_secs()));
    let new = match &row.fate {
        Fate::Convert(to) => {
            let short = to.strip_prefix(folder).unwrap_or(to);
            let [short, whole] = [short, to].map(|path| printable(&path.to_string_lossy()));
            Cell::new(short).tip(whole).path()
        }
        Fate::LeftOut(reason) => Cell::new(reason.clone()).class("dim-label"),
    };
    vec![
        Cell::new(number),
        Cell::new(printable(&title.join(SEPARATOR))),
        Cell::new(length),
        new,
        Cell::default(),
    ]
}

/// How far a song is. That stands still for minutes where the CD is scratched, so what is done there is
/// counted.
fn so_far(progress: Progress) -> String {
    let part = format!("{:.0}%", progress.part * 100.0);
    match progress.again {
        Some(reading) => tr!(
            // Translators: {part} is how much of a song is done, as in “50%”. {reading} counts how
            // often its sound was read there.
            "{part} (reading {reading})",
            part,
            reading
        ),
        None => part,
    }
}

/// How reading a song went, and whether all of its sound is certain.
fn told(reading: &Outcome) -> (String, bool) {
    let readings = reading.readings;
    let mut texts = Vec::new();
    if !reading.doubtful.is_empty() {
        let places = places(&reading.doubtful);
        texts.push(if reading.again {
            tr_count!(
                // Translators: {places} are times in the song, as in “1:07 and 2:15–2:20”.
                "No two of {readings} reading agree at {places}",
                "No two of {readings} readings agree at {places}",
                readings,
                places
            )
        } else {
            tr_count!(
                // Translators: {places} are times in the song, as in “1:07 and 2:15–2:20”.
                "Not certain after {readings} reading at {places}",
                "Not certain after {readings} readings at {places}",
                readings,
                places
            )
        });
    }
    if !reading.lost.is_empty() {
        let places = places(&reading.lost);
        texts.push(tr!(
            // Translators: {places} are times in the song, as in “1:07 and 2:15–2:20”.
            "Silent at {places}, as the CD could not be read there",
            places
        ));
    }
    let is_certain = texts.is_empty();
    if is_certain {
        texts.push(match readings {
            0 | 1 => tr_in!(
                // Translators: What was done with a song: the drive has read its sound once.
                "result",
                "Read once"
            )
            .to_owned(),
            _ if !reading.again => tr_count!(
                "Repaired with {readings} reading",
                "Repaired with {readings} readings",
                readings
            ),
            2 => tr!("Two readings are the same").to_owned(),
            _ => tr_count!(
                "The same after {readings} reading",
                "The same after {readings} readings",
                readings
            ),
        });
    }
    (texts.join(". "), is_certain)
}

/// Say where these places of a song are.
fn places(places: &[Range<Duration>]) -> String {
    let place = |place: &Range<Duration>| {
        let [from, to] = [place.start, place.end].map(|time| time.as_secs());
        if to > from + 1 {
            format!("{}–{}", clock(from), clock(to))
        } else {
            clock(from)
        }
    };
    let mut texts: Vec<_> = places.iter().map(place).collect();
    texts.dedup();
    let more = texts.len().saturating_sub(MOST_PLACES);
    if more > 0 {
        texts.truncate(MOST_PLACES);
        return tr_count!(
            // Translators: {places} are times in a song, as in “0:03, 1:07, 2:15”.
            "{places} and {more} more place",
            "{places} and {more} more places",
            more,
            places = texts.join(", ")
        );
    }
    let last = texts.pop().unwrap_or_default();
    if texts.is_empty() {
        last
    } else {
        tr!(
            // Translators: {places} are times in a song, and so is {last}: “0:03, 1:07 and 2:15”.
            "{places} and {last}",
            places = texts.join(", "),
            last
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(from: u64, to: u64) -> Range<Duration> {
        Duration::from_millis(from)..Duration::from_millis(to)
    }

    #[test]
    fn places_have_their_ends_only_if_they_are_long() {
        let short = at(67_000, 67_013);
        assert_eq!(places(std::slice::from_ref(&short)), "1:07");
        // Both are in the same second.
        let next = at(67_900, 68_100);
        assert_eq!(
            places(&[short.clone(), next, at(70_000, 95_000)]),
            "1:07 and 1:10–1:35"
        );
        let many: Vec<_> = (0..7)
            .map(|place| at(place * 3000, place * 3000 + 13))
            .collect();
        assert_eq!(
            places(&many),
            "0:00, 0:03, 0:06, 0:09, 0:12 and 2 more places"
        );
    }

    #[test]
    fn readings_are_counted_at_a_scratch() {
        assert_eq!(so_far(Progress::from(0.45)), "45%");
        let part = Progress {
            part: 0.5,
            again: Some(7),
        };
        assert_eq!(so_far(part), "50% (reading 7)");
    }

    #[test]
    fn silence_is_told_from_doubt() {
        let mut reading = Outcome {
            readings: 5,
            again: true,
            ..Outcome::default()
        };
        assert_eq!(told(&reading), ("The same after 5 readings".into(), true));
        reading.lost = vec![at(60_000, 61_000)];
        let silent = "Silent at 1:00, as the CD could not be read there";
        assert_eq!(told(&reading), (silent.into(), false));
        reading.doubtful = vec![at(3000, 3013)];
        let doubt = "No two of 5 readings agree at 0:03";
        assert_eq!(told(&reading), (format!("{doubt}. {silent}"), false));
    }

    #[test]
    fn a_repair_is_told_from_readings_that_agree() {
        let mut reading = Outcome {
            readings: 1,
            ..Outcome::default()
        };
        assert_eq!(told(&reading), ("Read once".into(), true));
        reading.readings = 3;
        assert_eq!(told(&reading), ("Repaired with 3 readings".into(), true));
        reading.doubtful = vec![at(3000, 3013)];
        let doubt = "Not certain after 3 readings at 0:03";
        assert_eq!(told(&reading), (doubt.into(), false));
    }
}
