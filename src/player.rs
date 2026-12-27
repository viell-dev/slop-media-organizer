//! Playback of songs and videos with libmpv.
//!
//! The engine runs on a thread of its own, so that nothing waits for a slow network share or for
//! the sound system.

use std::{
    cell::Cell,
    fmt::Write,
    fs::File,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

use libmpv2::{
    Error, Format as Property, Mpv, MpvInitializer, events::Event as MpvEvent, mpv_end_file_reason,
    mpv_error,
};

use crate::issues::access_reason;

mod contents;
mod decks;
mod decode;
mod opened;
mod probe;
mod screen;

pub use contents::{Chapter, Contents, Kind, Track};
use decks::{Decks, Next};
pub(crate) use decode::{Format, decode};
use opened::News;
pub(crate) use probe::probe;
use screen::Core;
pub use screen::{Address, Screen};

/// How long dropping a [`Player`] waits for the sound device to be closed.
const CLOSE_TIME: Duration = Duration::from_secs(1);

/// The containers that are played, by `FFmpeg`'s names: those of the files that a scan lists. Others
/// can name files and addresses to play.
const CONTAINERS: &str = "format_whitelist=\"aiff,ape,asf,avi,flac,flv,matroska,mov,mp3,mpeg,\
                          mpegts,ogg,wav,wv\"";

/// How much sound libmpv has ready for the sound system, which is heard before any change to it is.
/// Its own choice is twice that.
const BUFFER: Duration = Duration::from_millis(100);

/// How long the sound takes to go down to silence before it is stopped or paused, and to come
/// back. Cut off in the middle of a wave, it clicks. This is too short to be noticed as a fade.
const FADE: Duration = Duration::from_millis(30);

/// Time for the sound system to take up the silence after a fade.
const MARGIN: Duration = Duration::from_millis(40);

/// What libmpv does to the sound of a file that is to be this much louder or softer, and is to
/// start with a crossfade of this length if it has one.
///
/// Its own use of the stored gain is for all sound that it still has ready, so that the end of a
/// file would already have the gain of the next one.
///
/// The other two filters fade. libmpv's own volume is the same for a whole block of sound, about
/// 20 ms, so that a fade with it consists of a few audible steps. These take 16 samples at a time,
/// which `done` relies on.
fn filters(gain: f64, crossfade: Option<Duration>) -> String {
    let start = crossfade.map_or_else(|| "1".to_owned(), rising);
    format!(
        "@level:lavfi=[volume@gain=volume={gain}:precision=float,\
         asetnsamples=n=16:p=0,\
         volume@crossfade=volume='{start}':eval=frame:precision=float,\
         volume@fade=volume=1:eval=frame:precision=float]"
    )
}

/// How much of a fade of this length is done, for the volume of a filter that starts now.
fn done(length: Duration) -> String {
    // The first variable of an expression keeps its value from one time to the next.
    format!("min(1,st(0,ld(0)+16/sample_rate/{}))", length.as_secs_f64())
}

/// The level of a song that a crossfade starts with. Together with [`falling`], the sound of both
/// is about as loud as each of them at any time.
fn rising(length: Duration) -> String {
    format!("sin(PI/2*{})", done(length))
}

/// The level of a song that a crossfade ends with.
fn falling(length: Duration) -> String {
    format!("cos(PI/2*{})", done(length))
}

/// The track that is played, among libmpv's properties.
const CURRENT: &str = "current-tracks/audio";

/// Where the sound goes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Output {
    /// The sound system's default device.
    Default,
    /// Nowhere, at the speed it would be heard. For tests.
    Silent,
}

/// Which of the gain values that a scanner has stored in the files evens out how loud they are.
/// A file without them plays at its own level. Before mpv 0.40, so does one that lacks the peak
/// value that scanners store with a gain.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ReplayGain {
    /// None: each file plays at its own level.
    #[default]
    Off,
    /// The one of the song, so that all songs are about equally loud.
    Track,
    /// The one of the album, so that its songs keep their differences, or else the song's.
    Album,
}

impl ReplayGain {
    /// How many times as loud a file is to be, by the values that libmpv has for this track of it.
    /// libmpv has converted those of Opus files, and has the song's as the album's where a file
    /// has none for that.
    fn factor(self, mpv: &Mpv, track: &str) -> f64 {
        let value = |name| {
            let name = format!("{track}/replaygain-{}-{name}", self.key()?);
            mpv.get_property::<f64>(&name).ok()
        };
        let album = (self == Self::Album).then(|| Self::of_album(mpv)).flatten();
        let gain = album.or_else(|| Some((value("gain")?, value("peak"))));
        let Some((gain, peak)) = gain else {
            return 1.0;
        };
        let factor = 10_f64.powf(gain / 20.0);
        // Louder than this would distort the loudest sample.
        let most = peak.filter(|&peak| peak > 0.0).map(f64::recip);
        most.map_or(factor, |most| factor.min(most))
    }

    /// The gain and the peak of the album in the tags of a file. If a file has none for the song,
    /// libmpv leaves these out for some formats, and older versions have a gain of 0 for others.
    fn of_album(mpv: &Mpv) -> Option<(f64, Option<f64>)> {
        let value = |name| {
            let text: String = mpv.get_property(&format!("metadata/by-key/{name}")).ok()?;
            let number = text
                .trim_ascii_start()
                .split(|c: char| c == 'd' || c.is_whitespace());
            let number: f64 = number.take(1).find_map(|number| number.parse().ok())?;
            number.is_finite().then_some(number)
        };
        if let Some(gain) = value("REPLAYGAIN_ALBUM_GAIN") {
            return Some((gain, value("REPLAYGAIN_ALBUM_PEAK")));
        }
        // It is counted in parts of a decibel, and brings a file to -23 LUFS instead of -18.
        value("R128_ALBUM_GAIN").map(|gain| (gain / 256.0 + 5.0, None))
    }

    /// What libmpv calls the values.
    const fn key(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Track => Some("track"),
            Self::Album => Some("album"),
        }
    }
}

/// News about a file that is played.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// This file, the one to play [next](Player::set_next), has started. The one before it was
    /// played to its end, or is still heard for the rest of a crossfade.
    Follows,
    /// The length, which can be an estimate that gets better, and whether the file is seekable.
    Length(Duration, bool),
    /// The file has been opened, and has this. It comes again once another track was
    /// [chosen](Player::choose).
    Opened(Contents),
    /// The position in the file.
    Position(Duration),
    /// The new position after a jump requested with [`seek`](Player::seek).
    Sought(Duration),
    /// The file was played to its end, and nothing follows it.
    Ended,
    /// The file could not be played, or not to its end, for this reason.
    Unplayable(String),
    /// No file can be played at the moment, for this reason.
    Failed(String),
}

/// Plays one file after the other.
#[derive(Debug)]
pub struct Player {
    /// The last number given to a file.
    number: Cell<u64>,
    /// The number of the file that [`play`](Self::play) was last called for.
    newest: Arc<AtomicU64>,
    messages: Sender<Message>,
    /// Closed when the engine thread ends.
    ended: Receiver<()>,
}

/// Set the process's locale to the user's, except for numbers, which libmpv works with only in
/// the C format. To be called first thing in a program, while it has a single thread.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
pub fn set_locale() {
    // SAFETY: The strings are valid and end in NUL. No other thread reads the locale meanwhile.
    unsafe {
        libc::setlocale(libc::LC_ALL, c"".as_ptr());
        libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
    }
}

enum Message {
    Screen(Core),
    Play(u64, PathBuf),
    /// What is to follow the file with this number.
    Next(u64, Option<Next>),
    Pause(bool),
    /// Go to this position of the file with this number.
    Seek(u64, Duration),
    /// Play this track of the file with this number, or none of that kind.
    Choose(u64, Kind, Option<i64>),
    Stop,
    Volume(f64),
    ReplayGain(ReplayGain),
    /// libmpv has events.
    Wake,
    Quit,
}

impl Player {
    /// Start the engine thread, which passes news to `send`, each with the number of the file it
    /// is about. libmpv itself starts with the first file.
    ///
    /// # Panics
    ///
    /// Panics if the thread cannot be started.
    pub fn new(output: Output, send: impl Fn(u64, Event) + Send + 'static) -> Self {
        let (messages, inbox) = mpsc::channel();
        let (running, ended) = mpsc::channel();
        let wake = messages.clone();
        let newest = Arc::new(AtomicU64::new(0));
        let last = Arc::clone(&newest);
        thread::Builder::new()
            .name("player".into())
            .spawn(move || {
                run(output, &inbox, &last, &wake, &send);
                drop(running);
            })
            .expect("player thread starts");
        Self {
            number: Cell::new(0),
            newest,
            messages,
            ended,
        }
    }

    /// Show the picture of videos on this screen from the next one on. The first one that it is
    /// called with gets them, and before that, videos are only heard.
    pub fn set_screen(&self, screen: &mut Screen) {
        if let Some(core) = screen.player.take() {
            self.send(Message::Screen(core));
        }
    }

    /// Play the file at `path`, an absolute path, from its start instead of the current one.
    /// Return the number that news about it have, which grows with each file.
    #[must_use = "news about another file is not to be taken for news about this one"]
    pub fn play(&self, path: PathBuf) -> u64 {
        let number = self.next_number();
        self.newest.store(number, Ordering::Relaxed);
        self.send(Message::Play(number, path));
        number
    }

    /// Have the file at `path` follow the one with the number `after`, or nothing without a path.
    /// This replaces what was to follow before. Return the number that news about the next file
    /// have, of which [`Event::Follows`] is the first.
    ///
    /// It follows without a gap or, with a `crossfade`, starts that long before the end of the
    /// other one, which goes down in volume while this one comes up. The crossfade is shorter for
    /// short files, and falls away if the next one cannot be opened in time. A video has none, and
    /// there can be a short gap before and after it.
    ///
    /// It does nothing if the file with the number `after` is over by then or was replaced.
    pub fn set_next(&self, after: u64, path: Option<PathBuf>, crossfade: Option<Duration>) -> u64 {
        let number = self.next_number();
        let next = path.map(|path| Next {
            number,
            path,
            crossfade,
        });
        self.send(Message::Next(after, next));
        number
    }

    fn next_number(&self) -> u64 {
        self.number.update(|number| number + 1);
        self.number.get()
    }

    /// Pause, or go on from where the file was paused.
    pub fn pause(&self, paused: bool) {
        self.send(Message::Pause(paused));
    }

    /// Go to this position of the file with this number, unless it is over by then.
    pub fn seek(&self, number: u64, position: Duration) {
        self.send(Message::Seek(number, position));
    }

    /// Play this one of the [tracks](Contents) of the file with this number instead of another, or
    /// none of its kind.
    pub fn choose(&self, number: u64, kind: Kind, track: Option<i64>) {
        self.send(Message::Choose(number, kind, track));
    }

    /// Stop playing the file. Further news about it can only be earlier ones that were on their
    /// way.
    pub fn stop(&self) {
        self.send(Message::Stop);
    }

    /// Set the volume, from 0 for silence to 100 for the files' own level. Equal steps sound
    /// about equally large.
    pub fn set_volume(&self, volume: f64) {
        self.send(Message::Volume(volume));
    }

    /// Set which stored gain is used, from the current file on. It is lowered where it would
    /// distort the sound.
    pub fn set_replay_gain(&self, gain: ReplayGain) {
        self.send(Message::ReplayGain(gain));
    }

    fn send(&self, message: Message) {
        // The thread runs until it is told to quit.
        let _ = self.messages.send(message);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.send(Message::Quit);
        // A file on a share that does not answer can hold the engine up for minutes.
        let _ = self.ended.recv_timeout(CLOSE_TIME);
    }
}

fn run(
    output: Output,
    inbox: &Receiver<Message>,
    newest: &AtomicU64,
    wake: &Sender<Message>,
    send: &impl Fn(u64, Event),
) {
    let mut decks = Decks::new(output, wake.clone());
    loop {
        let message = match decks.go_on(send) {
            Some(time) => match inbox.recv_timeout(time) {
                Err(RecvTimeoutError::Timeout) => continue,
                message => message.ok(),
            },
            None => inbox.recv().ok(),
        };
        let result = match message {
            Some(Message::Quit) | None => {
                let _ = decks.stop();
                return;
            }
            Some(Message::Screen(core)) => {
                decks.set_screen(core);
                Ok(())
            }
            Some(Message::Volume(volume)) => decks.set_volume(volume),
            Some(Message::ReplayGain(gain)) => decks.set_replay_gain(gain),
            // Each file that is heard takes the time of a fade. Of several that wait, only the
            // last one is to be heard.
            Some(Message::Play(number, _)) if number < newest.load(Ordering::Relaxed) => Ok(()),
            Some(Message::Play(number, path)) => decks.play(number, path, send),
            Some(Message::Next(after, next)) => decks.set_next(after, next, send),
            Some(Message::Pause(paused)) => decks.pause(paused, send),
            Some(Message::Seek(number, position)) => decks.seek(number, position, send),
            Some(Message::Choose(number, kind, track)) => decks.choose(number, kind, track, send),
            Some(Message::Wake) => decks.take_events(send),
            Some(Message::Stop) => decks.stop(),
        };
        if let (Err(error), Some(number)) = (result, decks.number()) {
            send(number, Event::Failed(reason(&error)));
        }
    }
}

/// Plays a file, and the one after it.
struct Engine {
    mpv: Mpv,
    /// Whether it is the one for videos.
    video: bool,
    /// Closed with it, for the screen.
    _running: Option<Sender<()>>,
    /// The current file, and the number that news about it have.
    file: PathBuf,
    number: u64,
    stage: Stage,
    /// The number and the path of the file to play after the current one.
    next: Option<(u64, PathBuf)>,
    /// Whether libmpv goes on with it by itself.
    queued: bool,
    /// Whether another player has what follows the current file. The end of that is not reported
    /// then, and the file waits as [`Stage::Ended`].
    followed: bool,
    /// The destination of a jump requested by the player bar or desktop, until mpv confirms it.
    seeking: Option<Duration>,
    replay_gain: ReplayGain,
    /// How many times as loud as it is libmpv plays the file that it opened last.
    gain: Cell<f64>,
    /// The crossfade that the file to open is to start with.
    crossfade: Cell<Option<Duration>>,
    /// What the [`filters`] are made of that a file starts with, and goes on with from each place
    /// that the player goes to.
    filters: Cell<(f64, Option<Duration>)>,
}

/// How far the current file has come, as far as events have told.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    /// There is none, or it is over.
    Over,
    /// Events can still be about the file before it.
    Waiting,
    Opening,
    Playing,
    /// It came to its end just after libmpv was told not to go on with the next one, or while
    /// another player has that.
    Ended,
}

impl Stage {
    /// Whether events are about the current file.
    const fn current(self) -> bool {
        matches!(self, Self::Opening | Self::Playing)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // The bindings free the callback while libmpv can still call it, see
        // https://github.com/kohsine/libmpv2-rs/issues/24. libmpv replaces it under the lock that
        // it calls it with, and this one captures nothing, so there is nothing of it to free.
        self.mpv.set_wakeup_callback(|| {});
    }
}

impl Engine {
    /// Use this libmpv for videos or for songs.
    fn start(
        core: Core,
        video: bool,
        volume: f64,
        replay_gain: ReplayGain,
        wake: Sender<Message>,
    ) -> Result<Self, Error> {
        let Core { mut mpv, running } = core;
        mpv.set_property("volume", volume)?;
        opened::wait(&mpv)?;
        // As a whole number, this only comes when another second begins.
        mpv.observe_property("time-pos", Property::Int64, 0)?;
        mpv.observe_property("duration", Property::Double, 0)?;
        mpv.set_wakeup_callback(move || {
            let _ = wake.send(Message::Wake);
        });
        Ok(Self {
            mpv,
            video,
            _running: running,
            file: PathBuf::new(),
            number: 0,
            stage: Stage::Over,
            next: None,
            queued: false,
            followed: false,
            seeking: None,
            replay_gain,
            gain: Cell::new(1.0),
            crossfade: Cell::default(),
            filters: Cell::new((1.0, None)),
        })
    }

    /// Have one of the [`filters`] use this volume from what is added to the buffer next. It is a
    /// number or an expression.
    fn change_filter(&self, name: &str, volume: &str) -> Result<(), Error> {
        let filter = format!("volume@{name}");
        self.mpv
            .command("af-command", &["level", "volume", volume, &filter])
    }

    /// Have the sound go from silence to its level or the other way round, from what is added to
    /// the buffer next.
    fn fade(&self, up: bool) -> Result<(), Error> {
        let done = done(FADE);
        let level = if up { done } else { format!("1-{done}") };
        self.change_filter("fade", &level)
    }

    /// Have the sound go down to silence, if there is any, and return whether it does. Without
    /// that, it can still be cut off.
    fn fade_out(&self) -> bool {
        let heard = !self.mpv.get_property("core-idle").unwrap_or(true);
        heard && self.fade(false).is_ok()
    }

    /// Have the sound go down to silence over a crossfade.
    fn fade_away(&self, length: Duration) -> Result<(), Error> {
        self.change_filter("crossfade", &falling(length))
    }

    /// Have the file that waits at its start begin with a crossfade of this length.
    fn fade_in(&self, length: Duration) -> Result<(), Error> {
        if self.filters.get().1 == Some(length) {
            return Ok(());
        }
        // The sound that is ready has the start of another one.
        self.go_to(Duration::ZERO, Some(length))
    }

    fn set_paused(&self, paused: bool) -> Result<(), Error> {
        self.mpv.set_property("pause", paused)
    }

    /// Where the player is in the file, in seconds.
    fn position(&self) -> f64 {
        self.mpv.get_property("time-pos").unwrap_or(0.0)
    }

    fn length(&self) -> Option<Duration> {
        let length = self.mpv.get_property("duration").ok()?;
        Duration::try_from_secs_f64(length).ok()
    }

    /// How much of the file is left to be heard, if that is known.
    fn left(&self) -> Option<Duration> {
        let length = self.length()?.as_secs_f64();
        Some(Duration::try_from_secs_f64(length - self.position()).unwrap_or_default())
    }

    /// Whether the file is over or has come to this second.
    fn is_past(&self, second: f64) -> bool {
        self.stage != Stage::Playing || self.position() >= second
    }

    /// Go to this position, with the file's own level or with a crossfade from there.
    fn go_to(&self, position: Duration, crossfade: Option<Duration>) -> Result<(), Error> {
        self.set_filters(self.gain.get(), crossfade)?;
        let seconds = position.as_secs_f64().to_string();
        self.mpv.command("seek", &[&seconds, "absolute+exact"])
    }

    /// Have libmpv not go on with the next file, as a file stops. That would start at its full
    /// level while the sound goes down.
    fn end_queue(&self) -> Result<(), Error> {
        if self.queued {
            self.mpv.command("playlist-clear", &[])?;
        }
        Ok(())
    }

    /// Stop at once, and forget about the file and the next one.
    fn give_up(&mut self) -> Result<(), Error> {
        self.mpv.command("stop", &[])?;
        while self.event().is_some() {}
        self.stage = Stage::Over;
        self.seeking = None;
        self.next = None;
        self.queued = false;
        self.followed = false;
        Ok(())
    }

    /// Play a file, or wait at its start. The player must have none, or have given it up.
    fn play(&mut self, number: u64, file: PathBuf, paused: bool) -> Result<(), Error> {
        self.crossfade.set(None);
        self.load(number, file, paused)
    }

    /// Open a file and wait at its start, which is to be that of a crossfade. For a short file, it
    /// is shorter.
    fn open(&mut self, number: u64, file: PathBuf, crossfade: Duration) -> Result<(), Error> {
        self.crossfade.set(Some(crossfade));
        self.load(number, file, true)
    }

    fn load(&mut self, number: u64, file: PathBuf, paused: bool) -> Result<(), Error> {
        self.number = number;
        let address = address(&file);
        self.file = file;
        self.stage = Stage::Waiting;
        self.set_paused(paused)?;
        if self.video {
            // libmpv would look for the tracks that were chosen of the file before.
            for kind in Kind::ALL {
                self.mpv.set_property(kind.property(), "auto")?;
            }
        }
        self.mpv.command("loadfile", &[&address])
    }

    /// Go on with this file, or leave that to another player if the current one is `followed`.
    /// Return whether that still concerned the current file.
    fn set_next(
        &mut self,
        after: u64,
        next: Option<(u64, PathBuf)>,
        followed: bool,
        send: &impl Fn(u64, Event),
    ) -> Result<bool, Error> {
        self.unqueue(send)?;
        let concerned = after == self.number && self.stage != Stage::Over;
        if concerned {
            self.next = next;
            self.followed = followed;
        }
        self.queue(send)?;
        Ok(concerned)
    }

    /// Have libmpv go on with the next file by itself, once the current one can be played. If
    /// that one cannot, it may not be wanted any more.
    fn queue(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        let ended = self.stage == Stage::Ended;
        if self.queued || !ended && self.stage != Stage::Playing {
            return Ok(());
        }
        if let Some((_, file)) = &self.next {
            // If the current file has just come to its end, this starts the next one.
            self.mpv
                .command("loadfile", &[&address(file), "append-play"])?;
            self.queued = true;
            if ended {
                self.stage = Stage::Waiting;
            }
        } else if ended && !self.followed {
            self.stage = Stage::Over;
            send(self.number, Event::Ended);
        }
        Ok(())
    }

    /// Have libmpv stop after the current file. It may already have gone on to the next one, which
    /// is the current one then.
    fn unqueue(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        if self.queued {
            self.mpv.command("playlist-clear", &[])?;
            self.take_events(send)?;
            // The start of the next one would be among the events.
            if self.queued && self.stage == Stage::Waiting {
                self.stage = Stage::Ended;
            }
            self.queued = false;
        }
        Ok(())
    }

    /// Play this track, or none of its kind.
    fn choose(&self, kind: Kind, track: Option<i64>) -> Result<(), Error> {
        let track = track.map_or_else(|| "no".to_owned(), |track| track.to_string());
        self.mpv.set_property(kind.property(), track.as_str())
    }

    fn set_volume(&self, volume: f64) -> Result<(), Error> {
        self.mpv.set_property("volume", volume)
    }

    fn set_replay_gain(&mut self, replay_gain: ReplayGain) -> Result<(), Error> {
        self.replay_gain = replay_gain;
        if self.stage != Stage::Playing {
            // The file gets it when it is opened, or once it plays.
            return Ok(());
        }
        self.change_gain()
    }

    /// Have the file with this track start with its own gain.
    fn start_level(&self, track: &str) -> Result<(), Error> {
        let gain = self.replay_gain.factor(&self.mpv, track);
        self.gain.set(gain);
        let crossfade = self.crossfade.take().map(|crossfade| {
            let most = self.length().map(|length| length / decks::PART);
            most.map_or(crossfade, |most| crossfade.min(most))
        });
        self.set_filters(gain, crossfade)
    }

    /// Give the file that plays its gain, if the setting has changed. A fade goes on meanwhile.
    fn change_gain(&self) -> Result<(), Error> {
        let gain = self.replay_gain.factor(&self.mpv, CURRENT);
        if gain.to_bits() == self.gain.replace(gain).to_bits() {
            return Ok(());
        }
        // The filters take no command before they had some sound.
        self.change_filter("gain", &gain.to_string())
            .or_else(|_| self.set_filters(gain, self.filters.get().1))
    }

    /// Have the file that plays or is opened start again with these [`filters`].
    fn set_filters(&self, gain: f64, crossfade: Option<Duration>) -> Result<(), Error> {
        if self.filters.get() != (gain, crossfade) {
            self.mpv
                .set_property("af", filters(gain, crossfade).as_str())?;
            self.filters.set((gain, crossfade));
        }
        Ok(())
    }

    /// The next event, if there is one. Before that, a file that was opened gets its gain.
    fn event(&self) -> Option<Result<MpvEvent<'_>, Error>> {
        loop {
            match opened::next(&self.mpv, 0.0)? {
                News::Event(event) => return Some(event),
                News::Opened(opened) => {
                    // Without it, the file plays with that of the file before.
                    let _ = self.start_level(&self.opened_track());
                    opened.go_on(&self.mpv);
                }
            }
        }
    }

    /// The track that libmpv is going to choose of a file that it has opened: the first one with
    /// sound.
    fn opened_track(&self) -> String {
        tracks(&self.mpv, "audio").next().unwrap_or_default()
    }

    fn take_events(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        while let Some(event) = self.event() {
            match event {
                Ok(MpvEvent::StartFile) => self.started(send),
                Ok(MpvEvent::FileLoaded) if self.stage == Stage::Opening => {
                    self.stage = Stage::Playing;
                    // The setting can have changed since the file was opened.
                    self.change_gain()?;
                    // A short file can be over soon.
                    self.queue(send)?;
                    send(self.number, Event::Opened(contents::read(&self.mpv)));
                    self.tell("duration", send);
                }
                Ok(MpvEvent::Seek) if self.stage == Stage::Playing => {
                    if let Some(position) = self.seeking.take() {
                        // This event means the absolute, exact seek has happened. The sampled
                        // clock can still include the audio output delay while it starts up again.
                        let position = self
                            .length()
                            .map_or(position, |length| position.min(length));
                        send(self.number, Event::Sought(position));
                    }
                }
                Ok(MpvEvent::PropertyChange { name, .. }) if self.stage == Stage::Playing => {
                    // The event can still have what the file before had.
                    self.tell(name, send);
                }
                Ok(MpvEvent::EndFile(mpv_end_file_reason::Eof)) if self.stage.current() => {
                    if self.queued {
                        self.stage = Stage::Waiting;
                    } else if self.followed {
                        self.stage = Stage::Ended;
                    } else {
                        self.stage = Stage::Over;
                        self.next = None;
                        send(self.number, Event::Ended);
                    }
                }
                // Nothing else that is asked of libmpv answers with an error event.
                Err(error) if self.stage.current() => {
                    let failure = self.failure(&error);
                    // libmpv would go on with the next file.
                    self.give_up()?;
                    send(self.number, failure);
                }
                Ok(_) | Err(_) => {}
            }
        }
        Ok(())
    }

    /// Report the length of the file or the position in it, by the name of the property.
    fn tell(&self, name: &str, send: &impl Fn(u64, Event)) {
        let news = if name == "duration" {
            let length = self.length().unwrap_or_default();
            let seekable = self.mpv.get_property("seekable").unwrap_or(false);
            Event::Length(length, seekable)
        } else {
            let Some(position) = self.played_position() else {
                return;
            };
            Event::Position(position)
        };
        send(self.number, news);
    }

    fn played_position(&self) -> Option<Duration> {
        let seconds = self.mpv.get_property("time-pos").ok()?;
        Duration::try_from_secs_f64(seconds).ok()
    }

    /// A file was started: the current one, or the next one after it.
    fn started(&mut self, send: &impl Fn(u64, Event)) {
        if self.stage != Stage::Waiting {
            return;
        }
        self.stage = Stage::Opening;
        self.seeking = None;
        if std::mem::take(&mut self.queued)
            && let Some((number, file)) = self.next.take()
        {
            self.number = number;
            self.file = file;
            send(number, Event::Follows);
        }
    }

    /// Why the file could not be played. libmpv does not say why it could not open a file.
    fn failure(&self, error: &Error) -> Event {
        match (File::open(&self.file), error) {
            (Err(error), _) => Event::Unplayable(access_reason(&error)),
            (Ok(_), Error::Raw(mpv_error::AoInitFailed)) => {
                Event::Failed("no sound device could be opened".to_owned())
            }
            (Ok(_), error) => Event::Unplayable(reason(error)),
        }
    }
}

/// A libmpv that plays files as they are heard, with the picture of videos or without.
fn core(output: Output, picture: bool) -> Result<Mpv, Error> {
    Mpv::with_initializer(|options| {
        options.set_option("audio-client-name", "Media Organizer")?;
        options.set_option("audio-buffer", BUFFER.as_secs_f64())?;
        options.set_option("af", filters(1.0, None).as_str())?;
        // The sound device stays open from one file to the next of the same format, and the next one
        // is opened while the current one still plays.
        options.set_option("gapless-audio", "weak")?;
        options.set_option("prefetch-playlist", true)?;
        only_sound(&options)?;
        if picture {
            with_picture(&options)?;
        }
        if output == Output::Silent {
            options.set_option("ao", "null")?;
        }
        Ok(())
    })
}

/// Have libmpv draw the picture of videos where the window wants it.
fn with_picture(options: &MpvInitializer) -> Result<(), Error> {
    options.set_option("video", "auto")?;
    options.set_option("vo", "libmpv")?;
    // The cover of a song is none.
    options.set_option("audio-display", "no")?;
    options.set_option("osd-level", 0)?;
    // The window shows each picture as soon as it is there.
    options.set_option("video-timing-offset", 0.0)?;
    match options.set_option("deinterlace", "auto") {
        // Before 0.38, mpv does not find out by itself whether a video needs it, but this filter
        // leaves alone what does not.
        Err(_) => options.set_option("vf", "lavfi=[bwdif=deint=interlaced]"),
        set => set,
    }
}

/// Have libmpv open nothing but the sound of the files that it is given.
fn only_sound(options: &MpvInitializer) -> Result<(), Error> {
    // Pictures in the files, and files beside them, are not to be opened.
    options.set_option("video", "no")?;
    options.set_option("autoload-files", "no")?;
    // What is a playlist or script is not followed to other files and servers.
    options.set_option("demuxer", "lavf")?;
    options.set_option("demuxer-lavf-o", CONTAINERS)?;
    for scripts in ["load-scripts", "ytdl"] {
        match options.set_option(scripts, false) {
            // An mpv that is built without scripts, such as the one in the AppImage, has neither.
            Err(Error::Raw(mpv_error::OptionNotFound)) => {}
            set => set?,
        }
    }
    Ok(())
}

/// The tracks of this type in the file that is open, among libmpv's properties.
fn tracks(mpv: &Mpv, kind: &str) -> impl Iterator<Item = String> {
    let count = mpv.get_property("track-list/count").unwrap_or(0_i64);
    let tracks = (0..count).map(|index| format!("track-list/{index}"));
    tracks.filter(move |track| {
        let found = mpv.get_property::<String>(&format!("{track}/type"));
        found.is_ok_and(|found| found == kind)
    })
}

/// The tracks with a video. The cover of a song is a track with a picture as well.
fn video_tracks(mpv: &Mpv) -> impl Iterator<Item = String> {
    tracks(mpv, "video").filter(|track| {
        let cover = mpv.get_property(&format!("{track}/albumart"));
        !cover.unwrap_or(false)
    })
}

/// What an error of libmpv means for playing a file.
fn reason(error: &Error) -> String {
    match *error {
        Error::Raw(mpv_error::UnknownFormat | mpv_error::LoadingFailed) => {
            "it is not a recognized audio or video file".to_owned()
        }
        Error::Raw(mpv_error::NothingToPlay) => {
            "it has no audio or video that can be played".to_owned()
        }
        _ => format!("the player reported an error ({error})"),
    }
}

/// A file's address for libmpv, which takes only Unicode text and file names need not be that.
fn address(path: &Path) -> String {
    let mut address = "file://".to_owned();
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            address.push(char::from(byte));
        } else {
            write!(address, "%{byte:02X}").expect("writing to a string works");
        }
    }
    address
}

#[cfg(test)]
mod tests;
