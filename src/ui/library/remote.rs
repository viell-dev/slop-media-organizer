//! What a desktop can do with the player, whichever way it asks for it.
//!
//! Transport buttons use the same actions as the window.

use std::{
    cell::Cell,
    rc::{Rc, Weak},
    time::Duration,
};

use gtk::{glib, prelude::*};
use slop_media_organizer::library::Playlist;

use super::player::{Played, PlayerBar, Repeat, State};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Status {
    Playing,
    Paused,
    Stopped,
}

impl Status {
    pub(super) const fn of(played: Option<&Played>) -> Self {
        let Some(played) = played else {
            return Self::Stopped;
        };
        match played.state {
            State::Playing => Self::Playing,
            State::Paused | State::PausedAtEnd => Self::Paused,
            State::Stopped | State::Ended | State::Failed(_) => Self::Stopped,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Button {
    Next,
    Previous,
    Stop,
    Play,
    Pause,
}

#[derive(Clone)]
pub(super) struct Remote {
    window: glib::WeakRef<gtk::ApplicationWindow>,
    pub(super) player: Rc<PlayerBar>,
}

impl Remote {
    pub(super) fn new(window: &gtk::ApplicationWindow, player: &Rc<PlayerBar>) -> Self {
        Self {
            window: window.downgrade(),
            player: Rc::clone(player),
        }
    }

    pub(super) fn status(&self) -> Status {
        Status::of(self.player.played.borrow().as_ref())
    }

    /// A paused player starts to play the song that it changes to, as it does with its own buttons.
    pub(super) fn press(&self, button: Button) {
        let status = self.status();
        match button {
            Button::Next => self.activate("win.next"),
            Button::Previous => self.activate("win.previous"),
            // It would have the playlist forget its place.
            Button::Stop if status == Status::Stopped => {}
            Button::Stop => self.activate("win.stop"),
            Button::Play if status == Status::Playing => {}
            Button::Pause if status != Status::Playing => {}
            Button::Play | Button::Pause => self.activate("win.play-pause"),
        }
    }

    /// Go to a position in the current song, if that is possible.
    pub(super) fn jump(&self, position: Duration) {
        let current = self.player.played.borrow();
        let Some(played) = current.as_ref().filter(|played| played.can_seek()) else {
            return;
        };
        if position <= played.length {
            let number = played.number;
            drop(current);
            self.player.jump(number, position);
        }
    }

    pub(super) fn repeat(&self, wanted: Repeat) {
        for _ in Repeat::ALL {
            if self.player.repeats() != wanted {
                self.activate("win.repeat");
            }
        }
    }

    pub(super) fn shuffle(&self, wanted: bool) {
        if wanted != self.player.playlist.read(Playlist::is_shuffled) {
            self.activate("win.shuffle");
        }
    }

    fn activate(&self, action: &str) {
        if let Some(window) = self.window.upgrade() {
            WidgetExt::activate_action(&window, action, None)
                .expect("the window has the actions of the player");
        }
    }
}

/// How far the current song is, and no further than its end.
pub(super) fn position_in_track(position: Duration, played: &Played) -> Duration {
    if played.length.is_zero() {
        position
    } else {
        position.min(played.length)
    }
}

/// Have `desktop` announce what is different once the player is done with a change.
pub(super) fn follow<T: 'static>(player: &PlayerBar, desktop: &Rc<T>, announce: fn(&Rc<T>)) {
    let changed = changes(Rc::downgrade(desktop), announce);
    // Whether there is a previous and a next song depends on the playlist.
    player.playlist.canvas.connect_grid_changed(changed.clone());
    player.connect_changed(changed.clone());
    player.artwork.connect_changed(changed);
}

fn changes<T: 'static>(desktop: Weak<T>, announce: fn(&Rc<T>)) -> impl Fn() + Clone + 'static {
    let scheduled = Rc::new(Cell::new(false));
    move || {
        if scheduled.replace(true) {
            return;
        }
        let (desktop, scheduled) = (desktop.clone(), Rc::clone(&scheduled));
        glib::idle_add_local_once(move || {
            scheduled.set(false);
            if let Some(desktop) = desktop.upgrade() {
                announce(&desktop);
            }
        });
    }
}
