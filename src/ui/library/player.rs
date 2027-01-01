//! The player bar at the bottom: what is played, for how long, and how loud.
//!
//! It has one file at a time, which it keeps after the end so that it can be played again. After
//! each file comes the next song of the playlist, whether that file was one of its songs or not,
//! unless the file repeats. The player learns early what comes next, so that it can go on without
//! a gap or with a crossfade.

mod controls;
mod fields;
mod flexible;
mod keys;
mod recording;
mod yielding;

use std::{
    cell::{Cell, RefCell},
    ops::Deref,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use futures_channel::mpsc;
use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::{
    disc,
    folder::clock,
    grid::{RecordId, Source},
    library::{Playing, Playlist, Song},
    player::{
        Chapter, Closed, Contents, DiscMenu, Event, Output, Playable, Player, ReplayGain, Sight,
        Spectrum,
    },
    tags::{Field as TagField, SEPARATOR},
    tr, tr_count, tr_in,
    visualizer::Style,
};

use controls::Controls;
use fields::Field;
use recording::Recording;
#[cfg(test)]
pub(super) use yielding::Yielding;

use super::{
    super::{custom_tags::CustomTags, icons::Icon, key_file, settings::Crossfade},
    artwork::Artwork,
    equalizer::Equalizing,
    marks::Marks,
    now_playing::{NowPlaying, Place, brief},
    playlist::PlaylistPanel,
    save_later::SaveLater,
    video::{Shown, Video, Wish},
};

/// Where the settings file has what is [`Kept`].
const GROUP: &str = "Player";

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

/// What the visualizer shows while nothing is played.
const NOTHING: Shown = Shown {
    sight: Sight::Nothing,
    position: Duration::ZERO,
    paused: false,
};

/// How long a file may take to open until the player says so.
const PATIENCE: Duration = Duration::from_secs(1);

pub(super) struct PlayerBar {
    this: Weak<Self>,
    pub(super) controls: Controls,
    pub(super) artwork: Rc<Artwork>,
    pub(super) playlist: Rc<PlaylistPanel>,
    pub(super) now_playing: NowPlaying,
    pub(super) video: Rc<Video>,
    /// What the visualizer shows.
    spectrum: RefCell<Spectrum>,
    /// The chapters that have a mark on the track.
    chapters: RefCell<Vec<Duration>>,
    /// When another song in the same recording begins or ends.
    boundary: Cell<Option<glib::SourceId>>,
    /// Whether nothing is heard, whatever the volume is.
    muted: Cell<bool>,
    /// The position previewed on the seek track while the pointer holds it.
    sought: Cell<Option<Duration>>,
    /// The number of the file that a pointer button was pressed on the seek track for. It goes to
    /// the place when the button is let go, unless another file has started meanwhile.
    held: Cell<Option<u64>>,
    /// The file that keeps what is [`Kept`].
    settings: PathBuf,
    save: Rc<SaveLater>,
    /// Plays the files until the window closes.
    player: RefCell<Option<Player>>,
    pub(super) played: RefCell<Option<Played>>,
    pub(super) equalizing: Rc<Equalizing>,
    /// The hearts and stars that are being saved.
    pub(super) marks: Marks,
    repeats: Cell<Repeat>,
    /// Whether a song goes over into the next one, and how it does then.
    crossfades: Cell<bool>,
    overlap: Cell<Crossfade>,
    /// What the player was last told to go on with.
    next: RefCell<Option<Next>>,
    /// How many songs in a row could not be played.
    failures: Cell<u32>,
    /// Where the next file that is started begins.
    from: Cell<Duration>,
    /// Told after each change of what is played and how.
    changed: RefCell<Vec<Box<dyn Fn()>>>,
    jumped: RefCell<Vec<Jumped>>,
}

type Jumped = Box<dyn Fn(Duration)>;

/// The file played last.
pub(super) struct Played {
    /// The number of its news, which grows with each file that is started.
    pub(super) number: u64,
    /// Whether it was played as a song of the playlist.
    listed: bool,
    pub(super) song: Song,
    recording: Recording,
    pub(super) state: State,
    /// The last known position, and since when the file has been going on from there.
    position: Duration,
    since: Option<Instant>,
    /// Where it was asked to go last, and when. The player takes a moment to get there.
    going: Cell<Option<(Duration, Instant)>>,
    pub(super) length: Duration,
    seekable: bool,
    /// When the player was asked to open the file, a title or a menu.
    asked: Instant,
    /// What it has, once the player has opened it.
    contents: Option<Contents>,
    /// The clock stays at the confirmed destination of a paused seek until playback resumes.
    paused_seek: bool,
}

impl Played {
    pub(super) fn menu(&self) -> DiscMenu {
        self.contents
            .as_ref()
            .map_or(DiscMenu::Unavailable, |c| c.menu)
    }

    fn menu_open_or_opening(&self) -> bool {
        matches!(self.menu(), DiscMenu::Opening | DiscMenu::Shown)
    }

    pub(super) fn can_seek(&self) -> bool {
        self.seekable
            && !self.length.is_zero()
            && self.in_progress()
            && !self.menu_open_or_opening()
    }

    fn in_progress(&self) -> bool {
        matches!(self.state, State::Playing | State::Paused)
    }

    /// Whether it is still being opened after some time, such as from a disc in a drive.
    fn opens_slowly(&self) -> bool {
        self.in_progress()
            && (self.contents.is_none() || self.menu() == DiscMenu::Opening)
            && self.asked.elapsed() >= PATIENCE
    }

    /// Where it is by now. The player only tells it once a second.
    pub(super) fn position(&self) -> Duration {
        if self.menu_open_or_opening() {
            return Duration::ZERO;
        }
        let since = self.since.filter(|_| self.state == State::Playing);
        self.position + since.map_or(Duration::ZERO, |since| since.elapsed())
    }

    /// Where it is, or will be in a moment, so that keys pressed quickly one after another add up.
    fn destination(&self) -> Duration {
        let going = self.going.get();
        going
            .filter(|(_, asked)| asked.elapsed() < PATIENCE)
            .map_or_else(|| self.position(), |(position, _)| position)
    }

    fn set_position(&mut self, position: Duration) {
        self.position = position;
        self.since = Some(Instant::now());
    }
}

/// What the player goes on with by itself after a file.
struct Next {
    /// The number of that file.
    after: u64,
    /// The file to go on with, if there is one, and the number of its news.
    file: Option<Playable>,
    number: u64,
    /// For how long both are to be heard, if they are.
    crossfade: Option<Duration>,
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
        let controls = Controls::new();
        let kept = Kept::read(&settings);
        controls.volume.set_value(kept.volume);
        controls.text.say(tr!("Double-click a file to play it"));
        let artwork = Artwork::new();
        artwork.show_in(&controls.cover);
        let now_playing = NowPlaying::new();
        artwork.show_in(&now_playing.cover);
        let (news, mut received) = mpsc::unbounded();
        let video = Video::new(output, controls.picture.clone());
        let player = Player::new(output, move |number, event| {
            // Nothing listens any more once the window has closed.
            let _ = news.unbounded_send((number, event));
        });
        let bar = Rc::new_cyclic(|this| Self {
            this: this.clone(),
            controls,
            artwork,
            playlist,
            now_playing,
            video,
            equalizing: Equalizing::new(&settings),
            spectrum: RefCell::default(),
            chapters: RefCell::default(),
            boundary: Cell::default(),
            muted: Cell::default(),
            sought: Cell::default(),
            held: Cell::default(),
            repeats: Cell::new(kept.repeat),
            crossfades: Cell::new(kept.crossfade),
            overlap: Cell::default(),
            settings,
            save: SaveLater::new(this, Self::store),
            player: RefCell::new(Some(player)),
            played: RefCell::default(),
            marks: Marks::default(),
            next: RefCell::default(),
            failures: Cell::default(),
            from: Cell::default(),
            changed: RefCell::default(),
            jumped: RefCell::default(),
        });
        bar.volume_changed();
        bar.show();
        bar.show_order();
        bar.equalize();
        bar.connect(custom_tags);
        bar.connect_visualizer();
        let weak = Rc::downgrade(&bar);
        bar.now_playing.lyrics.connect_chosen(move |position| {
            if let Some(bar) = weak.upgrade()
                && let Some(played) = &*bar.played.borrow()
            {
                bar.seek_to(played.recording.start() + position);
            }
        });
        bar.video.set_open(kept.video, kept.visualizer);
        bar.video.set_style(kept.style);
        bar.video.keep_changes(&bar.save);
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
        let weak = Rc::downgrade(self);
        self.equalizing.connect(move || {
            if let Some(bar) = weak.upgrade() {
                bar.equalize();
                bar.save.later();
            }
        });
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
                bar.show_place();
            }
        });
        let weak = Rc::downgrade(self);
        self.volume.connect_value_changed(move |_| {
            if let Some(bar) = weak.upgrade() {
                bar.muted.set(false);
                bar.volume_changed();
                bar.save.later();
            }
        });
        let weak = Rc::downgrade(self);
        self.seek.connect_change_value(move |seek, _, to| {
            if let Some(bar) = weak.upgrade() {
                let to = to.clamp(0.0, seek.adjustment().upper());
                let to = to.round().min(seek.adjustment().upper());
                if let Ok(position) = Duration::try_from_secs_f64(to)
                    && bar.seek_to(position)
                {
                    return glib::Propagation::Proceed;
                }
            }
            glib::Propagation::Stop
        });
        let weak = Rc::downgrade(self);
        self.video.connect_asked(move |wish| {
            if let Some(bar) = weak.upgrade() {
                bar.grant(wish);
            }
        });
        // The track itself takes the clicks, and does not say when one is over.
        let pointer = gtk::EventControllerLegacy::new();
        pointer.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(self);
        pointer.connect_event(move |_, event| {
            use gtk::gdk::EventType::{
                ButtonPress, ButtonRelease, TouchBegin, TouchCancel, TouchEnd,
            };
            if let Some(bar) = weak.upgrade() {
                match event.event_type() {
                    ButtonPress | TouchBegin => bar.hold(),
                    ButtonRelease | TouchEnd | TouchCancel => bar.let_go(),
                    _ => {}
                }
            }
            glib::Propagation::Proceed
        });
        self.seek.add_controller(pointer);
    }

    /// Go to this second of the file that plays, once the pointer lets go of the track. Return
    /// whether that is possible.
    pub(super) fn seek_to(&self, position: Duration) -> bool {
        let current = self.played.borrow();
        let Some(played) = current.as_ref().filter(|played| played.in_progress()) else {
            return false;
        };
        if played.menu_open_or_opening() {
            return false;
        }
        match self.held.get() {
            Some(number) if number != played.number => return false,
            Some(_) => self.sought.set(Some(position)),
            None => {
                played.going.set(Some((position, Instant::now())));
                self.jump(played.number, position);
            }
        }
        self.show_position(played.length, position);
        true
    }

    /// A pointer button was pressed on the track.
    pub(super) fn hold(&self) {
        self.held.set(Some(self.number()));
    }

    pub(super) fn let_go(&self) {
        let position = self.sought.take();
        if self.held.take() == Some(self.number())
            && let Some(position) = position
        {
            self.jump(self.number(), position);
        }
    }

    pub(super) fn jump(&self, number: u64, position: Duration) {
        if let Some(player) = &*self.player.borrow() {
            player.seek(number, position);
        }
    }

    /// Go this far forward or back in the file that plays.
    fn jump_by(&self, far: Duration, forward: bool) {
        let to = self.played.borrow().as_ref().map(|played| {
            let position = played.destination();
            if forward {
                (position + far).min(played.length)
            } else {
                position.saturating_sub(far)
            }
        });
        if let Some(to) = to {
            self.seek_to(to);
        }
    }

    /// Do what the user wants of the video that plays.
    fn grant(&self, wish: Wish) {
        match wish {
            Wish::OpenMenu => {
                let current = self.played.borrow();
                let Some(played) = current
                    .as_ref()
                    .filter(|p| p.in_progress() && p.menu() != DiscMenu::Unavailable)
                else {
                    return;
                };
                let number = played.number;
                let resume = played.state == State::Paused;
                drop(current);
                // A disc can also return to a menu on its own. Only take focus on request.
                self.video.area.grab_focus();
                if resume {
                    self.pause(false);
                }
                if let Some(player) = &*self.player.borrow() {
                    player.open_menu(number);
                }
            }
            Wish::Navigate(action) => {
                if let Some(player) = &*self.player.borrow() {
                    player.navigate(self.number(), action);
                }
            }
            Wish::GoBy(far, forward) => self.jump_by(far, forward),
            Wish::GoTo(position) => {
                self.seek_to(position);
            }
            Wish::Title(title) => {
                let mut played = self.played.borrow_mut();
                let played = played.as_mut().filter(|played| played.in_progress());
                if let (Some(player), Some(played)) = (&*self.player.borrow(), played) {
                    player.choose_title(played.number, title);
                    played.asked = Instant::now();
                    played.contents = None;
                    self.show_song(played);
                    self.await_opening();
                }
            }
            Wish::Choose(kind, track) => {
                if let Some(player) = &*self.player.borrow() {
                    player.choose(self.number(), kind, track);
                }
            }
        }
    }

    /// Have a place for the picture, if a file can have one.
    fn prepare_video(&self, player: &Player, file: &Playable) {
        if file.video {
            self.video.prepare(player);
        }
    }

    pub(super) fn connect_jumped(&self, jumped: impl Fn(Duration) + 'static) {
        self.jumped.borrow_mut().push(Box::new(jumped));
    }

    /// Have nothing heard, or the volume that is set.
    pub(super) fn change_mute(&self) {
        self.muted.set(!self.muted.get());
        self.volume_changed();
    }

    /// Set the volume in percent, and have it heard unless it is silence.
    pub(super) fn set_volume(&self, volume: f64) {
        self.volume.set_value(volume);
        // The slider says nothing if it was there already.
        if self.muted.get() && self.volume.value() > 0.0 {
            self.change_mute();
        }
    }

    /// What is heard of the files' own level, in percent.
    pub(super) fn heard(&self) -> f64 {
        if self.muted.get() {
            0.0
        } else {
            self.volume.value()
        }
    }

    /// Have `changed` run after each change of what is played and how. It may still be going on.
    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.changed.borrow_mut().push(Box::new(changed));
    }

    fn changed(&self) {
        for changed in &*self.changed.borrow() {
            changed();
        }
    }

    /// Play a file from its start instead of the current one. The playlist stays where it is.
    pub(super) fn play(&self, song: &Song) {
        self.failures.set(0);
        self.start(song, false);
    }

    /// Play a file from this place on. If it is the current one, that goes there.
    pub(super) fn play_from(&self, file: &Song, position: Duration) {
        if self.place_in(&file.path()).is_some() && self.seek_to(position) {
            if self.is(&State::Paused) {
                self.toggle();
            }
            return;
        }
        self.failures.set(0);
        self.from.set(position);
        self.start(file, false);
    }

    /// Go to this place in a file if all of it is being played.
    pub(super) fn go_to(&self, file: &Path, position: Duration) {
        if self.place_in(file).is_some() {
            self.seek_to(position);
        }
    }

    /// Where a file is now if all of it is being played, and whether it is paused there. It is
    /// nowhere until it is open, which is also when the player can go to other places.
    pub(super) fn place_in(&self, file: &Path) -> Option<(Duration, bool)> {
        let played = self.played.borrow();
        let played = played.as_ref().filter(|played| played.can_seek())?;
        let whole = played.song.is_file() && played.song.path() == file;
        whole.then(|| (played.position(), played.state == State::Paused))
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

    pub(super) fn is(&self, state: &State) -> bool {
        let played = self.played.borrow();
        played.as_ref().is_some_and(|played| played.state == *state)
    }

    /// The file that is played, or that playing was paused in.
    pub(super) fn playing(&self) -> Option<Playing> {
        let played = self.played.borrow();
        let played = played.as_ref()?;
        let song = match played.state {
            State::Playing | State::Paused | State::PausedAtEnd => &played.song,
            State::Stopped | State::Ended | State::Failed(_) => return None,
        };
        Some(Playing {
            path: song.path(),
            number: song.entry.number(),
            listed: self.playlist.read(|playlist| playlist.contains_song(song)),
        })
    }

    fn pause(&self, pause: bool) {
        if let Some(player) = &*self.player.borrow() {
            player.pause(pause);
        }
        if let Some(played) = self.played.borrow_mut().as_mut() {
            if played.since.is_some() {
                played.set_position(played.position());
            }
            played.state = if pause { State::Paused } else { State::Playing };
            played.paused_seek = false;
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
            played.position = Duration::ZERO;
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
        let song = self.following();
        let crossfade = song.as_ref().and_then(|song| self.crossfade_into(song));
        let file = song.map(|song| self.playable(&song));
        let mut next = self.next.borrow_mut();
        let known = next.as_ref().filter(|next| next.after == after);
        let known = known.map(|next| (&next.file, next.crossfade));
        if known.unwrap_or((&None, None)) == (&file, crossfade) {
            return;
        }
        if let Some(player) = &*self.player.borrow() {
            if let Some(file) = &file {
                self.prepare_video(player, file);
            }
            *next = Some(Next {
                after,
                number: player.set_next(after, file.clone(), crossfade),
                file,
                crossfade,
                playing: false,
            });
        }
    }

    pub(super) fn playable(&self, song: &Song) -> Playable {
        self.playlist
            .read(|playlist| song.playable(playlist.custom()))
    }

    /// What [`finish`](Self::finish) goes on with.
    fn following(&self) -> Option<Song> {
        if self.repeats.get() == Repeat::Song {
            let played = self.played.borrow();
            return played.as_ref().map(|played| played.song.clone());
        }
        let repeats = self.repeats_playlist();
        self.playlist
            .read(|playlist| Some(playlist.song(playlist.next(repeats)?).clone()))
    }

    /// For how long the current song is to be heard together with the next one, if it is. A song
    /// does not go over into itself, and only goes over into the next one of its album if the user
    /// wants that.
    fn crossfade_into(&self, next: &Song) -> Option<Duration> {
        if !self.crossfades.get() {
            return None;
        }
        let crossfade = self.overlap.get();
        let played = self.played.borrow();
        let song = &played.as_ref()?.song;
        let joined = || song.leads_into(next, &self.playlist.custom());
        let same = song.path() == next.path() && song.entry.number() == next.entry.number();
        let wanted = !same && (crossfade.albums || !joined());
        wanted.then(|| Duration::from_secs(crossfade.seconds.into()))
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

    /// Play the song before the current one, or the one that another file interrupted. Return
    /// whether there is one.
    pub(super) fn previous(&self) -> bool {
        self.failures.set(0);
        if self.interrupted().is_some() {
            self.go(Playlist::restart)
        } else {
            self.go(|playlist| playlist.go_back(self.repeats_playlist()))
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
            played.position = Duration::ZERO;
        }
        self.playlist.stop();
        self.show();
    }

    /// Change what is repeated to the next of the choices.
    pub(super) fn change_repeat(&self) {
        self.repeats.set(self.repeats.get().after());
        self.save.later();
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

    /// Have songs go over into each other, or not any more.
    pub(super) fn change_crossfade(&self) {
        self.crossfades.set(!self.crossfades.get());
        self.save.later();
        self.prepare_next();
        self.show_order();
    }

    /// Have the visualizer look at the sound while it can be seen, and only then.
    fn connect_visualizer(self: &Rc<Self>) {
        let visualizer = &self.video.visualizer;
        let weak = Rc::downgrade(self);
        visualizer.connect_look(move || {
            let shown = weak.upgrade().map(|bar| bar.sound());
            shown.unwrap_or(NOTHING)
        });
        let weak = Rc::downgrade(self);
        visualizer.connect_unmap(move |_| {
            if let Some(bar) = weak.upgrade() {
                bar.spectrum.borrow().stop();
            }
        });
    }

    /// What the visualizer is to show now.
    fn sound(&self) -> Shown {
        let played = self.played.borrow();
        let Some(played) = played.as_ref().filter(|played| played.in_progress()) else {
            self.spectrum.borrow().stop();
            return NOTHING;
        };
        let sight = if played.contents.is_some() {
            let mut spectrum = self.spectrum.borrow_mut();
            let within = played.song.entry.within.as_ref();
            let start = within.map_or(Duration::ZERO, |within| within.song.part.start);
            spectrum.at(&played.song.path(), start + played.position())
        } else {
            // It can still turn out to be a video, or not to be there. The one before it is not to
            // stay open meanwhile.
            self.spectrum.borrow().stop();
            Sight::Soon
        };
        Shown {
            sight,
            position: played.position(),
            paused: played.state != State::Playing,
        }
    }

    /// Use these settings from the current song on.
    pub(super) fn set_crossfade(&self, crossfade: Crossfade) {
        self.overlap.set(crossfade);
        self.prepare_next();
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
    pub(super) fn number(&self) -> u64 {
        let played = self.played.borrow();
        played.as_ref().map_or(0, |played| played.number)
    }

    /// What the player was told to go on with after the current file: its number and name.
    #[cfg(test)]
    pub(super) fn told(&self) -> Option<(u64, String)> {
        let next = self.next.borrow();
        let next = next.as_ref().filter(|next| next.after == self.number())?;
        let name = next.file.as_ref()?.path.file_name()?;
        Some((next.number, name.display().to_string()))
    }

    /// The crossfade that it was told to go on with.
    #[cfg(test)]
    pub(super) fn crosses(&self) -> Option<Duration> {
        let next = self.next.borrow();
        next.as_ref()
            .filter(|next| next.after == self.number())?
            .crossfade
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
            let custom = self.playlist.custom();
            played.song = played.song.in_file(song, &custom);
            played.recording = Recording::of(&played.song, &custom);
        } else {
            return;
        }
        self.show();
    }

    /// Let go of the file that is played and of the next one if these are about to be deleted. A
    /// network drive keeps the folder of an open file. Returns whether the first was playing, and what
    /// tells that they are closed.
    pub(super) fn release(&self, deletes: impl Fn(&Path) -> bool) -> (bool, Option<Closed>) {
        let playing = self.is(&State::Playing);
        let plays = self.playing().is_some_and(|played| deletes(&played.path));
        let follows = match &*self.next.borrow() {
            Some(Next {
                file: Some(file), ..
            }) => deletes(&file.path),
            _ => false,
        };
        let player = self.player.borrow();
        let Some(player) = player.as_ref().filter(|_| plays || follows) else {
            return (false, None);
        };
        if plays {
            player.stop();
            if let Some(played) = self.played.borrow_mut().as_mut() {
                played.state = State::Stopped;
                played.position = Duration::ZERO;
            }
            self.show();
        } else {
            let _ = player.set_next(self.number(), None::<Playable>, None);
            self.next.replace(None);
        }
        let closed = player.closed();
        // It only has a file that is played, or was until now.
        let closed = if plays {
            self.spectrum.borrow().close_with(closed)
        } else {
            closed
        };
        (plays && playing, Some(closed))
    }

    /// Take files out of the playlist that are `gone` as the app has deleted them. If the song that
    /// it was [released](Self::release) from `goes_on`, the next one that is left is played, or the
    /// same one if it could not be deleted.
    pub(super) fn forget(&self, gone: impl Fn(&Path) -> bool, goes_on: bool) {
        self.playlist.forget(&gone);
        let played = self.played.borrow();
        let lost = played.as_ref().map(|played| gone(&played.song.path()));
        drop(played);
        if lost == Some(true) {
            if let Some(played) = self.played.borrow_mut().as_mut() {
                // Translators: The {reason} in “Could not play {name}: {reason}”.
                played.state = State::Failed(tr!("it was deleted").to_owned());
            }
            self.failures.set(0);
            if !(goes_on && self.go_on()) {
                self.show();
            }
        } else if goes_on {
            self.play_again();
        } else {
            self.prepare_next();
        }
    }

    /// Stop playing and keep the playlist and the settings, as the window closes.
    pub(super) fn close(&self) {
        self.artwork.clear();
        self.spectrum.take();
        self.player.take();
        self.playlist.close();
        self.equalizing.close();
        self.save.flush();
    }

    fn store(&self) {
        let kept = Kept {
            volume: self.volume.value(),
            repeat: self.repeats.get(),
            crossfade: self.crossfades.get(),
            video: self.video.watches(),
            visualizer: self.video.visualizes(),
            style: self.video.visualizer.style(),
        };
        let result = key_file::change(&self.settings, |file| {
            kept.store(file);
            self.equalizing.store(file);
        });
        if let Err(error) = result {
            eprintln!("Could not save the settings of the player: {error}");
        }
    }

    fn start(&self, song: &Song, listed: bool) {
        self.restart(Played {
            number: 0,
            listed,
            song: song.clone(),
            recording: Recording::of(song, &self.playlist.custom()),
            state: State::Playing,
            position: Duration::ZERO,
            since: None,
            going: Cell::default(),
            length: song.entry.length().unwrap_or_default(),
            seekable: false,
            asked: Instant::now(),
            contents: None,
            paused_seek: false,
        });
    }

    /// Show it if the file takes long to open.
    fn await_opening(&self) {
        let this = self.this.clone();
        glib::timeout_add_local_once(PATIENCE, move || {
            if let Some(bar) = this.upgrade()
                && let Some(played) = &*bar.played.borrow()
                && played.opens_slowly()
            {
                bar.show_song(played);
                if played.menu() == DiscMenu::Opening {
                    bar.video.reveal_player();
                }
            }
        });
    }

    /// Play a file from its start, unless the player has already gone on with it.
    fn restart(&self, played: Played) {
        if let Some(player) = &*self.player.borrow() {
            let from = self.from.take();
            let file = Playable {
                from,
                ..self.playable(&played.song)
            };
            self.prepare_video(player, &file);
            let next = self.next.take();
            let next = next.filter(|next| {
                let own = next
                    .file
                    .as_ref()
                    .filter(|_| next.playing && from.is_zero());
                own.is_some_and(|own| (&own.path, own.part) == (&file.path, file.part))
            });
            self.sought.set(None);
            self.played.replace(Some(Played {
                number: next.map_or_else(|| player.play(file), |next| next.number),
                state: State::Playing,
                position: from,
                since: None,
                going: Cell::default(),
                seekable: false,
                asked: Instant::now(),
                contents: None,
                paused_seek: false,
                ..played
            }));
            self.await_opening();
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
            Event::Opened(contents) => {
                self.opened(played, contents);
                drop(current);
                self.changed();
                return;
            }
            Event::NoMenu(reason) => {
                if let Some(contents) = &mut played.contents
                    && contents.menu == DiscMenu::Opening
                {
                    // The player is already going back to the main title.
                    contents.menu = DiscMenu::Available;
                }
                self.about.say(reason);
                self.video.reveal_player();
                return;
            }
            Event::Length(length, seekable) => {
                if (played.length, played.seekable) != (length, seekable) {
                    played.length = length;
                    played.seekable = seekable;
                    self.show_details(played);
                    drop(current);
                    self.show_time();
                    self.changed();
                }
                return;
            }
            Event::Position(position) => {
                // Buffering after a seek can still give mpv a clock behind the destination.
                if !played.paused_seek {
                    let position = if played.menu() == DiscMenu::Playing {
                        position
                    } else {
                        played.position.max(position)
                    };
                    played.set_position(position);
                    drop(current);
                    self.show_time();
                }
                return;
            }
            Event::Sought(position) => {
                played.set_position(position);
                played.paused_seek = paused;
                drop(current);
                self.show_time();
                for jumped in &*self.jumped.borrow() {
                    jumped(position);
                }
                return;
            }
            Event::Ended if paused => {
                // It was still heard while the sound faded out.
                played.state = State::PausedAtEnd;
                drop(current);
                self.show_time();
                self.changed();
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
        played.position = Duration::ZERO;
        drop(current);
        if !(goes_on && self.go_on()) {
            self.show();
        }
    }

    fn volume_changed(&self) {
        let volume = self.volume.value();
        if let Some(player) = &*self.player.borrow() {
            player.set_volume(self.heard());
        }
        let icon = match volume {
            _ if self.muted.get() => Icon::Muted,
            ..1.0 => Icon::Speaker(0),
            ..34.0 => Icon::Speaker(1),
            ..67.0 => Icon::Speaker(2),
            _ => Icon::Speaker(3),
        };
        icon.show_in(&self.mute);
        self.mute.set_tooltip_text(Some(if self.muted.get() {
            tr!("Unmute (Ctrl+M)")
        } else {
            tr!("Mute (Ctrl+M)")
        }));
        self.mute.set_active(self.muted.get());
        self.level.set_text(&format!("{volume:.0}%"));
        self.changed();
    }

    /// Have the player use the equalizer as it is set, and show whether it is turned on.
    pub(super) fn equalize(&self) {
        if let Some(player) = &*self.player.borrow() {
            player.set_equalizer(self.equalizing.heard());
        }
        let on = self.equalizing.is_enabled();
        let label = if on {
            tr!("Equalizer: {preset}", preset = self.equalizing.name())
        } else {
            tr!("Equalizer: off").to_owned()
        };
        self.equalizer.set_active(on);
        self.equalizer.set_tooltip_text(Some(&label));
        self.equalizer.update_property(&[Property::Label(&label)]);
    }

    /// Use this stored gain for the file that plays and those after it.
    pub(super) fn set_replay_gain(&self, gain: ReplayGain) {
        if let Some(player) = &*self.player.borrow() {
            player.set_replay_gain(gain);
        }
    }

    /// Show whether the playlist is shuffled, what is repeated and whether songs go over into each
    /// other.
    pub(super) fn show_order(&self) {
        let shuffled = self.playlist.read(Playlist::is_shuffled);
        self.shuffle.set_active(shuffled);
        let (label, icon) = match self.repeats.get() {
            Repeat::Nothing => (tr!("Repeat: off"), Icon::Repeat),
            Repeat::Playlist => (tr!("Repeat: the playlist"), Icon::Repeat),
            Repeat::Song => (tr!("Repeat: this file"), Icon::RepeatOne),
        };
        self.repeat
            .set_active(self.repeats.get() != Repeat::Nothing);
        icon.show_in(&self.repeat);
        self.repeat
            .set_tooltip_text(Some(&with_keys(label, "Ctrl+L")));
        self.repeat.update_property(&[Property::Label(label)]);
        self.crossfade.set_active(self.crossfades.get());
        let tip = tr_count!(
            "Crossfade: {seconds} second",
            "Crossfade: {seconds} seconds",
            seconds = self.overlap.get().seconds,
        );
        self.crossfade.set_tooltip_text(Some(&tip));
        self.changed();
    }

    fn show(&self) {
        self.changed();
        let played = self.played.borrow();
        let playing = played
            .as_ref()
            .is_some_and(|played| played.state == State::Playing);
        let (label, icon) = if playing {
            (tr_in!("command", "Pause"), Icon::Pause)
        } else {
            (tr_in!("command", "Play"), Icon::Play)
        };
        icon.show_in(&self.button);
        self.button
            .set_tooltip_text(Some(&with_keys(label, "Ctrl+P")));
        self.button.update_property(&[Property::Label(label)]);
        if let Some(played) = &*played {
            self.follow_song(played);
        }
        self.show_marks();
        let Some(played) = &*played else {
            return;
        };
        self.show_video(played);
        if played.in_progress() || played.state == State::PausedAtEnd {
            self.artwork.show(played.number, &played.song);
        } else {
            self.artwork.clear();
        }
        self.show_details(played);
        if let State::Failed(reason) = &played.state {
            let path = played.song.path();
            let name = disc::name(&path).display();
            self.text
                .say(&tr!("Could not play {name}: {reason}", name, reason));
            self.about.set(Vec::new());
        } else {
            self.show_song(played);
        }
        self.show_clock(played);
    }

    /// What is on screen can change within the same playlist entry.
    fn opened(&self, played: &mut Played, contents: Contents) {
        let slow = played.opens_slowly();
        let before = played.menu_open_or_opening();
        if contents.menu == DiscMenu::Opening {
            played.asked = Instant::now();
            self.await_opening();
        }
        played.contents = Some(contents);
        let menu = played.menu_open_or_opening();
        let changed = menu != before;
        if changed {
            if menu {
                played.length = Duration::ZERO;
                played.seekable = false;
            }
            self.show_details(played);
        }
        self.show_video(played);
        self.show_clock(played);
        // A late menu replaces the warning that it could not be opened.
        if slow || (changed && menu) {
            self.show_song(played);
        }
    }

    /// Have a place for the picture while a video plays. It stays until it is known whether the next
    /// file is one too.
    fn show_video(&self, played: &Played) {
        let over = matches!(
            played.state,
            State::Stopped | State::Ended | State::Failed(_)
        );
        let contents = played.contents.as_ref().filter(|_| !over);
        self.show_chapters(contents.map_or(&[], |contents| &contents.chapters));
        self.video
            .set_contents(contents.unwrap_or(&Contents::default()));
        if over || contents.is_some() {
            let picture = contents.is_some_and(|contents| contents.picture);
            let paused = played.state != State::Playing;
            self.video.follow(picture, paused);
        }
    }

    /// Mark where chapters start on the track.
    fn show_chapters(&self, chapters: &[Chapter]) {
        let starts = chapters.iter().map(|chapter| chapter.start);
        // The first one starts with the file.
        let starts: Vec<_> = starts.filter(|start| !start.is_zero()).collect();
        if *self.chapters.borrow() != starts {
            self.seek.clear_marks();
            for start in &starts {
                self.seek
                    .add_mark(start.as_secs_f64(), gtk::PositionType::Top, None);
            }
            self.chapters.replace(starts);
        }
    }

    /// Show the place of the song in the playlist after a change of that.
    fn show_place(&self) {
        if let Some(played) = &*self.played.borrow()
            && !matches!(played.state, State::Failed(_))
        {
            self.show_song(played);
        }
    }

    /// Show what the tags of the file say, and where it is in the playlist if it is played from
    /// there.
    fn show_song(&self, played: &Played) {
        let custom = self.playlist.custom();
        let song = played.heard();
        let entry = &song.entry;
        let text = |field| {
            if custom.hidden(field) {
                return String::new();
            }
            let text = entry.values(field, &custom).join(SEPARATOR);
            brief(text.trim())
        };
        let mut line = Vec::new();
        let place = self.playlist.read(|playlist| {
            let current = playlist.current().filter(|_| played.listed)?;
            Some(format!("{}/{}", current.0 + 1, playlist.records()))
        });
        line.extend(place.map(|place| Field::new(2, place)));
        line.push(Field::new(1, text(TagField::Artist)));
        line.push(Field::new(0, brief(song.title(&custom).trim())));
        let album = text(TagField::Album);
        if !album.is_empty() {
            line.push(Field::new(3, album));
            let year = entry.year(TagField::ReleaseDate, &custom);
            line.extend(year.map(|year| Field::attached(4, format!("({year})"))));
        }
        line.retain(|field| !field.is_empty());
        self.text.set(line);
        if played.opens_slowly() {
            if let Some(contents) = &played.contents {
                let message = if contents.titles.is_empty() {
                    tr!("Waiting for the disc menu.")
                } else {
                    // Translators: “Titles” is the list in the menu of the Video panel.
                    tr!("Waiting for the disc menu. You can play a video under Titles.")
                };
                return self.about.say(message);
            }
            return self.about.set(vec![Field::new(0, tr!("Opening…"))]);
        }

        let mut about = vec![Field::new(0, text(TagField::Genre))];
        if let Some(info) = entry.content.info() {
            let bitrate = info.bitrate_kbps;
            about.extend(bitrate.map(|rate| Field::new(1, tr!("{rate} kbit/s", rate))));
            about.push(Field::new(2, info.format.label()));
        }
        about.retain(|field| !field.is_empty());
        self.about.set(about);
    }

    fn show_details(&self, played: &Played) {
        let custom = self.playlist.custom();
        let length = (!played.menu_open_or_opening())
            .then(|| played.recording.length(played.length).as_secs());
        self.now_playing
            .show(played.number, played.heard(), &custom, length);
    }

    fn show_time(&self) {
        let current = self.played.borrow();
        let Some(played) = &*current else {
            return;
        };
        if self.follow_song(played) {
            self.show_marks();
            self.show_details(played);
            self.show_song(played);
            self.changed();
        }
        self.show_clock(played);
    }

    fn show_clock(&self, played: &Played) {
        let menu = played.in_progress() && played.menu_open_or_opening();
        let active = played.in_progress() && !menu && played.length.as_secs() > 0;
        if self.seek.is_sensitive() != active {
            self.seek.set_sensitive(active);
        }
        if !active {
            // This ends a drag, and the track is not told when the button is let go.
            self.held.set(None);
            self.sought.set(None);
        }
        if menu {
            self.seek.set_value(0.0);
            self.time.set_text("");
            self.now_playing.lyrics.follow(None);
            return;
        }
        let position = self.sought.get().unwrap_or(played.position);
        self.show_position(played.length, position);
        let place = Place {
            position: self
                .sought
                .get()
                .unwrap_or_else(|| played.position())
                .saturating_sub(played.recording.start()),
            // A file that is still being opened stays where it is.
            moves: played.state == State::Playing
                && played.since.is_some()
                && self.sought.get().is_none(),
        };
        let heard = played.in_progress() || played.state == State::PausedAtEnd;
        self.now_playing.lyrics.follow(heard.then_some(place));
    }

    fn show_position(&self, length: Duration, position: Duration) {
        let mut time = clock(position.as_secs());
        if length.as_secs() > 0 {
            time = format!("{time} / {}", clock(length.as_secs()));
        }
        if self.time.text() != time {
            self.time.set_text(&time);
        }
        let length = length.max(Duration::from_secs(1)).as_secs_f64();
        if self.seek.adjustment().upper().to_bits() != length.to_bits() {
            self.seek.set_range(0.0, length);
        }
        self.seek.set_value(position.as_secs_f64());
        self.video.set_position(position);
    }
}

impl Deref for PlayerBar {
    type Target = Controls;

    fn deref(&self) -> &Controls {
        &self.controls
    }
}

/// The tooltip of a button that has a shortcut.
fn with_keys(label: &str, keys: &str) -> String {
    tr!(
        // Translators: A tooltip with the shortcut of the button, as in “Play (Ctrl+P)”.
        "{command} ({keys})",
        command = label,
        keys
    )
}

/// What the settings file keeps of the player.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Kept {
    volume: f64,
    repeat: Repeat,
    /// Whether songs go over into each other.
    crossfade: bool,
    /// Whether the picture of videos is open, and the visualizer while none is played.
    video: bool,
    visualizer: bool,
    style: Style,
}

impl Kept {
    /// Without a file, the volume is the files' own level, videos are shown, and everything else is
    /// turned off.
    fn read(path: &Path) -> Self {
        let file = key_file::read(path);
        let volume = file.double(GROUP, "volume").ok();
        let repeat = file.string(GROUP, "repeat").unwrap_or_default();
        let is_on = |key, first| file.boolean(GROUP, key).unwrap_or(first);
        Self {
            volume: volume
                .filter(|volume| volume.is_finite())
                .map_or(FULL, |volume| volume.clamp(0.0, FULL)),
            repeat: Repeat::ALL
                .into_iter()
                .find(|known| known.key() == repeat)
                .unwrap_or_default(),
            crossfade: is_on("crossfade", false),
            video: is_on("video", true),
            visualizer: is_on("visualizer", false),
            style: Style::of(&file.string(GROUP, "style").unwrap_or_default()).unwrap_or_default(),
        }
    }

    fn store(&self, file: &glib::KeyFile) {
        file.set_double(GROUP, "volume", self.volume);
        file.set_string(GROUP, "repeat", self.repeat.key());
        file.set_boolean(GROUP, "crossfade", self.crossfade);
        file.set_boolean(GROUP, "video", self.video);
        file.set_boolean(GROUP, "visualizer", self.visualizer);
        file.set_string(GROUP, "style", self.style.key());
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn the_settings_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/player.ini");
        let first = Kept {
            volume: 100.0,
            repeat: Repeat::Nothing,
            crossfade: false,
            video: true,
            visualizer: false,
            style: Style::Bars,
        };
        assert_eq!(Kept::read(&path), first, "without a file");
        let kept = Kept {
            volume: 35.0,
            repeat: Repeat::Song,
            crossfade: true,
            video: false,
            visualizer: true,
            style: Style::Whirl,
        };
        key_file::change(&path, |file| kept.store(file)).unwrap();
        assert_eq!(Kept::read(&path), kept);
        for (text, volume) in [
            ("[Player]\nvolume=250\n", 100.0),
            ("[Player]\nvolume=-1\n", 0.0),
            ("[Player]\nvolume=nan\n", 100.0),
            ("loud", 100.0),
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(Kept::read(&path), Kept { volume, ..first }, "{text}");
        }
    }
}
