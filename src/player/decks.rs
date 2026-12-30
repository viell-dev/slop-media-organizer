//! Two players that take turns, so that a song can start while the one before it still plays.
//!
//! libmpv plays one file at a time. The second player only exists once a crossfade is wanted. It
//! opens the next song some time before it is needed, as that can take long on a network share, and
//! waits. Everything else is left to the player that has the current song, which also goes on
//! without a gap where no crossfade is wanted or possible.
//!
//! Videos have a player of their own, which takes the place of the one with the current song.

use std::{
    mem,
    sync::mpsc::Sender,
    thread,
    time::{Duration, Instant},
};

use libmpv2::Error;

use crate::disc::Disc;

use super::{
    BUFFER, CLOSE_TIME, Core, DiscAction, Engine, Event, FADE, Kind, MARGIN, Message, Output,
    Playable, Settings, Stage, reason,
};

/// How long before a crossfade the next song is opened.
const AHEAD: Duration = Duration::from_secs(10);

/// How long before the end of a song the next one is left to its player, if it is not open yet.
const PATIENCE: Duration = Duration::from_secs(1);

/// A shorter crossfade is none.
const SHORTEST: Duration = Duration::from_millis(500);

/// A crossfade is at most this part of either song.
pub(super) const PART: u32 = 3;

/// How much less than intended can be left of a song for its crossfade. The next song is prepared
/// for that length.
const LATE: Duration = Duration::from_millis(50);

/// How often to look whether something is over that says nothing about it, and at most.
const LOOK: Duration = Duration::from_millis(200);
const TICK: Duration = Duration::from_millis(10);

/// The song after the current one.
#[derive(Clone, Debug)]
pub(super) struct Next {
    /// The number that news about it have.
    pub number: u64,
    pub file: Playable,
    /// For how long both songs are to be heard.
    pub crossfade: Option<Duration>,
}

/// What the other player does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Nothing,
    /// It has the next song.
    Next,
    /// It has the song before the current one, which cannot be heard any more from this second on.
    Leaving(f64),
}

/// What is to be done for the next song.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    /// Nothing for that long, or until there is news.
    Wait(Option<Duration>),
    Open,
    /// Start it, with a crossfade of this length.
    Cross(Duration),
    /// Start it, as the current one is over.
    Start,
    /// The same with a file that is not open yet, as either of them is a video.
    Turn,
    /// Have the player of the current song go on with it.
    LeaveIt,
}

/// How far everything is for a crossfade of a length.
#[derive(Clone, Copy, Debug)]
struct Progress {
    wanted: Duration,
    /// How much of the current song is left, of how much. Nothing is if it is over.
    left: Option<Duration>,
    length: Option<Duration>,
    /// How long the next song is, once it is open.
    next: Option<Duration>,
    /// Whether the other player is still busy with the song before.
    busy: bool,
    /// Whether it has been told to open the next song.
    opening: bool,
}

impl Progress {
    fn step(self) -> Step {
        let Some(left) = self.left else {
            return if self.next.is_some() {
                Step::Start
            } else {
                Step::LeaveIt
            };
        };
        let longest = |song: Option<Duration>| song.map_or(self.wanted, |song| song / PART);
        let length = self
            .wanted
            .min(longest(self.length))
            .min(longest(self.next));
        if length < SHORTEST {
            return Step::LeaveIt;
        }
        // What changes the sound is heard that much later.
        let start = length + BUFFER;
        let before = left.saturating_sub(start);
        if before > AHEAD {
            return Step::Wait(Some(before.saturating_sub(AHEAD)));
        }
        if self.next.is_some() {
            let rest = left.saturating_sub(BUFFER);
            return if !before.is_zero() {
                Step::Wait(Some(before))
            } else if rest + LATE >= length {
                Step::Cross(length)
            } else if rest >= SHORTEST {
                Step::Cross(rest)
            } else {
                // The user went to a place that close to the end, which is heard as it is.
                Step::Wait(None)
            };
        }
        if left <= PATIENCE {
            Step::LeaveIt
        } else if self.busy {
            Step::Wait(Some(LOOK))
        } else if self.opening {
            Step::Wait(Some(left.saturating_sub(PATIENCE)))
        } else {
            Step::Open
        }
    }
}

pub(super) struct Decks {
    output: Output,
    wake: Sender<Message>,
    settings: Settings,
    paused: bool,
    /// The one with the current song. It starts with the first one.
    current: Option<Engine>,
    other: Option<Engine>,
    role: Role,
    /// The one for videos while the current one is for songs, or the other way round.
    spare: Option<Engine>,
    /// What the one for videos is to start with.
    screen: Option<Core>,
    /// The song to go on with by a crossfade, or a file that needs the spare player.
    next: Option<Next>,
}

impl Decks {
    pub fn new(output: Output, wake: Sender<Message>) -> Self {
        Self {
            output,
            wake,
            settings: Settings::default(),
            paused: false,
            current: None,
            other: None,
            role: Role::Nothing,
            spare: None,
            screen: None,
            next: None,
        }
    }

    pub fn set_screen(&mut self, screen: Core) {
        self.screen = Some(screen);
        self.spare.take_if(|spare| spare.video);
    }

    /// The number of the current song.
    pub fn number(&self) -> Option<u64> {
        self.current.as_ref().map(|engine| engine.number)
    }

    fn start_engine(&mut self, video: bool) -> Result<Engine, Error> {
        let core = match self.screen.take_if(|_| video) {
            Some(screen) => screen,
            None => Core::sound(self.output)?,
        };
        let wake = self.wake.clone();
        Engine::start(core, video, self.settings, wake)
    }

    /// Have the player of this kind play a file, or wait at its start if playing is paused. No
    /// player may have one.
    fn begin(
        &mut self,
        number: u64,
        file: Playable,
        send: &impl Fn(u64, Event),
    ) -> Result<(), Error> {
        let video = file.video;
        let disc = if video {
            Disc::at(&file.path).ok().flatten()
        } else {
            None
        };
        if let Some(obstacle) = disc.as_ref().and_then(Disc::obstacle) {
            send(number, Event::Unplayable(obstacle.to_owned()));
            return Ok(());
        }
        let fits = |engine: &Engine| engine.video == video;
        if !self.current.as_ref().is_some_and(fits) {
            mem::swap(&mut self.current, &mut self.spare);
        }
        if self.current.is_none() {
            let started = self.start_engine(video);
            if let Err(error) = &started {
                send(number, Event::Failed(reason(error)));
            }
            self.current = Some(started?);
        }
        let paused = self.paused;
        self.current.as_mut().map_or(Ok(()), |current| {
            current.disc = disc;
            current.play(number, file, paused)
        })
    }

    /// The players that can be heard.
    fn heard(&self) -> impl Iterator<Item = &Engine> {
        let leaving = matches!(self.role, Role::Leaving(_));
        let other = self.other.as_ref().filter(|_| leaving);
        self.current.iter().chain(other)
    }

    /// Wait until the sound has gone down to silence, if there is any. The next file has its own
    /// level again.
    fn fade_out(&self) {
        let fading = self.heard().filter(|engine| engine.fade_out()).count();
        if fading > 0 {
            thread::sleep(BUFFER + FADE + MARGIN);
        }
    }

    /// Have the other player give up its song at once.
    fn free(&mut self) {
        self.role = Role::Nothing;
        if let Some(other) = &mut self.other
            && other.give_up().is_err()
        {
            self.other = None;
        }
    }

    pub fn play(
        &mut self,
        number: u64,
        file: Playable,
        send: &impl Fn(u64, Event),
    ) -> Result<(), Error> {
        if let Some(current) = &mut self.current {
            current.number = number;
        }
        // No earlier file starts after this, so the next start is this file's.
        self.stop()?;
        self.paused = false;
        self.begin(number, file, send)
    }

    fn engines(&mut self) -> impl Iterator<Item = &mut Engine> {
        let engines = [&mut self.current, &mut self.other, &mut self.spare];
        engines.into_iter().flatten()
    }

    pub fn stop(&mut self) -> Result<(), Error> {
        self.next = None;
        if let Some(current) = &self.current {
            current.end_queue()?;
        }
        self.fade_out();
        self.free();
        self.current.as_mut().map_or(Ok(()), Engine::give_up)
    }

    /// Have the players that are done with their files close them.
    pub fn close(&mut self) {
        for engine in [&mut self.current, &mut self.other, &mut self.spare] {
            // libmpv also has the next song open, and keeps it after a stop. Only its end closes
            // that. The one for videos never has another file, and the window needs it.
            engine.take_if(|engine| !engine.video && engine.stage == Stage::Over);
        }
        let start = Instant::now();
        for engine in self.engines().filter(|engine| engine.stage == Stage::Over) {
            while !engine.is_closed() && start.elapsed() < CLOSE_TIME {
                thread::sleep(MARGIN);
            }
        }
    }

    pub fn pause(&mut self, paused: bool, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        self.paused = paused;
        if !paused {
            for engine in self.heard() {
                // This fails if the file has ended, which leaves nothing to fade.
                let _ = engine.fade(true);
                engine.set_paused(false)?;
            }
            return Ok(());
        }
        if let Some(current) = &mut self.current {
            // The next file would start at its full level while the sound goes down.
            current.unqueue(send)?;
        }
        self.fade_out();
        for engine in self.heard() {
            engine.set_paused(true)?;
        }
        self.current.as_mut().map_or(Ok(()), |current| {
            current.take_events(send)?;
            current.queue(send)
        })
    }

    pub fn seek(
        &mut self,
        number: u64,
        position: Duration,
        send: &impl Fn(u64, Event),
    ) -> Result<(), Error> {
        let Some(current) = &mut self.current else {
            return Ok(());
        };
        if number != current.number {
            return Ok(());
        }
        // As in `pause`. Also handle any earlier seek before asking for another one.
        current.take_events(send)?;
        if current.in_menu() {
            return Ok(());
        }
        current.unqueue(send)?;
        if number == current.number && current.stage == Stage::Playing {
            self.fade_out();
            if matches!(self.role, Role::Leaving(_)) {
                self.free();
            }
            if let Some(current) = &mut self.current {
                current.take_events(send)?;
                let title = current.title.as_ref();
                let position = title.map_or(position, |title| title.target(position));
                if number == current.number
                    && current.stage == Stage::Playing
                    && !current.in_menu()
                    && current.go_to(position, None).is_ok()
                {
                    current.seeking = Some(position);
                }
                current.take_events(send)?;
            }
        }
        self.current
            .as_mut()
            .map_or(Ok(()), |current| current.queue(send))
    }

    pub fn choose(
        &self,
        number: u64,
        kind: Kind,
        track: Option<i64>,
        send: &impl Fn(u64, Event),
    ) -> Result<(), Error> {
        let current = self.current.as_ref();
        let current = current.filter(|current| current.number == number);
        if let Some(current) = current.filter(|current| current.stage == Stage::Playing) {
            current.choose(kind, track)?;
            send(number, Event::Opened(current.contents()));
        }
        Ok(())
    }

    /// Ask for the disc's menu.
    pub fn open_menu(&mut self, number: u64, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        if let Some(current) = &mut self.current
            && current.number == number
            && current.stage == Stage::Playing
        {
            current.open_menu(send)?;
        }
        Ok(())
    }

    pub fn navigate(&self, number: u64, action: DiscAction) {
        if let Some(current) = &self.current
            && current.number == number
            && current.stage == Stage::Playing
            && current.in_menu()
        {
            action.send(&current.mpv);
        }
    }

    /// Play another title of the disc with this number.
    pub fn choose_title(
        &mut self,
        number: u64,
        title: i64,
        send: &impl Fn(u64, Event),
    ) -> Result<(), Error> {
        let Some(current) = &self.current else {
            return Ok(());
        };
        // A Blu-ray menu can take a long time to start or never finish opening.
        // The titles were already known before the disc was opened again.
        let opening_menu = current.navigation.is_some()
            && matches!(current.stage, Stage::Waiting | Stage::Opening);
        if current.number != number
            || current.disc.is_none()
            || (current.stage != Stage::Playing && !opening_menu)
        {
            return Ok(());
        }
        self.fade_out();
        self.current
            .as_mut()
            .map_or(Ok(()), |current| current.choose_title(title, send))
    }

    /// Change how files sound.
    pub fn set(&mut self, change: impl FnOnce(&mut Settings)) -> Result<(), Error> {
        change(&mut self.settings);
        let settings = self.settings;
        self.engines().try_for_each(|engine| engine.set(settings))
    }

    /// Take the news of the players.
    pub fn take_events(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        if let Some(other) = &mut self.other
            && other.take_events(&|_, _| {}).is_err()
        {
            self.free();
        }
        if let Some(spare) = &mut self.spare {
            // It has nothing to tell.
            while spare.event().is_some() {}
        }
        self.current
            .as_mut()
            .map_or(Ok(()), |current| current.take_events(send))
    }

    pub fn set_next(
        &mut self,
        after: u64,
        next: Option<Next>,
        send: &impl Fn(u64, Event),
    ) -> Result<(), Error> {
        let Some(current) = &mut self.current else {
            return Ok(());
        };
        let video = current.video;
        let apart = |next: &Next| next.crossfade.is_some() || next.file.video || video;
        let own = next.clone().filter(|next| !apart(next));
        let own = own.map(|own| (own.number, own.file));
        let next = next.filter(apart);
        if !current.set_next(after, own, next.is_some(), send)? {
            return Ok(());
        }
        if self.role == Role::Next {
            let file = |next: &Option<Next>| next.as_ref().map(|next| next.file.clone());
            if file(&next) != file(&self.next) {
                self.free();
            } else if let (Some(other), Some(next)) = (&mut self.other, &next) {
                other.number = next.number;
            }
        }
        self.next = next;
        Ok(())
    }

    /// Do what is due for the next song. Return how long that can wait then, unless there is news.
    pub fn go_on(&mut self, send: &impl Fn(u64, Event)) -> Option<Duration> {
        loop {
            let over = |engine: &Engine| engine.stage == Stage::Over;
            if self.next.is_some() && self.current.as_ref().is_none_or(over) {
                self.next = None;
                if self.role == Role::Next {
                    self.free();
                }
            }
            if let Role::Leaving(end) = self.role
                && self.other.as_ref().is_none_or(|other| other.is_past(end))
            {
                self.free();
            }
            let flow = self.current.as_mut();
            let flow = flow.map_or(Ok(None), |current| current.flow(send));
            let due = flow.as_ref().ok().copied().flatten();
            let due = due.filter(|_| !self.paused);
            let result = match self.step() {
                _ if let Err(error) = flow => Err(error),
                Step::Wait(time) => {
                    let time = time.into_iter().chain(due).min();
                    return time.map(|time| time.max(TICK));
                }
                Step::Open => self.open().or_else(|_| self.leave_it(send)),
                Step::Cross(length) => self.cross(length, send),
                Step::Start => self.start(send),
                Step::Turn => self.turn(send),
                Step::LeaveIt => self.leave_it(send),
            };
            if let (Err(error), Some(number)) = (result, self.number()) {
                send(number, Event::Failed(reason(&error)));
            }
        }
    }

    fn step(&self) -> Step {
        let (Some(next), Some(current)) = (&self.next, &self.current) else {
            return Step::Wait(None);
        };
        if next.file.video || current.video {
            return if current.stage == Stage::Ended {
                Step::Turn
            } else {
                Step::Wait(None)
            };
        }
        let left = match current.stage {
            Stage::Ended => None,
            Stage::Playing if !self.paused => {
                let left = current.left();
                if left.is_none() {
                    // Nothing tells when it is time.
                    return Step::LeaveIt;
                }
                left
            }
            _ => return Step::Wait(None),
        };
        let other = self.other.as_ref().filter(|_| self.role == Role::Next);
        if other.is_some_and(|other| other.stage == Stage::Over) {
            // Its player says why it cannot be played.
            return Step::LeaveIt;
        }
        let open = other.filter(|other| other.stage == Stage::Playing);
        let progress = Progress {
            wanted: next.crossfade.unwrap_or_default(),
            left,
            length: current.length(),
            next: open.map(|other| other.length().unwrap_or(Duration::MAX)),
            busy: matches!(self.role, Role::Leaving(_)),
            opening: other.is_some(),
        };
        progress.step()
    }

    /// Have the other player open the next song and wait.
    fn open(&mut self) -> Result<(), Error> {
        let Some(next) = &self.next else {
            return Ok(());
        };
        let length = self.current.as_ref().and_then(Engine::length);
        let wanted = next.crossfade.unwrap_or_default();
        let fade = length.map_or(wanted, |length| wanted.min(length / PART));
        let (number, file) = (next.number, next.file.clone());
        if self.other.is_none() {
            self.other = Some(self.start_engine(false)?);
        }
        self.role = Role::Next;
        self.other
            .as_mut()
            .map_or(Ok(()), |other| other.open(number, file, fade))
    }

    /// Have the current song go over into the next one.
    fn cross(&mut self, length: Duration, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        self.next = None;
        if let Some(current) = &self.current {
            let end = current.position() + (BUFFER + length + MARGIN).as_secs_f64();
            // Without it, the song is heard to its end.
            let _ = current.fade_away(length);
            self.role = Role::Leaving(end);
        }
        if let Some(other) = &self.other {
            // Without it, the song starts with the crossfade that it was opened for.
            let _ = other.fade_in(length);
        }
        self.swap(send)
    }

    /// Start the next song after the current one, which is over.
    fn start(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        self.next = None;
        if let Some(other) = &mut self.other {
            // It was to start with a crossfade.
            let _ = other.go_to(Duration::ZERO, None);
        }
        let swapped = self.swap(send);
        self.free();
        swapped
    }

    /// Start the next file with the player for its kind, as the current one is over.
    fn turn(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        let Some(next) = self.next.take() else {
            return Ok(());
        };
        send(next.number, Event::Follows);
        self.free();
        if let Some(current) = &mut self.current {
            current.number = next.number;
            current.give_up()?;
        }
        self.begin(next.number, next.file, send)
    }

    fn swap(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        mem::swap(&mut self.current, &mut self.other);
        let Some(current) = &self.current else {
            return Ok(());
        };
        send(current.number, Event::Follows);
        current.set_paused(self.paused)?;
        current.introduce(send);
        Ok(())
    }

    /// Have the player of the current song go on with the next one without a crossfade.
    fn leave_it(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        if self.role == Role::Next {
            self.free();
        }
        let next = self.next.take().map(|next| (next.number, next.file));
        let Some(current) = &mut self.current else {
            return Ok(());
        };
        current.set_next(current.number, next, false, send)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
