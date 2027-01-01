//! The Subtrack Editor, which divides a recording into songs.

mod removal;
mod strip;
mod table;

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::{
    delete::Away,
    folder::{Effects, Opened, printable_string},
    grid::{self, CellId, Grid, RecordId, Select, Source as _},
    library::{Edited, Entry, Files, Left, Saver, Song, save_new_list},
    subtracks::{
        self, Beside, ChapterKind, Draft, Found, InTags, Known, MOST, NewList, Places, Position,
        Sheet, Source, place_text, read_place,
    },
    tags::{self, Custom, Field, Kept, Metadata, SEPARATOR, Version, is_on_cd},
    tr, tr_count, tr_in,
};

use self::{
    strip::{Shown, Strip, Touch},
    table::Table,
};
use super::{
    Library,
    window::{divider, labelled},
};
use crate::ui::{
    appearance::Panel,
    canvas::{BUTTONS, Canvas},
    dialog,
    editor::{Versions, saving::copying},
    icons::Icon,
    session::Hold,
    show_hand, soon,
    toolbar::Toolbar,
};

/// How often the place that is heard is looked up.
const TICK: Duration = Duration::from_millis(50);
/// How many characters of values that are lost the line at the bottom has room for. It only counts
/// more.
const NAMED: usize = 80;

/// The window for one recording.
pub(super) struct SubtrackEditor {
    library: Weak<Library>,
    pub(super) window: glib::WeakRef<gtk::Window>,
    /// The whole file.
    file: Song,
    custom: Custom,
    /// Everything that waits for the file to be read or saved: how it is divided, and where to save
    /// that.
    parts: [gtk::Box; 2],
    /// Closes the window, or stops a save.
    cancel: gtk::Button,
    pub(super) strip: Strip,
    pub(super) canvas: Canvas,
    pub(super) message: gtk::Label,
    /// The last reason why something could not be done.
    refused: Cell<&'static str>,
    /// Whether that was about what was typed last.
    rejected: Cell<bool>,
    pause: gtk::Button,
    /// Where to save the list: in the tags, and beside the file.
    pub(super) places: [gtk::CheckButton; 2],
    pub(super) note: gtk::Label,
    actions: gio::SimpleActionGroup,
    pub(super) save: gio::SimpleAction,
    state: RefCell<State>,
    /// Whether the button to pause has that to go on instead.
    paused: Cell<bool>,
    /// Whether the window may close without a question.
    done: Cell<bool>,
}

#[derive(Default)]
struct State {
    read: Option<Read>,
    /// The versions that the file had since it was read.
    versions: Vec<Version>,
    /// While it is saved. The save stops once this is set.
    saving: Option<Arc<AtomicBool>>,
    /// While a sign-out would lose something.
    unsaved: Option<Hold>,
    closed: Option<Box<dyn FnOnce(Versions)>>,
}

/// What is known of the file, and what the user has made of its songs.
struct Read {
    draft: Draft,
    /// The file, the sheet beside it and what the library has for it, which tell what a save does.
    file: (Metadata, Option<Beside>),
    kept: Kept,
    /// Every list that it has.
    known: Known,
    /// Whether these are not the same, so that a save has something to do without a change.
    differ: bool,
    /// Where the window has started to save it.
    offered: Places,
    possible: [Result<(), &'static str>; 2],
    /// What a list in its tags is.
    in_tags: Option<InTags>,
    /// The artist of the whole file.
    artist: String,
    /// The name of the sheet beside it, and what becomes of that if it is not to be there any more.
    sheet: String,
    away: Away,
}

impl Library {
    /// The recording that is selected, if all rows that are belong to one.
    fn selected_recording(&self) -> Option<Song> {
        self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let first = files.song(grid.cursor_record()?);
            let file = first.entry.id.file();
            let has_others = grid.selects(|record| files.entry(record).id.file() != file);
            let selected = grid.selected_count() > 0 && !has_others;
            let divides = first.entry.content.info().is_some() && !is_on_cd(&first.path());
            (selected && divides).then(|| Song {
                entry: first.entry.file(),
                folder: first.folder,
            })
        })
    }

    pub(super) fn selects_recording(&self) -> bool {
        self.selected_recording().is_some()
    }

    pub(super) fn edit_subtracks(self: &Rc<Self>) {
        self.open_subtracks();
    }

    /// Open the Subtrack Editor on the file that is selected, or that has the selected songs.
    pub(super) fn open_subtracks(self: &Rc<Self>) -> Option<Rc<SubtrackEditor>> {
        let window = self.window.upgrade()?;
        let file = self.selected_recording()?;
        let opened = (Rc::clone(&file.entry), file.path());
        let selection = self.opening_on(vec![(opened, Opened::default())])?;
        let closed = self.when_closed(selection);
        let editor = SubtrackEditor::open(self, window.upcast_ref(), file, closed);
        self.opened(&editor.window.upgrade()?);
        Some(editor)
    }
}

impl SubtrackEditor {
    fn open(
        library: &Rc<Library>,
        parent: &gtk::Window,
        file: Song,
        closed: impl FnOnce(Versions) + 'static,
    ) -> Rc<Self> {
        let path = file.path();
        let name = path.file_name().unwrap_or_default().display();
        let title = tr!("Edit Subtracks of {name}", name);
        let window = dialog::headed(parent, Icon::Split, &title, 1150);
        dialog::set_panel(&window, Panel::Files);
        dialog::set_height(&window, 560);
        let canvas = Canvas::new(Grid::new(Box::<Table>::default()));
        let label = |classes: &[&str]| {
            gtk::Label::builder()
                .xalign(0.0)
                .css_classes(classes)
                .build()
        };
        let message = label(&[]);
        dialog::shorten(&message);
        canvas.cells().set_status(&message);
        let check = gtk::CheckButton::with_mnemonic;
        let editor = Rc::new(Self {
            library: Rc::downgrade(library),
            window: window.downgrade(),
            file,
            custom: library.custom_tags.current(),
            parts: [
                gtk::Box::new(gtk::Orientation::Vertical, 8),
                gtk::Box::new(gtk::Orientation::Horizontal, 12),
            ],
            cancel: gtk::Button::with_mnemonic(tr!("_Cancel")),
            strip: Strip::new(),
            canvas,
            message,
            refused: Cell::default(),
            rejected: Cell::default(),
            pause: gtk::Button::builder()
                .action_name("subtracks.pause")
                .focus_on_click(false)
                .build(),
            places: [
                check(tr!("_Tags of the audio file")),
                check(tr!("CUE _file beside it")),
            ],
            note: label(&["dim-label"]),
            actions: gio::SimpleActionGroup::new(),
            save: gio::SimpleAction::new("save", None),
            state: RefCell::new(State {
                closed: Some(Box::new(closed)),
                ..State::default()
            }),
            paused: Cell::default(),
            done: Cell::default(),
        });
        editor.build(&window);
        editor.connect(&window);
        window.present();
        // Windows only puts a message in the middle of a window that has its size, which it gets with
        // the first frame.
        let reader = Rc::clone(&editor);
        window.add_tick_callback(move |_, _| {
            let kept = reader.file.entry.kept.clone();
            glib::spawn_future_local(Rc::clone(&reader).read(kept));
            glib::ControlFlow::Break
        });
        editor
    }

    fn build(self: &Rc<Self>, window: &gtk::Window) {
        self.add_actions(window);
        let toolbar = Toolbar::new(tr!("Subtracks"));
        let button = |icon, label, name: &str, tooltip| {
            labelled(icon, label, &format!("subtracks.{name}"), tooltip)
        };
        let play = tr!("Play the file from the start of the selected subtrack");
        toolbar.append(&button(Icon::Play, tr!("Play from Here"), "play", play));
        self.show_paused(false);
        show_hand(&self.pause);
        toolbar.append(&self.pause);
        toolbar.append(&divider());
        toolbar.append(&button(
            Icon::Split,
            tr!("Split at Playback Position"),
            "split",
            tr!("Have a subtrack start at the place that is heard now (Ctrl+T)"),
        ));
        let join = tr!("Have the subtrack before the selected one go on through it");
        toolbar.append(&button(Icon::Link, tr!("Join with Previous"), "join", join));
        toolbar.append(&divider());
        for command in &BUTTONS {
            let name = command.name.to_owned();
            let button = gtk::Button::builder()
                .label(command.label())
                .action_name(format!("subtracks.{name}"))
                .focus_on_click(false)
                .build();
            toolbar.append(&button);
        }
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        end.append(&button(
            Icon::File,
            tr!("Open CUE Sheet"),
            "open",
            tr!("Take the subtracks from a CUE sheet, which stays as it is"),
        ));
        end.append(&button(
            Icon::Number,
            tr!("Split Evenly"),
            "divide",
            tr!("Divide the file into subtracks of the same length"),
        ));
        toolbar.append_end(&end);

        let table = self.canvas.scrolled();
        table.add_css_class("editor-table");
        let [body, places] = &self.parts;
        places.append(&gtk::Label::new(Some(
            // Translators: The places to choose follow, such as “Tags of the audio file”.
            tr!("Save in"),
        )));
        for place in &self.places {
            places.append(place);
        }
        places.set_hexpand(true);
        self.note.set_wrap(true);
        let editor = Rc::downgrade(self);
        self.cancel.connect_clicked(glib::clone!(
            #[weak]
            window,
            move |_| {
                let editor = editor.upgrade();
                if !editor.is_some_and(|editor| editor.stop()) {
                    window.close();
                }
            }
        ));
        let save = gtk::Button::builder()
            .label(tr!("_Save"))
            .use_underline(true)
            .action_name("batch.save")
            .css_classes(["suggested-action"])
            .build();
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        end.append(places);
        end.append(&self.cancel);
        end.append(&save);

        body.append(&toolbar);
        body.append(&self.strip);
        body.append(&table);
        let content = dialog::content(8);
        for part in [
            body.upcast_ref::<gtk::Widget>(),
            self.message.upcast_ref(),
            end.upcast_ref(),
            self.note.upcast_ref(),
        ] {
            content.append(part);
        }
        self.lock(true);
        window.set_child(Some(&content));
    }

    fn lock(&self, locked: bool) {
        for part in &self.parts {
            part.set_sensitive(!locked);
        }
        self.save.set_enabled(!locked);
    }

    /// Stop a save, and return whether there is one. It can already have come too far for that.
    fn stop(&self) -> bool {
        let state = self.state.borrow();
        if let Some(stop) = &state.saving {
            stop.store(true, Ordering::Relaxed);
            self.cancel.set_sensitive(false);
        }
        state.saving.is_some()
    }

    fn add_actions(self: &Rc<Self>, window: &gtk::Window) {
        type Run = fn(&Rc<SubtrackEditor>);
        let runs: [(&str, Run); 8] = [
            ("play", |editor| editor.play()),
            ("pause", |editor| editor.pause()),
            ("split", |editor| editor.split()),
            ("join", |editor| editor.join()),
            ("undo", |editor| editor.step(Draft::undo)),
            ("redo", |editor| editor.step(Draft::redo)),
            ("open", |editor| {
                glib::spawn_future_local(Rc::clone(editor).open_sheet());
            }),
            ("divide", Self::ask_to_divide),
        ];
        let connect = |action: &gio::SimpleAction, run: Run| {
            let editor = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                // What was typed is an edit of its own.
                if let Some(editor) = editor.upgrade()
                    && !editor.is_saving()
                    && editor.settle()
                {
                    run(&editor);
                }
            });
        };
        for (name, run) in runs {
            let action = gio::SimpleAction::new(name, None);
            connect(&action, run);
            self.actions.add_action(&action);
        }
        window.insert_action_group("subtracks", Some(&self.actions));
        connect(&self.save, |editor| {
            glib::spawn_future_local(Rc::clone(editor).save());
        });
        let batch = gio::SimpleActionGroup::new();
        batch.add_action(&self.save);
        window.insert_action_group("batch", Some(&batch));
        let keys = gtk::ShortcutController::new();
        for (key, action) in [
            ("<Control>p", "pause"),
            ("<Control>t", "split"),
            ("<Control>z", "undo"),
            ("<Control><Shift>z", "redo"),
            ("<Control>y", "redo"),
        ] {
            keys.add_shortcut(gtk::Shortcut::new(
                gtk::ShortcutTrigger::parse_string(key),
                Some(gtk::NamedAction::new(&format!("subtracks.{action}"))),
            ));
        }
        window.add_controller(keys);
    }

    fn connect(self: &Rc<Self>, window: &gtk::Window) {
        let weak = Rc::downgrade(self);
        self.canvas.connect_grid_changed(move || {
            if let Some(editor) = weak.upgrade() {
                editor.take_edits();
                editor.strip.select(editor.selected());
                editor.update();
            }
        });
        let weak = Rc::downgrade(self);
        self.canvas.set_history(move |back| {
            if let Some(editor) = weak.upgrade() {
                editor.step(if back { Draft::undo } else { Draft::redo });
            }
        });
        let weak = Rc::downgrade(self);
        self.strip.connect_touched(move |touch| {
            if let Some(editor) = weak.upgrade() {
                editor.touched(&touch);
            }
        });
        for place in &self.places {
            let weak = Rc::downgrade(self);
            place.connect_toggled(move |_| {
                if let Some(editor) = weak.upgrade() {
                    editor.update();
                }
            });
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(TICK, move || match weak.upgrade() {
            Some(editor) if editor.window.upgrade().is_some() => {
                editor.follow_player();
                glib::ControlFlow::Continue
            }
            _ => glib::ControlFlow::Break,
        });
        let escape = gtk::EventControllerKey::new();
        escape.connect_key_pressed(glib::clone!(
            #[weak]
            window,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key != gdk::Key::Escape {
                    return glib::Propagation::Proceed;
                }
                window.close();
                glib::Propagation::Stop
            }
        ));
        window.add_controller(escape);
        if let Some(app) = window.application() {
            let editor = Rc::downgrade(self);
            let ending = glib::closure_local!(
                #[watch]
                window,
                move |_app: gtk::Application| {
                    let _ = window;
                    if let Some(editor) = editor.upgrade() {
                        editor.settle();
                    }
                }
            );
            app.connect_closure("query-end", false, ending);
        }
        // The window keeps the editor for as long as it is open.
        let editor = Rc::clone(self);
        window.connect_close_request(move |_| {
            if editor.is_saving() {
                return glib::Propagation::Stop;
            }
            let taken = editor.settle();
            if editor.done.get() || taken && !editor.is_changed() {
                editor.closing();
                return glib::Propagation::Proceed;
            }
            glib::spawn_future_local(Rc::clone(&editor).confirm_discard());
            glib::Propagation::Stop
        });
    }

    async fn confirm_discard(self: Rc<Self>) {
        let window = self.window.upgrade();
        let question = gtk::AlertDialog::builder()
            .modal(true)
            .message(tr!("Discard the changes to the subtracks?"))
            .buttons([tr!("Cancel"), tr!("Discard Changes")])
            .cancel_button(0)
            .default_button(0)
            .build();
        if question.choose_future(window.as_ref()).await == Ok(1)
            && let Some(window) = window
        {
            self.done.set(true);
            window.close();
        }
    }

    fn closing(&self) {
        self.canvas.discard_pastes(None);
        let mut state = self.state.borrow_mut();
        // What still arrives from the table concerns nothing any more.
        state.read = None;
        state.unsaved = None;
        if let Some(closed) = state.closed.take() {
            let versions = std::mem::take(&mut state.versions);
            soon(move || closed(vec![versions]));
        }
    }

    /// Read the file, which can have changed since the library did. That has `kept` these values.
    async fn read(self: Rc<Self>, kept: Kept) {
        let (path, custom) = (self.file.path(), self.custom.clone());
        let read = gio::spawn_blocking(move || read(&path, &custom))
            .await
            .expect("reading a file does not panic");
        if self.state.borrow().closed.is_none() {
            return;
        }
        let read = read.and_then(|(data, sheet, name, away)| {
            if data.properties.duration().is_zero() {
                let reason = tr!("It is not known how long this file is, so it cannot be divided.");
                return Err(reason.to_owned());
            }
            let beside = self.library.upgrade();
            let beside = beside.is_some_and(|library| library.settings.borrow().subtracks_beside);
            self.take_file((&data, &kept), sheet.as_ref(), (name, away), beside);
            Ok(())
        });
        if let Err(reason) = read {
            self.done.set(true);
            self.tell(tr!("Could not open the subtracks"), &reason)
                .await;
            if let Some(window) = self.window.upgrade() {
                window.close();
            }
        }
    }

    /// Take what the file has. A new list goes beside it if `prefers_beside` and that is possible.
    fn take_file(
        &self,
        (data, kept): (&Metadata, &Kept),
        sheet: Option<&Beside>,
        (name, away): (String, Away),
        prefers_beside: bool,
    ) {
        let length = data.properties.duration();
        let known = Known::new(data, sheet);
        let found = subtracks::find(data.in_file(), sheet, length).next();
        let starts = found.iter().flat_map(|found| &found.songs.songs);
        let starts: Vec<_> = starts.map(|song| song.start).collect();
        let places = known.places;
        let possible = Places::possible(data, sheet);
        let mut offered = places;
        let [can_tags, can_beside] = possible.map(|possible| possible.is_ok());
        if !places.beside && (!places.tags || !can_tags) {
            // Also with a list of Helium, which other programs do not know, and with one that the
            // app cannot change, before which a sheet comes.
            offered.beside = can_beside && (prefers_beside || !can_tags);
            offered.tags = places.tags || can_tags && !offered.beside;
        }
        let [tags, beside] = &self.places;
        tags.set_active(offered.tags);
        beside.set_active(offered.beside);
        for (check, possible) in self.places.iter().zip(possible) {
            check.set_tooltip_text(possible.err());
        }
        let mut state = self.state.borrow_mut();
        if !state.versions.contains(&data.version) {
            state.versions.push(data.version);
        }
        let is_first = state.read.is_none();
        state.read = Some(Read {
            draft: Draft::new(known.songs.clone(), &starts, length, kept.songs()),
            file: (data.clone(), sheet.cloned()),
            kept: kept.clone(),
            known,
            differ: subtracks::differ(data.in_file(), sheet, length),
            offered,
            possible,
            in_tags: InTags::of(data).ok(),
            artist: artist_of(data, found.as_ref(), kept),
            sheet: name,
            away,
        });
        drop(state);
        self.lock(false);
        self.show(is_first.then_some(0));
        self.follow_player();
        self.canvas.grab_focus();
    }

    /// Change the draft, if it is there, and show what came of it.
    fn change<T>(&self, change: impl FnOnce(&mut Draft) -> Result<T, &'static str>) -> Option<T> {
        let result = {
            let mut state = self.state.borrow_mut();
            change(&mut state.read.as_mut()?.draft)
        };
        match result {
            Ok(done) => {
                if self.message.text() == self.refused.get() {
                    self.message.set_text("");
                }
                Some(done)
            }
            Err(reason) => {
                self.refused.set(reason);
                self.message.set_text(reason);
                None
            }
        }
    }

    /// Take what is typed into an open cell, and return whether it could be.
    fn settle(&self) -> bool {
        self.rejected.set(false);
        if !self.canvas.commit_edit() {
            return false;
        }
        self.take_edits();
        !self.rejected.get()
    }

    /// Take what was typed or pasted into the table.
    fn take_edits(&self) {
        let edits: Vec<_> = self.canvas.read_grid(|grid| {
            let edits = grid.changes();
            edits.map(|(cell, text)| (cell, text.to_owned())).collect()
        });
        if edits.is_empty() {
            return;
        }
        let mut starts = Vec::new();
        let mut texts = Vec::new();
        let mut is_time = true;
        for (CellId { record, field }, text) in edits {
            let song = record.0 as usize;
            if field == table::START {
                let start = read_place(&text);
                is_time &= start.is_some();
                starts.extend(start.map(|start| (song, start)));
            } else if let Some(tag) = table::field(field) {
                texts.push((song, tag, text));
            }
        }
        let taken = self.change(|draft| {
            if !is_time {
                return Err(table::no_time());
            }
            draft.edit(&starts, &texts)
        });
        self.rejected.set(taken.is_none());
        self.show(None);
        if taken.is_none() {
            self.canvas.refuse_change();
        }
    }

    /// Show the songs, and select one.
    fn show(&self, select: Option<usize>) {
        let state = self.state.borrow();
        let Some(Read { draft, artist, .. }) = &state.read else {
            return;
        };
        let table = Table::new(draft, artist);
        self.canvas
            .with_grid(|grid| show_table(grid, table, select));
        if select.is_some() {
            self.canvas.reveal_cursor();
        }
        let songs = (0..draft.count()).map(|song| Shown {
            start: draft.start(song).time(),
            title: draft.text(song, Field::Title),
        });
        self.strip.show(songs.collect(), draft.length());
        drop(state);
        self.strip.select(self.selected());
        self.update();
    }

    /// The song that the cursor is on.
    fn selected(&self) -> Option<usize> {
        let at_cursor = |grid: &Grid| grid.record_at(grid.cursor()?.row);
        let record = self.canvas.read_grid(at_cursor)?;
        Some(record.0 as usize)
    }

    fn wanted(&self) -> Places {
        let [tags, beside] = [0, 1].map(|place| self.places[place].is_active());
        Places { tags, beside }
    }

    /// Whether the user has changed anything.
    fn is_changed(&self) -> bool {
        let state = self.state.borrow();
        let read = state.read.as_ref();
        read.is_some_and(|read| {
            let divided = !read.known.songs.is_empty();
            read.draft.is_changed() || divided && self.wanted() != read.offered
        })
    }

    /// Say what a save does, and enable what can be done.
    fn update(&self) {
        let changed = self.is_changed();
        let wanted = self.wanted();
        let selected = self.selected();
        let mut state = self.state.borrow_mut();
        let State {
            read: Some(read),
            unsaved,
            ..
        } = &mut *state
        else {
            return;
        };
        let divides = read.draft.count() > 1;
        for (check, possible) in self.places.iter().zip(read.possible) {
            check.set_sensitive(divides && possible.is_ok());
        }
        let effects = self.effects(read, wanted);
        self.note.set_text(&note(read, wanted, &effects));
        let [undo, redo] = read.draft.steps();
        for (name, enabled) in [
            ("play", selected.is_some()),
            ("join", selected.is_some_and(|song| song > 0)),
            ("undo", undo),
            ("redo", redo),
        ] {
            self.enable(name, enabled);
        }
        // It does not wait for a change, which can still be in an open cell.
        self.save.set_enabled(if divides {
            wanted.tags || wanted.beside
        } else {
            !read.known.songs.is_empty()
        });
        if !changed {
            *unsaved = None;
        } else if unsaved.is_none() {
            let reason = tr!("The subtracks have changes that are not saved");
            *unsaved = Some(Hold::new(self.window.upgrade().as_ref(), reason));
        }
    }

    /// What a save does to lists in the tags that the user does not choose here.
    fn effects(&self, read: &Read, wanted: Places) -> Effects {
        // A file that had no subtracks is not saved as one song.
        let is_one = read.draft.count() < 2;
        if !read.saves(wanted) || is_one && read.known.songs.is_empty() {
            return Effects::default();
        }
        let path = self.file.path();
        let (data, sheet) = &read.file;
        let name = path.file_name().unwrap_or_default();
        let kept = self.file.entry.is_indexed().then_some(&read.kept);
        let lists = (&*read.known.songs, &read.list(wanted));
        Effects::of((name, data, sheet.as_ref()), lists, kept)
    }

    pub(super) fn is_saving(&self) -> bool {
        self.state.borrow().saving.is_some()
    }

    /// Whether a command can be used.
    #[cfg(test)]
    pub(super) fn offers(&self, name: &str) -> bool {
        self.actions.is_action_enabled(name)
    }

    #[cfg(test)]
    pub(super) fn run(&self, name: &str) {
        assert!(self.offers(name), "{name}");
        self.actions.activate_action(name, None);
    }

    fn enable(&self, name: &str, enabled: bool) {
        let action = self.actions.lookup_action(name);
        if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
            action.set_enabled(enabled);
        }
    }

    /// Where the player is in this file if it plays all of it, and whether it is paused there.
    fn heard(&self) -> Option<(Duration, bool)> {
        let library = self.library.upgrade()?;
        library.player.place_in(&self.file.path())
    }

    fn follow_player(&self) {
        let heard = self.heard();
        self.strip.show_place(heard.map(|(at, _)| at));
        for name in ["pause", "split"] {
            self.enable(name, heard.is_some());
        }
        let paused = heard.is_some_and(|(_, paused)| paused);
        if self.paused.replace(paused) != paused {
            self.show_paused(paused);
        }
    }

    fn show_paused(&self, paused: bool) {
        let (icon, name, tooltip) = if paused {
            (Icon::Play, tr!("Resume"), tr!("Resume (Ctrl+P)"))
        } else {
            (
                Icon::Pause,
                tr_in!("command", "Pause"),
                tr!("Pause (Ctrl+P)"),
            )
        };
        self.pause.set_child(Some(&icon.image()));
        self.pause.set_tooltip_text(Some(tooltip));
        let label = gtk::accessible::Property::Label(name);
        self.pause.update_property(&[label]);
    }

    /// Play the whole file from here.
    fn play_from(&self, at: Duration) {
        if let Some(library) = self.library.upgrade() {
            library.player.play_from(&self.file, at);
        }
    }

    fn play(&self) {
        let start = self.selected().and_then(|song| {
            let state = self.state.borrow();
            Some(state.read.as_ref()?.draft.start(song).time())
        });
        if let Some(start) = start {
            self.play_from(start);
        }
    }

    fn pause(&self) {
        if let Some(library) = self.library.upgrade().filter(|_| self.heard().is_some()) {
            library.player.toggle();
        }
    }

    fn split(&self) {
        if let Some((at, _)) = self.heard()
            && let Some(song) = self.change(|draft| draft.split(millis(at)))
        {
            self.show(Some(song));
        }
    }

    fn join(&self) {
        if let Some(song) = self.selected()
            && self.change(|draft| draft.join(song)).is_some()
        {
            self.show(song.checked_sub(1));
        }
    }

    fn step(&self, step: impl FnOnce(&mut Draft) -> bool) {
        self.change(|draft| {
            step(draft);
            Ok(())
        });
        self.message.set_text("");
        self.show(None);
    }

    fn touched(&self, touch: &Touch) {
        match *touch {
            Touch::Pressed { song, at, twice } => {
                if !self.settle() {
                    return;
                }
                if let Some(song) = song {
                    self.select(song);
                }
                if twice {
                    self.play_from(at);
                } else if let Some(library) = self.library.upgrade() {
                    library.player.go_to(&self.file.path(), at);
                }
            }
            Touch::Moved { song, at } => {
                let state = self.state.borrow();
                let Some(Read { draft, .. }) = &state.read else {
                    return;
                };
                let at = draft.nearest(song, at);
                let songs = (0..draft.count()).map(|place| Shown {
                    start: if place == song {
                        at
                    } else {
                        draft.start(place).time()
                    },
                    title: draft.text(place, Field::Title),
                });
                self.strip.show(songs.collect(), draft.length());
                let start = place_text(at);
                let text = tr!(
                    "Subtrack {number} starts at {start}",
                    number = song + 1,
                    start
                );
                self.message.set_text(&text);
            }
            Touch::Dropped { song, at } => {
                self.change(|draft| {
                    let at = millis(draft.nearest(song, at));
                    // A click on a border does not move it, not even to the next millisecond.
                    if at == millis(draft.start(song).time()) {
                        return Ok(());
                    }
                    draft.set_start(song, at)
                });
                self.message.set_text("");
                self.show(Some(song));
            }
        }
    }

    fn select(&self, song: usize) {
        self.canvas.with_grid(|grid| select(grid, song));
        self.canvas.reveal_cursor();
    }

    /// Have the user choose a sheet, and take its songs.
    async fn open_sheet(self: Rc<Self>) {
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        let sheets = gtk::FileFilter::new();
        sheets.set_name(Some(tr!("CUE sheets (.cue)")));
        sheets.add_suffix("cue");
        let all = gtk::FileFilter::new();
        all.set_name(Some(tr!("All files")));
        all.add_pattern("*");
        filters.append(&sheets);
        filters.append(&all);
        let folder = self.file.path().parent().map(gio::File::for_path);
        let chooser = gtk::FileDialog::builder()
            .title(tr!("Open CUE Sheet"))
            .modal(true)
            .filters(&filters)
            .build();
        chooser.set_initial_folder(folder.as_ref());
        let window = self.window.upgrade();
        let file = chooser.open_future(window.as_ref()).await;
        if let Some(path) = file.ok().and_then(|file| file.path()) {
            self.take_sheet(path).await;
        }
    }

    pub(super) async fn take_sheet(&self, path: PathBuf) {
        let sheet = gio::spawn_blocking(move || Sheet::read(&path)).await;
        let sheet = sheet.expect("reading a sheet does not panic");
        let taken = sheet.map_err(|error| error.to_string()).and_then(|sheet| {
            let mut state = self.state.borrow_mut();
            if state.saving.is_some() {
                return Ok(());
            }
            let Some(read) = &mut state.read else {
                return Ok(());
            };
            let taken = read.draft.take(&sheet.songs, &read.artist);
            taken.map_err(|reason| format!("{reason}."))
        });
        match taken {
            Ok(()) => self.show(Some(0)),
            Err(reason) => {
                self.tell(tr!("Could not use this CUE sheet"), &reason)
                    .await;
            }
        }
    }

    fn ask_to_divide(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let count = self
            .state
            .borrow()
            .read
            .as_ref()
            .map(|read| read.draft.count());
        let (question, content) = dialog::titled(&window, Icon::Number, tr!("Split Evenly"), 360);
        let most = u32::try_from(MOST).map_or(f64::MAX, f64::from);
        let number = gtk::SpinButton::with_range(2.0, most, 1.0);
        let count = count.and_then(|count| u32::try_from(count).ok());
        number.set_value(count.map_or(2.0, f64::from).max(2.0));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let label = gtk::Label::with_mnemonic(tr!("_Number of subtracks"));
        label.set_mnemonic_widget(Some(&number));
        label.set_hexpand(true);
        label.set_xalign(0.0);
        row.append(&label);
        row.append(&number);
        content.append(&row);
        let about = gtk::Label::builder()
            .label(tr!(
                "The subtracks that there are keep their titles and artists, from the first one on."
            ))
            .wrap(true)
            .xalign(0.0)
            .css_classes(["dim-label"])
            .build();
        content.append(&about);
        let split = gtk::Button::builder()
            .label(tr!("_Split"))
            .use_underline(true)
            .css_classes(["suggested-action"])
            .build();
        dialog::buttons(&question, &content, &split);
        // By itself, the field would only take what was typed, and need Enter once more.
        let enter = gtk::EventControllerKey::new();
        enter.set_propagation_phase(gtk::PropagationPhase::Capture);
        enter.connect_key_pressed(glib::clone!(
            #[weak]
            split,
            #[weak]
            number,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if ![gdk::Key::Return, gdk::Key::KP_Enter].contains(&key) {
                    return glib::Propagation::Proceed;
                }
                number.update();
                split.emit_clicked();
                glib::Propagation::Stop
            }
        ));
        number.add_controller(enter);
        let editor = Rc::downgrade(self);
        split.connect_clicked(glib::clone!(
            #[weak]
            question,
            move |_| {
                let count = usize::try_from(number.value_as_int()).unwrap_or(1);
                question.close();
                if let Some(editor) = editor.upgrade()
                    && editor.change(|draft| draft.divide(count)).is_some()
                {
                    editor.show(None);
                }
            }
        ));
        question.present();
    }

    pub(super) async fn save(self: Rc<Self>) {
        let Some(library) = self.library.upgrade() else {
            return;
        };
        let path = self.file.path();
        let started = tr!("Paste discarded because a save started");
        self.canvas.discard_pastes(Some(started));
        let stop = Arc::<AtomicBool>::default();
        let (known, new, edited) = {
            let mut state = self.state.borrow_mut();
            let versions = state.versions.clone();
            let Some(read) = state.read.as_ref().filter(|_| state.saving.is_none()) else {
                return;
            };
            if !read.saves(self.wanted()) {
                drop(state);
                if let Some(window) = self.window.upgrade() {
                    window.close();
                }
                return;
            }
            let new = read.list(self.wanted());
            let edited = Edited {
                file: self.file.entry.id,
                path,
                versions,
            };
            let known = read.known.clone();
            state.saving = Some(Arc::clone(&stop));
            (known, new, edited)
        };
        self.lock(true);
        self.cancel.set_label(tr!("Stop"));
        self.message.set_text(tr!("Saving…"));
        // It is saved to the end if the app is closed meanwhile.
        let app = library
            .window
            .upgrade()
            .and_then(|window| window.application());
        let running = app.map(|app| app.hold());
        let entry = Entry::clone(&self.file.entry);
        let writer = Saver::new(library.custom_tags.database().to_owned());
        let (copied, message) = (writer.copied(), self.message.clone());
        let progress = glib::timeout_add_local(TICK, move || {
            if let Some(copying) = copying(copied.load(Ordering::Relaxed)) {
                message.set_text(&copying);
            }
            glib::ControlFlow::Continue
        });
        let (custom, stopping) = (self.custom.clone(), Arc::clone(&stop));
        let saved = gio::spawn_blocking(move || {
            save_new_list(writer, &entry, edited, (&known, &new), &custom, &stopping)
        });
        let saved = saved.await.expect("saving a file does not panic");
        progress.remove();
        drop(running);
        self.state.borrow_mut().saving = None;
        self.message.set_text("");
        self.cancel.set_label(tr!("_Cancel"));
        self.cancel.set_sensitive(true);
        self.lock(false);
        self.canvas.grab_focus();
        match saved {
            Ok(saved) => {
                // The library reads the file again once the window is closed.
                self.state.borrow_mut().versions = saved.file.versions;
                if let Some(left) = saved.left {
                    return self.go_on(left, saved.entry.kept).await;
                }
                self.done.set(true);
                if let Some(window) = self.window.upgrade() {
                    window.close();
                }
            }
            Err(reason) if stop.load(Ordering::Relaxed) => self.message.set_text(&reason),
            Err(reason) => {
                self.tell(tr!("Could not save the subtracks"), &reason)
                    .await;
            }
        }
    }

    /// Stay open after a save that is only half done, so that the user can do the rest.
    async fn go_on(self: Rc<Self>, left: Left, kept: Kept) {
        let Left {
            reason,
            known,
            file,
        } = left;
        let is_old = known.is_some();
        if let Some(known) = known {
            // What was typed is still here, and only here.
            let mut state = self.state.borrow_mut();
            let read = state.read.as_mut().expect("it was saved");
            (read.known, read.file, read.kept) = (known, file, kept.clone());
        }
        self.update();
        self.tell(tr!("Not everything was saved"), &reason).await;
        if is_old {
            return;
        }
        // The list that counts has it all. The other one is still to get it.
        let wanted = self.wanted();
        self.lock(true);
        Rc::clone(&self).read(kept).await;
        let [tags, beside] = &self.places;
        tags.set_active(wanted.tags);
        beside.set_active(wanted.beside);
        if let Some(read) = &mut self.state.borrow_mut().read {
            read.differ = true;
        }
        self.update();
    }

    async fn tell(&self, message: &str, detail: &str) {
        let alert = gtk::AlertDialog::builder()
            .modal(true)
            .message(message)
            .detail(detail)
            .buttons([tr!("Close")])
            .build();
        // There is only one answer.
        let _ = alert.choose_future(self.window.upgrade().as_ref()).await;
    }
}

impl Read {
    /// Whether there is anything to save.
    fn saves(&self, wanted: Places) -> bool {
        self.draft.is_changed() || self.differ || wanted != self.known.places
    }

    /// The list that is to be saved.
    fn list(&self, wanted: Places) -> NewList {
        NewList {
            songs: self.draft.placed(),
            edits: self.draft.edits(),
            places: wanted,
            away: self.away,
        }
    }
}

/// A place as it is stored, which the player can tell more precisely.
fn millis(at: Duration) -> Position {
    Position::millis(u64::try_from(at.as_millis()).unwrap_or(u64::MAX))
}

/// Read a file and the sheet beside it, with the name of that and what becomes of it if it is not to
/// be there any more.
fn read(path: &Path, custom: &Custom) -> Result<(Metadata, Option<Beside>, String, Away), String> {
    let data = tags::read(path, custom).map_err(|error| error.describe(custom))?;
    let beside = Beside::read(path).map_err(|error| error.reason())?;
    let place = Beside::place(path);
    let name = place.file_name().unwrap_or_default().to_string_lossy();
    // The trash belongs to the user, so tests put nothing there.
    let away = if cfg!(test) {
        Away::Rename
    } else {
        Away::of(&place)
    };
    Ok((data, beside, name.into_owned(), away))
}

/// The artist that songs without one of their own have, given what the library keeps for the file.
fn artist_of(data: &Metadata, found: Option<&Found>, kept: &Kept) -> String {
    let own = data.fields.get(&Field::Artist);
    let own = own.map_or(&[][..], Vec::as_slice);
    let of_all = || found?.songs.shared.get(&Field::AlbumArtist);
    match kept.values(Field::Artist, own).unwrap_or(own) {
        [] => of_all().map_or_else(String::new, |values| values.join(tags::SEPARATOR)),
        values => values.join(tags::SEPARATOR),
    }
}

/// Show these songs in the grid. As long as there are as many, the selection stays.
fn show_table(grid: &mut Grid, table: Table, selected: Option<usize>) {
    let songs = table.records();
    let shown = grid.source::<Table>().map(grid::Source::records);
    if shown == Some(songs) {
        grid.update_source(|now: &mut Table| *now = table);
        for song in 0..songs {
            grid.mark_saved(RecordId(song));
        }
        grid.finish_save();
        if grid.sorting().is_empty() {
            // Moving rows does not move songs.
            grid.rearrange((0..songs).map(RecordId).collect());
        }
    } else {
        let (layout, cursor) = (grid.column_layout().collect::<Vec<_>>(), grid.cursor());
        *grid = Grid::new(Box::new(table));
        grid.start_with_layout(layout);
        if let Some(mut cell) = cursor {
            cell.row = cell.row.min(grid.rows().saturating_sub(1));
            grid.select(cell, Select::Replace);
        }
    }
    if let Some(song) = selected {
        select(grid, song);
    }
}

/// Go to a song, in the column that the cursor is in.
fn select(grid: &mut Grid, song: usize) {
    let column = grid.cursor().map_or(0, |cursor| cursor.column);
    let record = u32::try_from(song).expect("a recording has few songs");
    let cell = CellId {
        record: RecordId(record),
        field: grid.field(column),
    };
    if let Some(position) = grid.position(cell) {
        grid.select(position, Select::Replace);
    }
}

/// What becomes of the sheet beside a file that is not to be there any more.
fn sheet_goes(sheet: &str, away: Away) -> String {
    match away {
        Away::Trash if cfg!(windows) => tr!("“{sheet}” is moved to the Recycle Bin.", sheet),
        Away::Trash => tr!("“{sheet}” is moved to the trash.", sheet),
        Away::Rename => tr!("“{sheet}” gets the name “{sheet}.bak”.", sheet),
    }
}

/// What a save does besides storing the list where it is wanted.
fn note(read: &Read, wanted: Places, effects: &Effects) -> String {
    let divides = read.draft.count() > 1;
    let mut notes = Vec::new();
    let had = !read.known.songs.is_empty();
    if !divides {
        notes.push(if had {
            tr!("The file is one song again.").to_owned()
        } else {
            tr!("Split the file to give it subtracks.").to_owned()
        });
    } else if wanted.tags || wanted.beside {
        let in_tags = read.in_tags.as_ref().filter(|_| wanted.tags);
        if wanted.beside || matches!(in_tags, Some(InTags::Sheet(_))) {
            notes.push(tr!("A CUE sheet has starts in steps of 1/75 second.").to_owned());
        } else if matches!(in_tags, Some(InTags::Chapters(kind)) if *kind != ChapterKind::Id3) {
            notes.push(tr!("The tags of this file only have room for the titles.").to_owned());
        }
    } else {
        notes.push(tr!("Choose where to save the subtracks.").to_owned());
    }
    if divides && read.differ && wanted == read.known.places {
        notes.push(tr!("The lists of subtracks differ. Save makes them the same.").to_owned());
    }
    let keeps = |place: bool| divides && place;
    if read.known.places.beside && had && !keeps(wanted.beside) {
        notes.push(sheet_goes(&read.sheet, read.away));
    }
    let leaves_tags = read.known.places.tags || read.known.sheet_goes;
    let leaves_tags = leaves_tags && had && !keeps(wanted.tags);
    if leaves_tags {
        notes.push(tr!("The subtracks in the tags are removed.").to_owned());
    }
    notes.extend(others(effects, leaves_tags));
    notes.join(" ")
}

/// What happens to the other lists in the tags. That of a CUE sheet can be `said` already.
fn others(effects: &Effects, said: bool) -> Vec<String> {
    let Effects {
        removed,
        lost,
        no_room,
    } = effects;
    let mut notes = Vec::new();
    let mut add = |note: String| {
        if !notes.contains(&note) {
            notes.push(note);
        }
    };
    for list in removed {
        if matches!(list, Source::Helium(_)) {
            add(tr!(
                // Translators: “Its” refers to the audio file.
                "The list of Helium Music Manager in its tags is removed."
            )
            .to_owned());
        } else if !said {
            add(tr!(
                // Translators: “Its” refers to the audio file.
                "The CUE sheet in its tags is removed."
            )
            .to_owned());
        }
    }
    let values = printable_string(&lost.join(SEPARATOR));
    if values.chars().count() > NAMED || values.contains('\n') {
        add(tr_count!(
            // Translators: After “The CUE sheet in its tags is removed.”
            "{count} value is lost, as nothing else has it.",
            "{count} values are lost, as nothing else has them.",
            count = lost.len()
        ));
    } else if !lost.is_empty() {
        add(tr!(
            // Translators: After “The CUE sheet in its tags is removed.” {values} are tags of
            // subtracks with their values, such as “2. Rating: 4”.
            "This is lost, as nothing else has it: {values}.",
            values
        ));
    }
    if *no_room {
        add(tr!(
            // Translators: “Its” refers to the audio file.
            "The list of Helium Music Manager in its tags has no room for these subtracks, and \
             stays as it is."
        )
        .to_owned());
    }
    notes
}
