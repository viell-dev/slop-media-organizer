//! The buttons to listen to the songs of an editor, in the order of its rows.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::{
    folder::Records,
    grid::{Grid, RecordId},
    library::{Playing, Song},
    tr, tr_in,
};

use super::player::{PlayerBar, State};
use crate::ui::{cells::Cells, icons::Icon};

pub(super) struct Playback {
    pub(super) widget: gtk::Box,
    previous: gtk::Button,
    play: gtk::Button,
    stop: gtk::Button,
    next: gtk::Button,
    player: Rc<PlayerBar>,
    cells: glib::WeakRef<Cells>,
    songs: Vec<Song>,
    /// A Tap window follows its own song, even after stepping through the table.
    tap: RefCell<Option<(RecordId, glib::WeakRef<gtk::Button>)>>,
    playing: RefCell<Option<Playing>>,
    current: Cell<Option<RecordId>>,
    /// After Previous or Next, Pause still works until the cursor moves to another record.
    stepped: Cell<Option<(u64, RecordId)>>,
}

#[derive(Clone, Copy)]
enum Action {
    Previous,
    Play,
    Stop,
    Next,
}

fn cursor(grid: &Grid) -> Option<RecordId> {
    Some(grid.cell(grid.cursor()?).record)
}

fn button(icon: Icon, label: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .child(&icon.image())
        .css_classes(["icon-only"])
        .has_frame(false)
        .focus_on_click(false)
        .tooltip_text(label)
        .build();
    button.update_property(&[Property::Label(label)]);
    button
}

impl Playback {
    pub(super) fn new(player: &Rc<PlayerBar>, cells: &Cells, songs: Vec<Song>) -> Rc<Self> {
        let buttons = Rc::new(Self {
            widget: gtk::Box::new(gtk::Orientation::Horizontal, 6),
            previous: button(Icon::Previous, tr!("Previous")),
            play: button(Icon::Play, tr_in!("command", "Play")),
            stop: button(Icon::Stop, tr!("Stop")),
            next: button(Icon::Next, tr!("Next")),
            player: Rc::clone(player),
            cells: cells.downgrade(),
            songs,
            tap: RefCell::default(),
            playing: RefCell::default(),
            current: Cell::default(),
            stepped: Cell::default(),
        });
        for (button, action) in [
            (&buttons.previous, Action::Previous),
            (&buttons.play, Action::Play),
            (&buttons.stop, Action::Stop),
            (&buttons.next, Action::Next),
        ] {
            buttons.widget.append(button);
            let weak = Rc::downgrade(&buttons);
            button.connect_clicked(move |_| {
                if let Some(buttons) = weak.upgrade() {
                    buttons.activate(action);
                }
            });
        }
        let weak = Rc::downgrade(&buttons);
        cells.connect_listen(move |record| Some(weak.upgrade()?.listen(record)));
        buttons.follow(player.playing().as_ref());
        let attached = Rc::clone(&buttons);
        cells.connect_changed(move || attached.update());
        buttons
    }

    /// The same player, but for just the one song whose beats are being tapped.
    fn listen(self: &Rc<Self>, record: RecordId) -> gtk::Box {
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let play = button(Icon::Play, tr_in!("command", "Play"));
        let stop = button(Icon::Stop, tr!("Stop"));
        self.stop
            .bind_property("sensitive", &stop, "sensitive")
            .sync_create()
            .build();
        controls.append(&play);
        controls.append(&stop);
        let weak = Rc::downgrade(self);
        play.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                if this.current.get() == Some(record) {
                    this.player.toggle();
                } else {
                    this.player.play(&this.songs[record.0 as usize]);
                }
                this.follow(this.player.playing().as_ref());
            }
        });
        let weak = Rc::downgrade(self);
        stop.connect_clicked(move |_| {
            if let Some(this) = weak.upgrade() {
                this.activate(Action::Stop);
            }
        });
        self.tap.replace(Some((record, play.downgrade())));
        self.update();
        controls
    }

    /// The main player also answers to the desktop and can go on with the playlist.
    pub(super) fn follow(&self, playing: Option<&Playing>) {
        if self.playing.borrow().as_ref() != playing {
            self.playing.replace(playing.cloned());
            let current = playing.and_then(|playing| {
                let found = self.songs.iter().position(|song| {
                    song.entry.number() == playing.number
                        && playing.path.strip_prefix(&song.folder) == Ok(&song.entry.path)
                })?;
                Some(RecordId(u32::try_from(found).ok()?))
            });
            self.current.set(current);
            if let Some(cells) = self.cells.upgrade() {
                let mark = current.zip(playing.map(Playing::mark));
                cells.update_marks(|records: &mut Records| records.set_playing(mark));
            }
        }
        self.update();
    }

    /// Follow the visible order, even after sorting, moving rows or closing a recording.
    fn neighbor(&self, grid: &Grid, step: i32) -> Option<RecordId> {
        let record = self.current.get().or_else(|| cursor(grid))?;
        let row = grid.row_of(record);
        grid.record_at(row.checked_add_signed(step)?)
    }

    fn toggles(&self, grid: &Grid) -> bool {
        let Some(cursor) = cursor(grid) else {
            return false;
        };
        if self.current.get().is_none()
            || self.stepped.get() != Some((self.player.number(), cursor))
        {
            self.stepped.set(None);
        }
        self.current.get() == Some(cursor) || self.stepped.get().is_some()
    }

    fn update(&self) {
        let Some(cells) = self.cells.upgrade() else {
            return;
        };
        let grid = cells.grid();
        let previous = self.neighbor(&grid, -1).is_some();
        let next = self.neighbor(&grid, 1).is_some();
        let play = cursor(&grid).is_some();
        let toggles = self.toggles(&grid);
        // A button that turns gray gives its focus away, which can commit an edit.
        drop(grid);
        self.previous.set_sensitive(previous);
        self.next.set_sensitive(next);
        self.stop.set_sensitive(self.playing.borrow().is_some());
        self.play.set_sensitive(play);
        let playing = self.player.is(&State::Playing);
        show_play(&self.play, toggles && playing);
        if let Some((record, play)) = self.tap.borrow().as_ref()
            && let Some(play) = play.upgrade()
        {
            show_play(&play, self.current.get() == Some(*record) && playing);
        }
    }

    fn activate(&self, action: Action) {
        let Some(cells) = self.cells.upgrade() else {
            return;
        };
        let cursor = cursor(&cells.grid());
        let toggles = self.toggles(&cells.grid());
        match action {
            Action::Stop => self.player.stop(),
            Action::Play if toggles => self.player.toggle(),
            Action::Play | Action::Previous | Action::Next => {
                let record = match action {
                    Action::Previous => self.neighbor(&cells.grid(), -1),
                    Action::Next => self.neighbor(&cells.grid(), 1),
                    _ => cursor,
                };
                if let Some(record) = record {
                    self.player.play(&self.songs[record.0 as usize]);
                    if matches!(action, Action::Previous | Action::Next) {
                        self.stepped
                            .set(cursor.map(|record| (self.player.number(), record)));
                    }
                }
            }
        }
        self.follow(self.player.playing().as_ref());
    }
}

fn show_play(button: &gtk::Button, playing: bool) {
    let (icon, label) = if playing {
        (Icon::Pause, tr_in!("command", "Pause"))
    } else {
        (Icon::Play, tr_in!("command", "Play"))
    };
    if button.tooltip_text().as_deref() != Some(label) {
        icon.show_in(button);
        button.set_tooltip_text(Some(label));
        button.update_property(&[Property::Label(label)]);
    }
}
