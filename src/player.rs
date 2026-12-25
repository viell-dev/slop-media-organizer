//! Audio playback with libmpv.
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
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

use libmpv2::{
    Error, Format as Property, Mpv, MpvInitializer, events::Event as MpvEvent, mpv_end_file_reason,
    mpv_error,
};

use crate::issues::access_reason;

mod decode;
mod opened;

pub(crate) use decode::{Format, decode};
use opened::News;

/// How long dropping a [`Player`] waits for the sound device to be closed.
const CLOSE_TIME: Duration = Duration::from_secs(1);

/// The containers that are played, by `FFmpeg`'s names: those of the files that
/// [`EXTENSIONS`](crate::folder::EXTENSIONS) lists. Others can name files and addresses to play.
const CONTAINERS: &str = r#"format_whitelist="aiff,ape,flac,mov,mp3,ogg,wav,wv""#;

/// How much sound libmpv has ready for the sound system, which is heard before any change to it is.
/// Its own choice is twice that.
const BUFFER: Duration = Duration::from_millis(100);

/// How long the sound takes to go down to silence before it is stopped or paused, and to come
/// back. Cut off in the middle of a wave, it clicks. This is too short to be noticed as a fade.
const FADE: Duration = Duration::from_millis(30);

/// Time for the sound system to take up the silence after a fade.
const MARGIN: Duration = Duration::from_millis(40);

/// What libmpv does to the sound of a file that is to be this much louder or softer.
///
/// Its own use of the stored gain is for all sound that it still has ready, so that the end of a
/// file would already have the gain of the next one.
///
/// The second filter fades. libmpv's own volume is the same for a whole block of sound, about
/// 20 ms, so that a fade with it consists of a few audible steps. This one takes 16 samples at a
/// time, which `fade` relies on.
fn filters(gain: f64) -> String {
    format!(
        "@gain:lavfi=[volume=volume={gain}:precision=float],\
         @fade:lavfi=[asetnsamples=n=16:p=0,volume=volume=1:eval=frame:precision=float]"
    )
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
        let Some(gain) = value("gain") else {
            return 1.0;
        };
        let factor = 10_f64.powf(gain / 20.0);
        // Louder than this would distort the loudest sample.
        let most = value("peak").filter(|&peak| peak > 0.0).map(f64::recip);
        most.map_or(factor, |most| factor.min(most))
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
    /// The file before it was played to its end, and this one, the one to play
    /// [next](Player::set_next), follows it.
    Follows,
    /// The length in whole seconds, which can be an estimate that gets better.
    Length(u64),
    /// The seconds played.
    Position(u64),
    /// The player has gone to the place that [`seek`](Player::seek) was called with, or could not.
    /// Positions before this are about the place that it left.
    Sought,
    /// The file was played to its end, and nothing follows it.
    Ended,
    /// The file could not be played, or not to its end, for this reason.
    Unplayable(String),
    /// No file can be played at the moment, for this reason.
    Failed(String),
}

/// Plays one audio file after the other.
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
    Play(u64, PathBuf),
    /// What is to follow the file with this number.
    Next(u64, Option<(u64, PathBuf)>),
    Pause(bool),
    /// Go to this second of the file with this number.
    Seek(u64, u64),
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

    /// Play the file at `path`, an absolute path, from its start instead of the current one.
    /// Return the number that news about it have, which grows with each file.
    #[must_use = "news about another file is not to be taken for news about this one"]
    pub fn play(&self, path: PathBuf) -> u64 {
        let number = self.next_number();
        self.newest.store(number, Ordering::Relaxed);
        self.send(Message::Play(number, path));
        number
    }

    /// Have the file at `path` follow the one with the number `after` without a gap, or nothing
    /// without a path. This replaces what was to follow before. Return the number that news about
    /// the next file have, of which [`Event::Follows`] is the first.
    ///
    /// It does nothing if the file with the number `after` is over by then or was replaced.
    pub fn set_next(&self, after: u64, path: Option<PathBuf>) -> u64 {
        let number = self.next_number();
        self.send(Message::Next(after, path.map(|path| (number, path))));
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

    /// Go to this second of the file with this number, unless it is over by then.
    pub fn seek(&self, number: u64, seconds: u64) {
        self.send(Message::Seek(number, seconds));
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
    let mut volume = 100.0;
    let mut gain = ReplayGain::default();
    let mut engine: Option<Engine> = None;
    while let Ok(message) = inbox.recv() {
        let result = match (message, &mut engine) {
            (Message::Quit, engine) => {
                if let Some(engine) = engine {
                    let _ = engine.stop();
                }
                return;
            }
            (Message::Volume(new), engine) => {
                volume = new;
                engine
                    .as_mut()
                    .map_or(Ok(()), |engine| engine.set_volume(volume))
            }
            (Message::ReplayGain(new), engine) => {
                gain = new;
                engine
                    .as_mut()
                    .map_or(Ok(()), |engine| engine.set_replay_gain(gain))
            }
            // Each file that is heard takes the time of a fade. Of several that wait, only the
            // last one is to be heard.
            (Message::Play(number, _), _) if number < newest.load(Ordering::Relaxed) => Ok(()),
            (Message::Play(number, path), engine) => {
                let started = match engine.take() {
                    Some(engine) => Ok(engine),
                    None => Engine::start(output, volume, gain, wake.clone()),
                };
                if let Err(error) = &started {
                    send(number, Event::Failed(reason(error)));
                }
                started.and_then(|started| engine.insert(started).play(number, path))
            }
            (Message::Next(after, next), Some(engine)) => engine.set_next(after, next, send),
            (Message::Pause(paused), Some(engine)) => engine.pause(paused, send),
            (Message::Seek(number, seconds), Some(engine)) => {
                let sought = engine.seek(number, seconds, send);
                send(number, Event::Sought);
                sought
            }
            (Message::Wake, Some(engine)) => engine.take_events(send),
            (Message::Stop, Some(engine)) => engine.stop(),
            (
                Message::Next(..)
                | Message::Pause(_)
                | Message::Seek(..)
                | Message::Stop
                | Message::Wake,
                None,
            ) => Ok(()),
        };
        if let (Err(error), Some(engine)) = (result, &engine) {
            send(engine.number, Event::Failed(reason(&error)));
        }
    }
}

struct Engine {
    mpv: Mpv,
    /// The current file, and the number that news about it have.
    file: PathBuf,
    number: u64,
    stage: Stage,
    /// The number and the path of the file to play after the current one.
    next: Option<(u64, PathBuf)>,
    /// Whether libmpv goes on with it by itself.
    queued: bool,
    replay_gain: ReplayGain,
    /// How many times as loud as it is libmpv plays the file that it opened last.
    gain: Cell<f64>,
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
    /// It came to its end just after libmpv was told not to go on with the next one.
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
    fn start(
        output: Output,
        volume: f64,
        replay_gain: ReplayGain,
        wake: Sender<Message>,
    ) -> Result<Self, Error> {
        let mut mpv = Mpv::with_initializer(|options| {
            options.set_option("audio-client-name", "Media Organizer")?;
            options.set_option("volume", volume)?;
            options.set_option("audio-buffer", BUFFER.as_secs_f64())?;
            options.set_option("af", filters(1.0).as_str())?;
            // The sound device stays open from one file to the next of the same format, and the
            // next one is opened while the current one still plays.
            options.set_option("gapless-audio", "weak")?;
            options.set_option("prefetch-playlist", true)?;
            only_sound(&options)?;
            if output == Output::Silent {
                options.set_option("ao", "null")?;
            }
            Ok(())
        })?;
        opened::wait(&mpv)?;
        mpv.observe_property("time-pos", Property::Int64, 0)?;
        mpv.observe_property("duration", Property::Int64, 0)?;
        mpv.set_wakeup_callback(move || {
            let _ = wake.send(Message::Wake);
        });
        Ok(Self {
            mpv,
            file: PathBuf::new(),
            number: 0,
            stage: Stage::Over,
            next: None,
            queued: false,
            replay_gain,
            gain: Cell::new(1.0),
        })
    }

    /// Have the sound go from silence to its level or the other way round, from what is added to
    /// the buffer next.
    fn fade(&self, up: bool) -> Result<(), Error> {
        // The first variable of an expression keeps its value from one time to the next.
        let done = format!("st(0,ld(0)+16/sample_rate/{})", FADE.as_secs_f64());
        let level = if up {
            format!("min(1,{done})")
        } else {
            format!("max(0,1-{done})")
        };
        self.mpv
            .command("af-command", &["fade", "volume", &level, "volume"])
    }

    /// Wait until the sound has gone down to silence, if there is any. The next file has its own
    /// level again.
    fn fade_out(&self) {
        let heard = !self.mpv.get_property("core-idle").unwrap_or(true);
        // Without the fade, it can still be cut off.
        if heard && self.fade(false).is_ok() {
            thread::sleep(BUFFER + FADE + MARGIN);
        }
    }

    fn pause(&mut self, paused: bool, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        if paused {
            // As in `stop`.
            self.unqueue(send)?;
            self.fade_out();
            self.mpv.set_property("pause", true)?;
            self.take_events(send)?;
            self.queue(send)
        } else {
            // This fails if the file has ended, which leaves nothing to fade.
            let _ = self.fade(true);
            self.mpv.set_property("pause", false)
        }
    }

    fn seek(&mut self, number: u64, seconds: u64, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        // As in `stop`.
        self.unqueue(send)?;
        if number == self.number && self.stage == Stage::Playing {
            self.fade_out();
            // This fails if the file has ended meanwhile. The sound has its own level afterwards.
            let _ = self
                .mpv
                .command("seek", &[&seconds.to_string(), "absolute+exact"]);
            self.take_events(send)?;
        }
        self.queue(send)
    }

    fn stop(&mut self) -> Result<(), Error> {
        if self.queued {
            // It would start at its full level while the sound goes down.
            self.mpv.command("playlist-clear", &[])?;
        }
        self.fade_out();
        self.give_up()
    }

    /// Stop at once, and forget about the file and the next one.
    fn give_up(&mut self) -> Result<(), Error> {
        self.mpv.command("stop", &[])?;
        while self.event().is_some() {}
        self.stage = Stage::Over;
        self.next = None;
        self.queued = false;
        Ok(())
    }

    fn play(&mut self, number: u64, file: PathBuf) -> Result<(), Error> {
        self.number = number;
        // No earlier file starts after this, so the next start is this file's.
        self.stop()?;
        let address = address(&file);
        self.file = file;
        self.stage = Stage::Waiting;
        self.mpv.set_property("pause", false)?;
        self.mpv.command("loadfile", &[&address])
    }

    fn set_next(
        &mut self,
        after: u64,
        next: Option<(u64, PathBuf)>,
        send: &impl Fn(u64, Event),
    ) -> Result<(), Error> {
        self.unqueue(send)?;
        if after != self.number || self.stage == Stage::Over {
            return self.queue(send);
        }
        self.next = next;
        self.queue(send)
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
        } else if ended {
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

    fn set_volume(&self, volume: f64) -> Result<(), Error> {
        self.mpv.set_property("volume", volume)
    }

    fn set_replay_gain(&mut self, replay_gain: ReplayGain) -> Result<(), Error> {
        self.replay_gain = replay_gain;
        if self.stage != Stage::Playing {
            // The file gets it when it is opened, or once it plays.
            return Ok(());
        }
        self.set_gain(CURRENT)
    }

    /// Have the file with this track played with its own gain.
    fn set_gain(&self, track: &str) -> Result<(), Error> {
        let gain = self.replay_gain.factor(&self.mpv, track);
        if gain.to_bits() == self.gain.get().to_bits() {
            return Ok(());
        }
        self.gain.set(gain);
        self.mpv.set_property("af", filters(gain).as_str())
    }

    /// The next event, if there is one. Before that, a file that was opened gets its gain.
    fn event(&self) -> Option<Result<MpvEvent<'_>, Error>> {
        loop {
            match opened::next(&self.mpv)? {
                News::Event(event) => return Some(event),
                News::Opened(opened) => {
                    // Without it, the file plays with that of the file before.
                    let _ = self.set_gain(&self.opened_track());
                    opened.go_on(&self.mpv);
                }
            }
        }
    }

    /// The track that libmpv is going to choose of a file that it has opened: the first one with
    /// sound. Others can be pictures.
    fn opened_track(&self) -> String {
        let mut tracks = (0..self.mpv.get_property("track-list/count").unwrap_or(0_i64))
            .map(|index| format!("track-list/{index}"));
        let sound = |track: &String| {
            let kind = self.mpv.get_property::<String>(&format!("{track}/type"));
            kind.is_ok_and(|kind| kind == "audio")
        };
        tracks.find(sound).unwrap_or_default()
    }

    fn take_events(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        while let Some(event) = self.event() {
            match event {
                Ok(MpvEvent::StartFile) => self.started(send),
                Ok(MpvEvent::FileLoaded) if self.stage == Stage::Opening => {
                    self.stage = Stage::Playing;
                    // The setting can have changed since the file was opened.
                    self.set_gain(CURRENT)?;
                    self.queue(send)?;
                }
                Ok(MpvEvent::PropertyChange { name, .. }) if self.stage == Stage::Playing => {
                    let length = name == "duration";
                    // The event can still have what the file before had.
                    let Ok(seconds) = self.mpv.get_property::<i64>(name) else {
                        continue;
                    };
                    let seconds = u64::try_from(seconds).unwrap_or(0);
                    let news = if length {
                        Event::Length(seconds)
                    } else {
                        Event::Position(seconds)
                    };
                    send(self.number, news);
                }
                Ok(MpvEvent::EndFile(mpv_end_file_reason::Eof)) if self.stage.current() => {
                    if self.queued {
                        self.stage = Stage::Waiting;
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

    /// A file was started: the current one, or the next one after it.
    fn started(&mut self, send: &impl Fn(u64, Event)) {
        if self.stage != Stage::Waiting {
            return;
        }
        self.stage = Stage::Opening;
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

/// Have libmpv open nothing but the sound of the files that it is given.
fn only_sound(options: &MpvInitializer) -> Result<(), Error> {
    // Pictures in the files, and files beside them, are not to be opened.
    options.set_option("video", "no")?;
    options.set_option("autoload-files", "no")?;
    // What is a playlist or script is not followed to other files and servers.
    options.set_option("demuxer", "lavf")?;
    options.set_option("demuxer-lavf-o", CONTAINERS)?;
    options.set_option("load-scripts", false)?;
    options.set_option("ytdl", false)
}

/// What an error of libmpv means for playing an audio file.
fn reason(error: &Error) -> String {
    match *error {
        Error::Raw(mpv_error::UnknownFormat | mpv_error::LoadingFailed) => {
            "it is not a recognized audio file".to_owned()
        }
        Error::Raw(mpv_error::NothingToPlay) => "it has no audio that can be played".to_owned(),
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
