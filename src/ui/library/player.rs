//! The player bar at the bottom: what is played, for how long, and how loud.
//!
//! It has one file at a time, which it keeps after the end so that it can be played again. After
//! each file comes the next song of the playlist, whether that file was one of its songs or not,
//! unless the file repeats. The player learns early what comes next, so that it can go on without
//! a gap.

use std::{
    cell::{Cell, OnceCell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use futures_channel::mpsc;
use gtk::{accessible::Property, glib, pango, prelude::*};
use slop_media_organizer::{
    folder::clock,
    grid::{RecordId, Source},
    library::{Content, Entry, Playlist, Song},
    player::{Event, Output, Player, ReplayGain},
};

use super::{
    super::{custom_tags::CustomTags, key_file},
    playlist::PlaylistPanel,
};

/// Where the settings file has the volume and what is repeated.
const VOLUME: (&str, &str) = ("Player", "volume");
const REPEAT: (&str, &str) = ("Player", "repeat");

/// The files' own level, and the loudest.
pub(super) const FULL: f64 = 100.0;

/// After how many songs in a row that cannot be played the playlist stops. Their drive may not
/// be connected, and going through all of them would lose the place in the playlist.
const MAX_FAILURES: u32 = 3;

/// What is played again after its end.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Repeat {
    #[default]
    Nothing,
    Playlist,
    Song,
}

impl Repeat {
    pub(super) const ALL: [Self; 3] = [Self::Nothing, Self::Playlist, Self::Song];

    const fn after(self) -> Self {
        match self {
            Self::Nothing => Self::Playlist,
            Self::Playlist => Self::Song,
            Self::Song => Self::Nothing,
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Nothing => "off",
            Self::Playlist => "playlist",
            Self::Song => "song",
        }
    }
}

pub(super) struct PlayerBar {
    pub(super) widget: gtk::Box,
    pub(super) playlist: Rc<PlaylistPanel>,
    /// Play and pause.
    pub(super) button: gtk::Button,
    pub(super) shuffle: gtk::ToggleButton,
    pub(super) repeat: gtk::ToggleButton,
    /// What is played, or why it cannot be.
    pub(super) text: gtk::Label,
    pub(super) time: gtk::Label,
    pub(super) volume: gtk::Scale,
    /// The volume in percent.
    pub(super) level: gtk::Label,
    icon: gtk::Image,
    /// The file that keeps the volume and what is repeated.
    settings: PathBuf,
    /// Plays the files until the window closes.
    player: RefCell<Option<Player>>,
    pub(super) played: RefCell<Option<Played>>,
    repeats: Cell<Repeat>,
    /// What the player was last told to go on with.
    next: RefCell<Option<Next>>,
    /// How many songs in a row could not be played.
    failures: Cell<u32>,
    /// Told after each change of what is played and how.
    changed: OnceCell<Box<dyn Fn()>>,
}

/// The file played last.
pub(super) struct Played {
    /// The number of its news, which grows with each file that is started.
    pub(super) number: u64,
    /// Whether it was played as a song of the playlist.
    listed: bool,
    pub(super) song: Song,
    pub(super) state: State,
    /// In seconds.
    pub(super) position: u64,
    pub(super) length: u64,
}

/// What the player goes on with by itself after a file.
struct Next {
    /// The number of that file.
    after: u64,
    /// The file to go on with, if there is one, and the number of its news.
    path: Option<PathBuf>,
    number: u64,
    /// Whether the player has gone on with it.
    playing: bool,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum State {
    Playing,
    Paused,
    /// It came to its end while the sound was fading out for a pause. Continuing goes on from there.
    PausedAtEnd,
    Stopped,
    /// It was played to its end.
    Ended,
    /// It could not be played, for this reason.
    Failed(String),
}

impl PlayerBar {
    /// The bar of a window and its playlist, with the volume kept in the file `settings`.
    pub(super) fn new(
        settings: PathBuf,
        output: Output,
        custom_tags: &CustomTags,
        playlist: Rc<PlaylistPanel>,
    ) -> Rc<Self> {
        let play = control::<gtk::Button>("win.play-pause", "Play", "media-playback-start");
        let shuffle = control::<gtk::ToggleButton>(
            "win.shuffle",
            "Shuffle (Ctrl+U)",
            "media-playlist-shuffle",
        );
        let repeat = control::<gtk::ToggleButton>("win.repeat", "Repeat", "media-playlist-repeat");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        for button in [
            &control("win.previous", "Previous (Ctrl+B)", "media-skip-backward"),
            &play,
            &control("win.stop", "Stop (Ctrl+Shift+P)", "media-playback-stop"),
            &control("win.next", "Next (Ctrl+N)", "media-skip-forward"),
            shuffle.upcast_ref(),
            repeat.upcast_ref(),
        ] {
            buttons.append(button);
        }
        let text = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .label("Double-click a file to play it")
            .build();
        let digits = pango::AttrList::new();
        // Keeps them from moving as they change.
        digits.insert(pango::AttrFontFeatures::new("tnum=1"));
        let time = gtk::Label::builder().attributes(&digits).build();
        let level = gtk::Label::builder()
            .attributes(&digits)
            .width_chars(4)
            .xalign(1.0)
            .build();
        let volume = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, FULL, 5.0);
        volume.set_width_request(120);
        volume.set_round_digits(0);
        volume.set_value(stored_volume(&settings));
        volume.update_property(&[Property::Label("Volume")]);
        let icon = gtk::Image::new();
        let widget = gtk::Box::builder()
            .spacing(8)
            .margin_start(8)
            .margin_end(8)
            .margin_top(4)
            .margin_bottom(4)
            .build();
        widget.append(&buttons);
        widget.append(&text);
        widget.append(&time);
        widget.append(&icon);
        widget.append(&volume);
        widget.append(&level);
        widget.append(&playlist_button(&playlist.widget));

        let (news, mut received) = mpsc::unbounded();
        let player = Player::new(output, move |number, event| {
            // Nothing listens any more once the window has closed.
            let _ = news.unbounded_send((number, event));
        });
        let bar = Rc::new(Self {
            widget,
            playlist,
            button: play,
            shuffle,
            repeat,
            text,
            time,
            volume,
            level,
            icon,
            repeats: Cell::new(stored_repeat(&settings)),
            settings,
            player: RefCell::new(Some(player)),
            played: RefCell::default(),
            next: RefCell::default(),
            failures: Cell::default(),
            changed: OnceCell::new(),
        });
        bar.volume_changed();
        bar.show();
        bar.show_order();
        bar.connect(custom_tags);
        let weak = Rc::downgrade(&bar);
        glib::spawn_future_local(async move {
            while let Ok((number, event)) = received.recv().await
                && let Some(bar) = weak.upgrade()
            {
                bar.receive(number, event);
            }
        });
        bar
    }

    fn connect(self: &Rc<Self>, custom_tags: &CustomTags) {
        // The playlist has followed them by then.
        let weak = Rc::downgrade(self);
        custom_tags.connect(move |_| {
            let bar = weak.upgrade();
            bar.inspect(|bar| bar.show()).is_some()
        });
        let weak = Rc::downgrade(self);
        self.playlist.canvas.connect_row_activated(move |record| {
            if let Some(bar) = weak.upgrade() {
                bar.play_listed(record);
            }
        });
        let weak = Rc::downgrade(self);
        self.playlist.canvas.connect_grid_changed(move || {
            if let Some(bar) = weak.upgrade() {
                bar.prepare_next();
            }
        });
        let weak = Rc::downgrade(self);
        self.volume.connect_value_changed(move |_| {
            if let Some(bar) = weak.upgrade() {
                bar.volume_changed();
            }
        });
    }

    /// Have `changed` run after each change of what is played and how. It may still be going on.
    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        let first = self.changed.set(Box::new(changed)).is_ok();
        assert!(first, "only one can be told");
    }

    fn changed(&self) {
        if let Some(changed) = self.changed.get() {
            changed();
        }
    }

    /// Play a file from its start instead of the current one. The playlist stays where it is.
    pub(super) fn play(&self, song: &Song) {
        self.failures.set(0);
        self.start(song, false);
    }

    /// Play a song of the playlist, which goes on from there.
    fn play_listed(&self, record: RecordId) {
        self.failures.set(0);
        self.go(|playlist| {
            playlist.start(record);
            Some(record)
        });
    }

    /// Play the song that the playlist goes to, if there is one.
    fn go(&self, to: impl FnOnce(&mut Playlist) -> Option<RecordId>) -> bool {
        let song = self.playlist.go(to);
        if let Some(song) = &song {
            self.start(song, true);
        }
        song.is_some()
    }

    /// Pause or continue. If nothing is being played, play the file again, or the playlist: from
    /// where it is, or from its start if it is over.
    pub(super) fn toggle(&self) {
        self.failures.set(0);
        if self.is(&State::Playing) {
            self.pause(true);
        } else if self.is(&State::Paused) {
            self.pause(false);
        } else {
            let goes_on = self.is(&State::PausedAtEnd) && self.finish();
            if !goes_on && !self.resume() {
                self.play_again();
            }
        }
    }

    fn is(&self, state: &State) -> bool {
        let played = self.played.borrow();
        played.as_ref().is_some_and(|played| played.state == *state)
    }

    fn pause(&self, pause: bool) {
        if let Some(player) = &*self.player.borrow() {
            player.pause(pause);
        }
        if let Some(played) = self.played.borrow_mut().as_mut() {
            played.state = if pause { State::Paused } else { State::Playing };
        }
        self.show();
    }

    fn play_again(&self) {
        // Taken in a statement of its own, as playing sets it.
        let played = self.played.take();
        if let Some(played) = played {
            self.restart(played);
        }
    }

    /// Go on after the end of a file: with the same one if it repeats, or else with the playlist.
    /// Returns `false` if nothing is left to play.
    fn finish(&self) -> bool {
        self.failures.set(0);
        if let Some(played) = self.played.borrow_mut().as_mut() {
            played.state = State::Ended;
            played.position = 0;
        }
        if self.repeats.get() == Repeat::Song {
            self.play_again();
            return true;
        }
        let goes_on = self.go_on();
        if !goes_on {
            self.show();
        }
        goes_on
    }

    /// Tell the player what follows the file that it plays, unless it knows that already.
    fn prepare_next(&self) {
        let after = match &*self.played.borrow() {
            Some(played) if matches!(played.state, State::Playing | State::Paused) => played.number,
            _ => return,
        };
        let path = self.following();
        let mut next = self.next.borrow_mut();
        let known = next.as_ref().filter(|next| next.after == after);
        if known.and_then(|next| next.path.as_ref()) == path.as_ref() {
            return;
        }
        if let Some(player) = &*self.player.borrow() {
            *next = Some(Next {
                after,
                number: player.set_next(after, path.clone()),
                path,
                playing: false,
            });
        }
    }

    /// The path of what [`finish`](Self::finish) goes on with.
    fn following(&self) -> Option<PathBuf> {
        if self.repeats.get() == Repeat::Song {
            return self
                .played
                .borrow()
                .as_ref()
                .map(|played| played.song.path());
        }
        let repeats = self.repeats_playlist();
        self.playlist
            .read(|playlist| Some(playlist.song(playlist.next(repeats)?).path()))
    }

    /// The player has gone on by itself, with the file that has this number.
    fn follow_on(&self, number: u64) {
        let paused = self.is(&State::Paused);
        let current = self.played.borrow().as_ref().map(|played| played.number);
        if current > Some(number) || !(paused || self.is(&State::Playing)) {
            // Something else was asked for meanwhile.
            return;
        }
        if let Some(next) = &mut *self.next.borrow_mut() {
            // Otherwise it could not be told of a change in time.
            next.playing = next.number == number;
        }
        if !self.finish() {
            if let Some(player) = &*self.player.borrow() {
                player.stop();
            }
        } else if paused {
            self.pause(true);
        }
    }

    /// Go on with the playlist where it is, or from its start if it is over. Returns `false` if
    /// the file that was played last is to be played again, as it was not one of its songs.
    fn resume(&self) -> bool {
        let (other, over) = self
            .played
            .borrow()
            .as_ref()
            .map_or((false, false), |played| {
                let stopped = played.state == State::Stopped;
                (!played.listed && !stopped, played.state == State::Ended)
            });
        if other {
            return false;
        }
        !over && self.go(Playlist::restart) || self.go(|playlist| playlist.advance(true))
    }

    /// Play the next song of the playlist, if there is one.
    fn go_on(&self) -> bool {
        self.go(|playlist| playlist.advance(self.repeats_playlist()))
    }

    /// Play the next song of the playlist.
    pub(super) fn next(&self) {
        self.failures.set(0);
        self.go_on();
    }

    /// Play the song before the current one, or the one that another file interrupted.
    pub(super) fn previous(&self) {
        self.failures.set(0);
        if self.interrupted().is_some() {
            self.go(Playlist::restart);
        } else {
            self.go(|playlist| playlist.go_back(self.repeats_playlist()));
        }
    }

    /// The song of the playlist that another file took the place of.
    fn interrupted(&self) -> Option<RecordId> {
        let played = self.played.borrow();
        let other = played.as_ref().is_some_and(|played| !played.listed);
        self.playlist.current().filter(|_| other)
    }

    /// Stop playing, and have the playlist start over the next time.
    pub(super) fn stop(&self) {
        if let Some(player) = &*self.player.borrow() {
            player.stop();
        }
        if let Some(played) = self.played.borrow_mut().as_mut() {
            played.state = State::Stopped;
            played.position = 0;
        }
        self.playlist.stop();
        self.show();
    }

    /// Change what is repeated to the next of the choices.
    pub(super) fn change_repeat(&self) {
        self.repeats.set(self.repeats.get().after());
        self.prepare_next();
        self.show_order();
    }

    pub(super) fn repeats(&self) -> Repeat {
        self.repeats.get()
    }

    fn repeats_playlist(&self) -> bool {
        self.repeats.get() == Repeat::Playlist
    }

    /// Play the playlist in a random order, or in its own one again.
    pub(super) fn change_shuffle(&self) {
        let shuffled = self.playlist.read(Playlist::is_shuffled);
        self.playlist.set_shuffled(!shuffled);
        self.show_order();
    }

    /// Whether there is something to play or pause, something to stop, and a song to play before
    /// and after it.
    pub(super) fn offers(&self) -> [bool; 4] {
        let state = self.played.borrow();
        let state = state.as_ref().map(|played| &played.state);
        let interrupted = self.interrupted().is_some();
        let repeats = self.repeats_playlist();
        self.playlist.read(|playlist| {
            [
                state.is_some() || playlist.records() > 0,
                state.is_some_and(|state| *state != State::Stopped) || playlist.is_started(),
                interrupted || playlist.has_previous(repeats),
                playlist.has_next(repeats),
            ]
        })
    }

    /// The number of the file that was played last, which grows each time one is started.
    #[cfg(test)]
    pub(super) fn number(&self) -> u64 {
        let played = self.played.borrow();
        played.as_ref().map_or(0, |played| played.number)
    }

    /// What the player was told to go on with after the current file: its number and name.
    #[cfg(test)]
    pub(super) fn told(&self) -> Option<(u64, String)> {
        let next = self.next.borrow();
        let next = next.as_ref().filter(|next| next.after == self.number())?;
        let name = next.path.as_ref()?.file_name()?;
        Some((next.number, name.display().to_string()))
    }

    /// Take the new tags of a file, if it is the current one or in the playlist.
    pub(super) fn follow(&self, song: &Song) {
        self.follow_all(&[(song.path(), song.clone())]);
    }

    /// The same for the files that were at these paths and may have moved.
    pub(super) fn follow_all(&self, files: &[(PathBuf, Song)]) {
        self.playlist.follow(files);
        if let Some(played) = self.played.borrow_mut().as_mut()
            && let path = played.song.path()
            && let Some((_, song)) = files.iter().find(|(old, _)| *old == path)
            && (song.path() == path || !played.song.is_other_than(song))
        {
            played.song = song.clone();
        } else {
            return;
        }
        self.show();
    }

    /// Stop playing and keep the playlist and the settings, as the window closes.
    pub(super) fn close(&self) {
        self.player.take();
        self.playlist.close();
        let (volume, repeat) = (self.volume.value(), self.repeats.get());
        let path = &self.settings;
        if (volume.to_bits(), repeat) != (stored_volume(path).to_bits(), stored_repeat(path))
            && let Err(error) = store(path, volume, repeat)
        {
            eprintln!("Could not save the settings of the player: {error}");
        }
    }

    fn start(&self, song: &Song, listed: bool) {
        self.restart(Played {
            number: 0,
            listed,
            song: song.clone(),
            state: State::Playing,
            position: 0,
            length: seconds(&song.entry),
        });
    }

    /// Play a file from its start, unless the player has already gone on with it.
    fn restart(&self, played: Played) {
        if let Some(player) = &*self.player.borrow() {
            let path = played.song.path();
            let next = self.next.take();
            let next = next.filter(|next| next.playing && next.path.as_ref() == Some(&path));
            self.played.replace(Some(Played {
                number: next.map_or_else(|| player.play(path), |next| next.number),
                state: State::Playing,
                position: 0,
                ..played
            }));
        }
        self.prepare_next();
        self.show();
    }

    pub(super) fn receive(&self, number: u64, event: Event) {
        if event == Event::Follows {
            return self.follow_on(number);
        }
        let mut current = self.played.borrow_mut();
        let Some(played) = current.as_mut().filter(|played| played.number == number) else {
            return;
        };
        let paused = match played.state {
            State::Playing => false,
            State::Paused => true,
            // Earlier news can arrive after the file was stopped or given up.
            State::PausedAtEnd | State::Stopped | State::Ended | State::Failed(_) => return,
        };
        let mut goes_on = false;
        played.state = match event {
            Event::Length(length) => {
                played.length = length;
                self.changed();
                return self.show_time(played);
            }
            Event::Position(position) => {
                played.position = position;
                return self.show_time(played);
            }
            Event::Ended if paused => {
                // It was still heard while the sound faded out.
                played.state = State::PausedAtEnd;
                return;
            }
            Event::Follows => return,
            Event::Ended => {
                drop(current);
                self.finish();
                return;
            }
            Event::Unplayable(reason) => {
                // Any other file stays, so that the reason can be read.
                if played.listed {
                    self.playlist.fail(&reason);
                    self.failures.update(|failures| failures + 1);
                    let repeats = self.repeats.get() == Repeat::Song;
                    goes_on = !paused && !repeats && self.failures.get() < MAX_FAILURES;
                }
                State::Failed(reason)
            }
            Event::Failed(reason) => State::Failed(reason),
        };
        played.position = 0;
        drop(current);
        if !(goes_on && self.go_on()) {
            self.show();
        }
    }

    fn volume_changed(&self) {
        let volume = self.volume.value();
        if let Some(player) = &*self.player.borrow() {
            player.set_volume(volume);
        }
        self.icon.set_icon_name(Some(match volume {
            ..1.0 => "audio-volume-muted-symbolic",
            ..34.0 => "audio-volume-low-symbolic",
            ..67.0 => "audio-volume-medium-symbolic",
            _ => "audio-volume-high-symbolic",
        }));
        self.level.set_text(&format!("{volume:.0}%"));
        self.changed();
    }

    /// Use this stored gain for the file that plays and those after it.
    pub(super) fn set_replay_gain(&self, gain: ReplayGain) {
        if let Some(player) = &*self.player.borrow() {
            player.set_replay_gain(gain);
        }
    }

    /// Show whether the playlist is shuffled, and what is repeated.
    pub(super) fn show_order(&self) {
        let shuffled = self.playlist.read(Playlist::is_shuffled);
        self.shuffle.set_active(shuffled);
        let (what, icon) = match self.repeats.get() {
            Repeat::Nothing => ("off", "media-playlist-repeat-symbolic"),
            Repeat::Playlist => ("the playlist", "media-playlist-repeat-symbolic"),
            Repeat::Song => ("this song", "media-playlist-repeat-song-symbolic"),
        };
        self.repeat
            .set_active(self.repeats.get() != Repeat::Nothing);
        self.repeat.set_icon_name(icon);
        let label = format!("Repeat: {what}");
        self.repeat
            .set_tooltip_text(Some(&format!("{label} (Ctrl+L)")));
        self.repeat.update_property(&[Property::Label(&label)]);
        self.changed();
    }

    fn show(&self) {
        self.changed();
        let played = self.played.borrow();
        let playing = played
            .as_ref()
            .is_some_and(|played| played.state == State::Playing);
        let (label, icon) = if playing {
            ("Pause", "media-playback-pause-symbolic")
        } else {
            ("Play", "media-playback-start-symbolic")
        };
        self.button.set_icon_name(icon);
        self.button
            .set_tooltip_text(Some(&format!("{label} (Ctrl+P)")));
        self.button.update_property(&[Property::Label(label)]);
        let Some(played) = &*played else {
            return;
        };
        if let State::Failed(reason) = &played.state {
            let path = played.song.path();
            let name = path.file_name().unwrap_or_default().display();
            let text = format!("Could not play {name}: {reason}");
            self.text.set_text(&text);
            // The reason is at the end.
            self.text.set_ellipsize(pango::EllipsizeMode::Middle);
        } else {
            self.text
                .set_text(&played.song.entry.summary(&self.playlist.custom()));
            self.text.set_ellipsize(pango::EllipsizeMode::End);
        }
        self.show_time(played);
    }

    fn show_time(&self, played: &Played) {
        let mut time = clock(played.position);
        if played.length > 0 {
            time = format!("{time} / {}", clock(played.length));
        }
        self.time.set_text(&time);
    }
}

/// A button of the player for an action of the window.
fn control<B: IsA<gtk::Button> + Default>(action: &str, label: &str, icon: &str) -> B {
    let control = B::default();
    let button: &gtk::Button = control.upcast_ref();
    button.set_action_name(Some(action));
    button.set_icon_name(&format!("{icon}-symbolic"));
    button.set_tooltip_text(Some(label));
    // Clicking it keeps keyboard focus in the list.
    button.set_focus_on_click(false);
    button.set_has_frame(false);
    button.update_property(&[Property::Label(label)]);
    control
}

/// The button that shows and hides the playlist.
fn playlist_button(playlist: &gtk::Box) -> gtk::ToggleButton {
    let button = gtk::ToggleButton::builder()
        .icon_name("view-list-symbolic")
        .tooltip_text("Show the playlist")
        .focus_on_click(false)
        .has_frame(false)
        .build();
    button.update_property(&[Property::Label("Playlist")]);
    playlist
        .bind_property("visible", &button, "active")
        .bidirectional()
        .sync_create()
        .build();
    button
}

/// The length of a file in seconds, from its last read.
fn seconds(entry: &Entry) -> u64 {
    match &entry.content {
        Content::Readable(info) => info.duration_ms / 1000,
        Content::Unread | Content::Unreadable { .. } => 0,
    }
}

/// The volume the settings file has, or the files' own level.
fn stored_volume(path: &Path) -> f64 {
    match key_file::read(path).double(VOLUME.0, VOLUME.1) {
        Ok(volume) if volume.is_finite() => volume.clamp(0.0, FULL),
        _ => FULL,
    }
}

/// What the settings file has as what is repeated, or nothing.
fn stored_repeat(path: &Path) -> Repeat {
    let stored = key_file::read(path).string(REPEAT.0, REPEAT.1);
    let stored = stored.unwrap_or_default();
    let repeat = Repeat::ALL
        .into_iter()
        .find(|repeat| repeat.key() == stored);
    repeat.unwrap_or_default()
}

fn store(path: &Path, volume: f64, repeat: Repeat) -> Result<(), String> {
    key_file::change(path, |file| {
        file.set_double(VOLUME.0, VOLUME.1, volume);
        file.set_string(REPEAT.0, REPEAT.1, repeat.key());
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_settings_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/player.ini");
        let stored = || format!("{:.1}", stored_volume(&path));
        assert_eq!(stored(), "100.0", "without a file");
        store(&path, 35.0, Repeat::Song).unwrap();
        assert_eq!(stored(), "35.0");
        assert_eq!(stored_repeat(&path), Repeat::Song);
        for (text, volume) in [
            ("[Player]\nvolume=250\n", "100.0"),
            ("[Player]\nvolume=-1\n", "0.0"),
            ("[Player]\nvolume=nan\n", "100.0"),
            ("loud", "100.0"),
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(stored(), volume, "{text}");
        }
    }
}
