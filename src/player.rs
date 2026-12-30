//! Playback of songs and videos with libmpv.
//!
//! The engine runs on a thread of its own, so that nothing waits for a slow network share or for
//! the sound system.

use std::{
    borrow::Cow,
    cell::Cell,
    fmt::{self, Display, Formatter},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use libmpv2::{
    Error, Format as Property, Mpv, MpvInitializer,
    events::{Event as MpvEvent, PropertyData},
    mpv_end_file_reason, mpv_error,
};

use crate::{
    disc::{self, Disc},
    environment,
    issues::access_reason,
    tags::{self, Container},
    tr, tr_mark, translation,
};

mod contents;
mod decks;
mod decode;
mod equalizer;
mod level;
mod navigation;
mod opened;
mod part;
mod probe;
mod screen;
mod source;
mod spectrum;
mod stream;

pub use contents::{Chapter, Contents, DiscTitle, Kind, Track};
use decks::{Decks, Next};
pub(crate) use decode::{Format, Purpose, decode};
use equalizer::Bands;
pub use equalizer::{BANDS, Equalizer, MOST};
pub use level::{Level, Levels, ReplayGain};
use navigation::Navigation;
pub use navigation::{DiscAction, DiscMenu};
use opened::News;
pub use part::Part;
pub(crate) use probe::{opens, probe};
use screen::Core;
pub use screen::{Address, Screen};
use source::Title;
use spectrum::Showing;
pub use spectrum::{Moment, PARTS, POINTS, Sight, Spectrum};

/// How long dropping a [`Player`] waits for the sound device to be closed.
const CLOSE_TIME: Duration = Duration::from_secs(1);

/// The containers that are played, by `FFmpeg`'s names: those of the files that a scan lists. Others
/// can name files and addresses to play.
const CONTAINERS: &str = "format_whitelist=\"aac,aiff,ape,asf,avi,dsf,flac,flv,iff,matroska,\
                          mov,mp3,mpc,mpc8,mpeg,mpegts,ogg,tak,tta,wav,wv\"";

/// The same, with the subtitles that can be in files of their own.
const WITH_SUBTITLES: &str = "format_whitelist=\"aac,aiff,ape,asf,avi,dsf,flac,flv,iff,matroska,\
                              mov,mp3,mpc,mpc8,mpeg,mpegts,ogg,tak,tta,wav,wv,ass,microdvd,sami,srt,sup,\
                              vobsub,webvtt\"";

/// How much sound libmpv has ready for the sound system, which is heard before any change to it is.
/// Its own choice is twice that.
const BUFFER: Duration = Duration::from_millis(100);

/// How long the sound takes to go down to silence before it is stopped or paused, and to come
/// back. Cut off in the middle of a wave, it clicks. This is too short to be noticed as a fade.
const FADE: Duration = Duration::from_millis(30);

/// Time for the sound system to take up the silence after a fade.
const MARGIN: Duration = Duration::from_millis(40);

/// How the user wants all files to sound.
#[derive(Clone, Copy, Debug)]
struct Settings {
    volume: f64,
    replay_gain: ReplayGain,
    equalizer: Equalizer,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 100.0,
            replay_gain: ReplayGain::default(),
            equalizer: Equalizer::default(),
        }
    }
}

/// What libmpv does to the sound of a file that is to be this much louder or softer, also in each
/// band, and is to start with a crossfade of this length if it has one.
///
/// Its own use of the stored gain is for all sound that it still has ready, so that the end of a
/// file would already have the gain of the next one.
///
/// The last two filters fade. libmpv's own volume is the same for a whole block of sound, about
/// 20 ms, so that a fade with it consists of a few audible steps. All filters with a volume take 16
/// samples at a time, which `done` relies on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Filters {
    gain: f64,
    bands: Bands,
    crossfade: Option<Duration>,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            gain: 1.0,
            bands: Bands::default(),
            crossfade: None,
        }
    }
}

impl Display for Filters {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let start = self.crossfade.map_or_else(|| "1".to_owned(), rising);
        write!(
            f,
            "@level:lavfi=[{}asetnsamples=n=16:p=0,\
             volume@gain=volume={}:eval=frame:precision=float,\
             volume@crossfade=volume='{start}':eval=frame:precision=float,\
             volume@fade=volume=1:eval=frame:precision=float]",
            equalizer::filters(self.bands),
            self.gain
        )
    }
}

/// The levels from the one that a gain has now to this one. Without them, a change would click, also
/// one that comes while another one is still on its way, as when a slider is dragged.
fn toward(gain: f64) -> String {
    // `volume` is what this expression, or the one before it, had for the last samples.
    let start = "if(ld(0),0,st(1,volume))";
    format!("{start};ld(1)+({gain}-ld(1))*{}", done(FADE))
}

/// How much of a fade of this length is done, for the volume of a filter that starts now.
fn done(length: Duration) -> String {
    // The variables of an expression keep their values from one time to the next. They start at 0.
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

/// News about a file that is played.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// This file, the one to play [next](Player::set_next), has started. The one before it was
    /// played to its end, or is still heard for the rest of a crossfade.
    Follows,
    /// The length, which can be an estimate that gets better, and whether the file is seekable.
    Length(Duration, bool),
    /// What is available in the open file. It comes again when another track or title is
    /// [chosen](Player::choose) or the disc starts or finishes opening a menu.
    Opened(Contents),
    /// The disc did not open a menu. Titles can still be played directly.
    NoMenu(&'static str),
    /// The position in the file.
    Position(Duration),
    /// The new position after a jump requested with [`seek`](Player::seek), or in another
    /// [title](Player::choose_title).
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
    environment::keep_numbers();
    // SAFETY: The strings are valid and end in NUL. No other thread reads the locale meanwhile.
    unsafe {
        libc::setlocale(libc::LC_ALL, c"".as_ptr());
        libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
    }
}

/// A file to play, and what is known of it. Without the latter, it goes by its name and by the
/// values in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playable {
    /// Its absolute path.
    pub path: PathBuf,
    /// Whether it can be a video.
    pub video: bool,
    /// How loud it is, as stored in the library.
    pub levels: Levels,
    /// How long the whole file is, as stored in the library. Used for raw AAC and Ogg recordings.
    pub length: Option<Duration>,
    /// What is played of the file, if it is not all of it. News about it have the length, the
    /// positions and the chapters within this part, and so has a jump.
    pub part: Option<Part>,
    /// How far into that it begins. The user can go back to what is before it.
    pub from: Duration,
}

impl From<PathBuf> for Playable {
    fn from(path: PathBuf) -> Self {
        Self {
            video: Container::named(&path).is_some(),
            path,
            levels: Levels::default(),
            length: None,
            part: None,
            from: Duration::ZERO,
        }
    }
}

/// Tells when a [`Player`] has [closed](Player::closed) its files.
#[derive(Debug)]
pub struct Closed {
    player: Receiver<()>,
    spectrum: Option<Showing>,
}

impl Closed {
    /// Wait until then, but not for as long as a share can take that does not answer.
    pub fn wait(self) {
        let end = Instant::now() + 2 * CLOSE_TIME;
        // Nothing is ever sent. It ends as the engine, which waits as well, drops the other side.
        let _ = self.player.recv_timeout(2 * CLOSE_TIME);
        if let Some(spectrum) = self.spectrum {
            spectrum.wait(end);
        }
    }
}

enum Message {
    Screen(Core),
    Play(u64, Playable),
    /// What is to follow the file with this number.
    Next(u64, Option<Next>),
    Pause(bool),
    /// Go to this position of the file with this number.
    Seek(u64, Duration),
    /// Play this track of the file with this number, or none of that kind.
    Choose(u64, Kind, Option<i64>),
    /// Go to this title of the disc with this number.
    ChooseTitle(u64, i64),
    OpenMenu(u64),
    Navigate(u64, DiscAction),
    Stop,
    /// Drop this once each file is closed that is not needed any more.
    Close(Sender<()>),
    Volume(f64),
    ReplayGain(ReplayGain),
    Equalizer(Equalizer),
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

    /// Play a file instead of the current one. Return the number that news about it
    /// have, which grows with each file.
    #[must_use = "news about another file is not to be taken for news about this one"]
    pub fn play(&self, file: impl Into<Playable>) -> u64 {
        let number = self.next_number();
        self.newest.store(number, Ordering::Relaxed);
        self.send(Message::Play(number, file.into()));
        number
    }

    /// Have a file follow the one with the number `after`, or nothing without a file. This
    /// replaces what was to follow before. Return the number that news about the next file
    /// have, of which [`Event::Follows`] is the first.
    ///
    /// It follows without a gap or, with a `crossfade`, starts that long before the end of the
    /// other one, which goes down in volume while this one comes up. The crossfade is shorter for
    /// short files, and falls away if the next one cannot be opened in time. A video has none, and
    /// there can be a short gap before and after it.
    ///
    /// It does nothing if the file with the number `after` is over by then or was replaced.
    pub fn set_next(
        &self,
        after: u64,
        file: Option<impl Into<Playable>>,
        crossfade: Option<Duration>,
    ) -> u64 {
        let number = self.next_number();
        let next = file.map(|file| Next {
            number,
            file: file.into(),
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

    /// Play this one of the [titles](Contents::titles) of the disc with this number from its start.
    /// What follows the disc stays, and so does a pause.
    pub fn choose_title(&self, number: u64, title: i64) {
        self.send(Message::ChooseTitle(number, title));
    }

    /// Ask the disc for its menu.
    pub fn open_menu(&self, number: u64) {
        self.send(Message::OpenMenu(number));
    }

    /// Send input to the menu of this disc while it is on screen.
    pub fn navigate(&self, number: u64, action: DiscAction) {
        self.send(Message::Navigate(number, action));
    }

    /// Stop playing the file. Further news about it can only be earlier ones that were on their
    /// way.
    pub fn stop(&self) {
        self.send(Message::Stop);
    }

    /// Tell when each file is closed that is not to be played any more, such as after
    /// [`stop`](Self::stop). Until then, a network drive can keep it in its folder. The one exception
    /// is a next file without a crossfade that was given up while the current one plays: libmpv
    /// closes it as it opens another.
    #[must_use]
    pub fn closed(&self) -> Closed {
        let (open, closed) = mpsc::channel();
        self.send(Message::Close(open));
        Closed {
            player: closed,
            spectrum: None,
        }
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

    /// Make parts of the sound louder or softer from now on.
    pub fn set_equalizer(&self, equalizer: Equalizer) {
        self.send(Message::Equalizer(equalizer));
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
            Some(Message::Volume(volume)) => decks.set(|settings| settings.volume = volume),
            Some(Message::ReplayGain(gain)) => decks.set(|settings| settings.replay_gain = gain),
            Some(Message::Equalizer(equalizer)) => {
                decks.set(|settings| settings.equalizer = equalizer)
            }
            // Each file that is heard takes the time of a fade. Of several that wait, only the
            // last one is to be heard.
            Some(Message::Play(number, _)) if number < newest.load(Ordering::Relaxed) => Ok(()),
            Some(Message::Play(number, file)) => decks.play(number, file, send),
            Some(Message::Next(after, next)) => decks.set_next(after, next, send),
            Some(Message::Pause(paused)) => decks.pause(paused, send),
            Some(Message::Seek(number, position)) => decks.seek(number, position, send),
            Some(Message::Choose(number, kind, track)) => decks.choose(number, kind, track, send),
            Some(Message::ChooseTitle(number, title)) => decks.choose_title(number, title, send),
            Some(Message::OpenMenu(number)) => decks.open_menu(number, send),
            Some(Message::Navigate(number, action)) => {
                decks.navigate(number, action);
                Ok(())
            }
            Some(Message::Wake) => decks.take_events(send),
            Some(Message::Stop) => decks.stop(),
            Some(Message::Close(_open)) => {
                decks.close();
                Ok(())
            }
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
    /// Closed with it, for the screen, if there is one.
    running: Option<Sender<()>>,
    /// The current file, and the number that news about it have.
    file: Playable,
    number: u64,
    /// The disc that the file to play is or the current one is, and its title once that is open.
    disc: Option<Disc>,
    title: Option<Title>,
    /// Only present after an explicit request to use the disc's menus.
    navigation: Option<Navigation>,
    /// The length of the file where that of libmpv is wrong, see [`tags::stated_length`].
    stated: Cell<Option<Duration>>,
    /// Why the disc cannot be opened, as far as libmpv has said.
    cause: Cell<Option<&'static str>>,
    stage: Stage,
    /// The number of the file to play after the current one, and that file.
    next: Option<(u64, Playable)>,
    queued: Queued,
    /// Whether another player has what follows the current file. The end of that is not reported
    /// then, and the file waits as [`Stage::Ended`].
    followed: bool,
    /// The destination of a jump requested by the player bar or desktop, until mpv confirms it.
    seeking: Option<Duration>,
    settings: Settings,
    /// How many times as loud as it is libmpv plays the file that it opened last.
    gain: Cell<f64>,
    /// How much louder it plays each band of that.
    bands: Cell<Bands>,
    /// The crossfade that the file to open is to start with.
    crossfade: Cell<Option<Duration>>,
    /// What a file starts with, and goes on with from each place that the player goes to.
    filters: Cell<Filters>,
}

/// What libmpv does by itself at the end of the current file.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Queued {
    /// It stops.
    #[default]
    Nothing,
    /// It goes on with the next one.
    File,
    /// It does not come to that end, as the next one is the part of the same file right after this
    /// one, see [`flow`](Engine::flow).
    Part,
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
        settings: Settings,
        wake: Sender<Message>,
    ) -> Result<Self, Error> {
        let Core { mut mpv, running } = core;
        mpv.set_property("volume", settings.volume)?;
        opened::wait(&mpv)?;
        // As a whole number, this only comes when another second begins.
        mpv.observe_property("time-pos", Property::Int64, 0)?;
        mpv.observe_property("duration", Property::Double, 0)?;
        if video {
            mpv.observe_property("current-edition", Property::Int64, 0)?;
            navigation::observe(&mpv)?;
        }
        mpv.set_wakeup_callback(move || {
            let _ = wake.send(Message::Wake);
        });
        Ok(Self {
            mpv,
            video,
            running,
            file: Playable::default(),
            number: 0,
            disc: None,
            title: None,
            navigation: None,
            stated: Cell::new(None),
            cause: Cell::default(),
            stage: Stage::Over,
            next: None,
            queued: Queued::Nothing,
            followed: false,
            seeking: None,
            settings,
            gain: Cell::new(1.0),
            bands: Cell::default(),
            crossfade: Cell::default(),
            filters: Cell::default(),
        })
    }

    /// Have one of the [`Filters`] use this value for an option from what is added to the buffer
    /// next.
    fn change_filter(&self, filter: &str, option: &str, value: &str) -> Result<(), Error> {
        self.mpv
            .command("af-command", &["level", option, value, filter])
    }

    /// The same with the volume of one of them, which is a number or an expression.
    fn change_level(&self, name: &str, volume: &str) -> Result<(), Error> {
        self.change_filter(&format!("volume@{name}"), "volume", volume)
    }

    /// Have the sound go from silence to its level or the other way round, from what is added to
    /// the buffer next.
    fn fade(&self, up: bool) -> Result<(), Error> {
        let done = done(FADE);
        let level = if up { done } else { format!("1-{done}") };
        self.change_level("fade", &level)
    }

    /// Have the sound go down to silence, if there is any, and return whether it does. Without
    /// that, it can still be cut off.
    fn fade_out(&self) -> bool {
        let heard = !self.mpv.get_property("core-idle").unwrap_or(true);
        heard && self.fade(false).is_ok()
    }

    /// Have the sound go down to silence over a crossfade.
    fn fade_away(&self, length: Duration) -> Result<(), Error> {
        self.change_level("crossfade", &falling(length))
    }

    /// Have the file that waits at its start begin with a crossfade of this length.
    fn fade_in(&self, length: Duration) -> Result<(), Error> {
        if self.filters.get().crossfade == Some(length) {
            return Ok(());
        }
        // The sound that is ready has the start of another one.
        self.go_to(Duration::ZERO, Some(length))
    }

    fn set_paused(&self, paused: bool) -> Result<(), Error> {
        self.mpv.set_property("pause", paused)
    }

    /// Where the player is in what is played of the file, in seconds, if there is any sound yet.
    fn known_position(&self) -> Option<f64> {
        let position = self.mpv.get_property("time-pos").ok()?;
        let title = self.title.as_ref();
        let position = title.map_or(position, |title| title.position(position));
        Some((position - self.origin().as_secs_f64()).max(0.0))
    }

    fn position(&self) -> f64 {
        self.known_position().unwrap_or(0.0)
    }

    /// Where in the file the part of it starts that is played.
    fn origin(&self) -> Duration {
        self.file.part.unwrap_or_default().start
    }

    /// The length of what is played of the file.
    fn length(&self) -> Option<Duration> {
        self.file
            .part
            .unwrap_or_default()
            .length(self.whole_length())
    }

    fn whole_length(&self) -> Option<Duration> {
        let known = self.title.as_ref().map(|title| title.length);
        if let Some(length) = known.or(self.stated.get()) {
            return Some(length);
        }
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
        self.set_filters(crossfade)?;
        let seconds = (self.origin() + position).as_secs_f64().to_string();
        self.mpv.command("seek", &[&seconds, "absolute+exact"])
    }

    /// Have libmpv not go on with the next file, as a file stops. That would start at its full
    /// level while the sound goes down.
    fn end_queue(&self) -> Result<(), Error> {
        if self.queued == Queued::File {
            self.mpv.command("playlist-clear", &[])?;
        }
        Ok(())
    }

    /// Stop at once, and forget about the file and the next one.
    fn give_up(&mut self) -> Result<(), Error> {
        self.close_file()?;
        self.navigation = None;
        self.stage = Stage::Over;
        self.next = None;
        self.queued = Queued::Nothing;
        self.followed = false;
        Ok(())
    }

    /// Whether libmpv has closed the file, for which it takes a moment after it is told to stop. It
    /// knows the path until then, while `idle-active` changes at once.
    fn is_closed(&self) -> bool {
        self.mpv.get_property::<String>("path").is_err()
    }

    /// Play a file, or wait at its start. The player must have none, or have given it up.
    fn play(&mut self, number: u64, file: Playable, paused: bool) -> Result<(), Error> {
        self.crossfade.set(None);
        self.load(number, file, paused)
    }

    /// Open a file and wait at its start, which is to be that of a crossfade. For a short file, it
    /// is shorter.
    fn open(&mut self, number: u64, file: Playable, crossfade: Duration) -> Result<(), Error> {
        self.crossfade.set(Some(crossfade));
        self.load(number, file, true)
    }

    fn load(&mut self, number: u64, file: Playable, paused: bool) -> Result<(), Error> {
        self.navigation = None;
        self.number = number;
        self.file = file;
        self.set_paused(paused)?;
        self.start_file(None)
    }

    /// Open the current file, which can be a disc with this one of its titles.
    fn start_file(&mut self, title: Option<i64>) -> Result<(), Error> {
        self.stage = Stage::Waiting;
        self.title = None;
        self.cause.set(None);
        if self.video {
            // mpv can fall back to ordinary playback with just a warning.
            opened::listen(
                &self.mpv,
                if self.navigation.is_some() {
                    c"warn"
                } else {
                    c"error"
                },
            )?;
            // libmpv would look for the tracks that were chosen of the file before.
            for kind in Kind::ALL {
                self.mpv.set_property(kind.property(), "auto")?;
            }
            source::play(
                &self.mpv,
                &self.file.path,
                self.disc.as_ref(),
                title,
                self.navigation.as_ref().map(|nav| nav.look),
            )
        } else {
            self.mpv
                .command("loadfile", &[&source::address(&self.file.path)])
        }
    }

    /// Have libmpv close the file, whose further events are about nothing.
    fn close_file(&mut self) -> Result<(), Error> {
        self.mpv.command("stop", &[])?;
        while self.event().is_some() {}
        self.seeking = None;
        Ok(())
    }

    /// Play another title of the disc, or wait at its start if playing is paused.
    fn choose_title(&mut self, title: i64, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        self.close_file()?;
        self.navigation = None;
        self.file.from = Duration::ZERO;
        send(self.number, Event::Sought(Duration::ZERO));
        self.start_file(Some(title))
    }

    /// Go on with this file, or leave that to another player if the current one is `followed`.
    /// Return whether that still concerned the current file.
    fn set_next(
        &mut self,
        after: u64,
        next: Option<(u64, Playable)>,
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
        if self.queued != Queued::Nothing || !ended && self.stage != Stage::Playing {
            return Ok(());
        }
        let in_time = !ended && self.left().is_some_and(|left| left > part::DECIDED);
        if let Some((_, file)) = &self.next
            && in_time
            && self.file.goes_on_in(file)
        {
            part::set_end(&self.mpv, file.part)?;
            self.queued = Queued::Part;
        } else if let Some((_, file)) = &self.next {
            // If the current file has just come to its end, this starts the next one.
            self.mpv
                .command("loadfile", &[&source::address(&file.path), "append-play"])?;
            self.queued = Queued::File;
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
        match self.queued {
            Queued::Nothing => {}
            Queued::File => {
                self.mpv.command("playlist-clear", &[])?;
                self.take_events(send)?;
                // The start of the next one would be among the events.
                if self.queued == Queued::File && self.stage == Stage::Waiting {
                    self.stage = Stage::Ended;
                }
            }
            Queued::Part => part::set_end(&self.mpv, self.file.part)?,
        }
        self.queued = Queued::Nothing;
        Ok(())
    }

    /// Follow a transition inside the file, to its next part or a disc menu. Return how
    /// long it can wait for the next check if there is no news in the meantime.
    fn flow(&mut self, send: &impl Fn(u64, Event)) -> Result<Option<Duration>, Error> {
        if self.navigation.is_some() {
            return self.await_menu(send);
        }
        // After a jump, it takes a moment until the position is the new one.
        let settled = self.stage == Stage::Playing && self.seeking.is_none();
        if self.queued != Queued::Part || !settled {
            return Ok(None);
        }
        // What changes the sound is heard that much later.
        let left = self.left().map(|left| left.saturating_sub(BUFFER));
        if left.is_some_and(|left| left.is_zero()) {
            self.follow(send)?;
            return Ok(None);
        }
        Ok(left)
    }

    /// The next part of the file is the current one from now on.
    fn follow(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        self.queued = Queued::Nothing;
        if let Some((number, file)) = self.next.take() {
            self.number = number;
            self.file = file;
            send(number, Event::Follows);
            self.introduce(send);
            // It can have a gain of its own.
            self.change_sound()?;
        }
        Ok(())
    }

    /// Tell of a file or a part that was already open before it was the current one.
    fn introduce(&self, send: &impl Fn(u64, Event)) {
        send(self.number, Event::Opened(self.contents()));
        self.tell("duration", send);
        self.tell("time-pos", send);
    }

    fn contents(&self) -> Contents {
        if self.in_menu() {
            return contents::menu(&self.mpv, DiscMenu::Shown);
        }
        let mut contents = contents::read(&self.mpv, &self.file);
        if self.navigation.is_some() {
            // Keep the picture in place while the video tracks change.
            contents.picture = true;
        }
        if self.disc.is_some()
            && self.running.is_some()
            && contents.picture
            && navigation::supported(&self.mpv)
        {
            contents.menu = self.menu();
        }
        contents
    }

    /// Play this track, or none of its kind.
    fn choose(&self, kind: Kind, track: Option<i64>) -> Result<(), Error> {
        let track = track.map_or_else(|| "no".to_owned(), |track| track.to_string());
        self.mpv.set_property(kind.property(), track.as_str())?;
        if kind != Kind::Audio {
            return Ok(());
        }
        self.changed_track()
    }

    /// Each track can have a gain of its own. libmpv also starts the filters again, and has only
    /// what they were given at first, not what has changed since.
    fn changed_track(&self) -> Result<(), Error> {
        self.gain.set(self.factor(CURRENT));
        self.bands.set(self.settings.equalizer.bands);
        self.set_filters(None)
    }

    fn set(&mut self, settings: Settings) -> Result<(), Error> {
        let before = std::mem::replace(&mut self.settings, settings);
        if before.volume.to_bits() != settings.volume.to_bits() {
            self.mpv.set_property("volume", settings.volume)?;
        }
        if self.stage != Stage::Playing {
            // The file gets the others when it is opened, or once it plays.
            return Ok(());
        }
        self.change_sound()
    }

    /// Have the file with this track start with its own gain.
    fn start_level(&self, track: &str) -> Result<(), Error> {
        self.gain.set(self.factor(track));
        self.bands.set(self.settings.equalizer.bands);
        let crossfade = self.crossfade.take().map(|crossfade| {
            let most = self.length().map(|length| length / decks::PART);
            most.map_or(crossfade, |most| crossfade.min(most))
        });
        self.set_filters(crossfade)
    }

    /// How many times as loud the file is to be with this track.
    fn factor(&self, track: &str) -> f64 {
        let Settings {
            replay_gain,
            equalizer,
            ..
        } = self.settings;
        replay_gain.factor(self.file.levels, &self.mpv, track) * equalizer.factor()
    }

    /// Give the file that plays its gain and its bands, if a setting or the track has changed. A
    /// fade goes on meanwhile.
    fn change_sound(&self) -> Result<(), Error> {
        let gain = self.factor(CURRENT);
        let before = self.gain.replace(gain);
        let bands = self.settings.equalizer.bands;
        let bands_before = self.bands.replace(bands);
        let rate = self.mpv.get_property("audio-params/samplerate");
        let rate = rate.unwrap_or(f64::INFINITY);
        let change = || {
            if gain.to_bits() != before.to_bits() {
                self.change_level("gain", &toward(gain))?;
            }
            equalizer::changes(bands_before, bands, rate)
                .try_for_each(|(filter, option, value)| self.change_filter(&filter, option, &value))
        };
        // The filters take no command before they had some sound.
        change().or_else(|_| self.set_filters(self.filters.get().crossfade))
    }

    /// Have the file that plays or is opened start again with these [`Filters`].
    fn set_filters(&self, crossfade: Option<Duration>) -> Result<(), Error> {
        let filters = Filters {
            gain: self.gain.get(),
            bands: self.bands.get(),
            crossfade,
        };
        if self.filters.get() != filters {
            self.mpv.set_property("af", filters.to_string().as_str())?;
            self.filters.set(filters);
        }
        Ok(())
    }

    /// The length of the file that was opened, if that of libmpv is wrong.
    fn stated_length(&self) -> Option<Duration> {
        let container: String = self.mpv.get_property("file-format").ok()?;
        if matches!(container.as_str(), "aac" | "ogg") {
            // libmpv can miss whole streams of a chained Ogg file. Finding the length of
            // one of these or of raw AAC again can take a look at the whole file.
            return self.file.length.filter(|length| !length.is_zero());
        }
        tags::stated_length(&self.file.path, &container)
    }

    /// The next event, if there is one. Before that, a file that was opened gets its gain.
    fn event(&self) -> Option<Result<MpvEvent<'_>, Error>> {
        loop {
            match opened::next(&self.mpv, 0.0)? {
                News::Event(event) => return Some(event),
                News::Said(text) => {
                    if let Some(nav) = &self.navigation {
                        nav.warning(text);
                    }
                    self.cause
                        .set(self.cause.get().or_else(|| disc::cause(text)));
                }
                News::Opened(opened) => {
                    self.stated.set(self.stated_length());
                    // Without it, the whole file is played.
                    let _ = part::choose(&self.mpv, &self.file);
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
        let mut refresh = false;
        let mut restarted = false;
        while let Some(event) = self.event() {
            match event {
                Ok(MpvEvent::StartFile) => self.started(send),
                Ok(MpvEvent::FileLoaded) if self.stage == Stage::Opening => {
                    self.stage = Stage::Playing;
                    if self.navigation.is_some() {
                        refresh = true;
                        continue;
                    }
                    if let Some(disc) = &self.disc {
                        self.title = Some(Title::opened(&self.mpv, disc)?);
                    }
                    // The setting can have changed since the file was opened.
                    self.change_sound()?;
                    // A short file can be over soon.
                    self.queue(send)?;
                    send(self.number, Event::Opened(self.contents()));
                    self.tell("duration", send);
                }
                Ok(MpvEvent::Seek) if self.stage == Stage::Playing => {
                    restarted = false;
                    if let Some(title) = &mut self.title {
                        title.jump();
                    }
                    // In menu mode refresh_disc reports the jump when playback restarts.
                    if self.navigation.is_none()
                        && let Some(position) = self.seeking.take()
                    {
                        // This event means the absolute, exact seek has happened. The sampled
                        // clock can still include the audio output delay while it starts up again.
                        let position = self
                            .length()
                            .map_or(position, |length| position.min(length));
                        send(self.number, Event::Sought(position));
                    }
                }
                Ok(MpvEvent::PropertyChange { name, change, .. })
                    if self.stage == Stage::Playing =>
                {
                    if self.navigation.is_some() && name != "time-pos" {
                        refresh = true;
                        continue;
                    }
                    let name = name.to_owned();
                    let value = match change {
                        PropertyData::Int64(value) => Some(value),
                        _ => None,
                    };
                    let title = self.title.as_mut().zip(value);
                    if self.navigation.is_none()
                        && title.is_some_and(|(title, value)| title.is_over(&name, value))
                    {
                        self.close_file()?;
                        self.ended(send)?;
                    } else {
                        // The event can still have what the file before had.
                        self.tell(&name, send);
                    }
                }
                Ok(MpvEvent::PlaybackRestart) if self.navigation.is_some() => {
                    refresh = true;
                    restarted = true;
                }
                Ok(MpvEvent::VideoReconfig | MpvEvent::AudioReconfig)
                    if self.navigation.is_some() =>
                {
                    refresh = true;
                }
                Ok(MpvEvent::EndFile(mpv_end_file_reason::Eof)) if self.stage.current() => {
                    self.ended(send)?;
                }
                Err(_) if self.stage == Stage::Opening && self.navigation.is_some() => {
                    // This disc played directly before opening it in Blu-ray menu mode failed.
                    self.close_file()?;
                    self.navigation = None;
                    self.start_file(None)?;
                    send(self.number, Event::NoMenu(navigation::no_menu()));
                }
                // Nothing else that is asked of libmpv answers with an error event.
                Err(error) if self.stage.current() => {
                    // libmpv would go on with the next file. It says the cause until then.
                    self.give_up()?;
                    send(self.number, self.failure(&error));
                }
                Ok(_) | Err(_) => {}
            }
        }
        if self.stage == Stage::Playing
            && let Some(reason) = self.navigation.as_ref().and_then(Navigation::fallback)
        {
            self.navigation = None;
            self.title = self
                .disc
                .as_ref()
                .map(|disc| Title::current(&self.mpv, disc));
            self.introduce(send);
            send(self.number, Event::NoMenu(reason));
        } else if refresh && self.stage == Stage::Playing {
            self.refresh_disc(restarted, send)?;
        }
        Ok(())
    }

    /// The file has come to its end.
    fn ended(&mut self, send: &impl Fn(u64, Event)) -> Result<(), Error> {
        if self.queued == Queued::Part {
            // It was too late for playing on into the next one.
            self.queued = Queued::Nothing;
            self.stage = Stage::Ended;
            return self.queue(send);
        }
        if self.queued == Queued::File {
            self.stage = Stage::Waiting;
        } else if self.followed {
            self.stage = Stage::Ended;
        } else {
            self.stage = Stage::Over;
            self.next = None;
            send(self.number, Event::Ended);
        }
        Ok(())
    }

    /// Report the length of the file or the position in it, by the name of the property.
    fn tell(&self, name: &str, send: &impl Fn(u64, Event)) {
        let news = if name == "duration" {
            if self.in_menu() {
                return send(self.number, Event::Length(Duration::ZERO, false));
            }
            let length = self.length().unwrap_or_default();
            let seekable = self.mpv.get_property("seekable").unwrap_or(false);
            Event::Length(length, seekable)
        } else if name == "time-pos" && !self.in_menu() {
            let position = self.known_position();
            let Some(position) =
                position.and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
            else {
                return;
            };
            Event::Position(position)
        } else {
            return;
        };
        send(self.number, news);
    }

    /// A file was started: the current one, or the next one after it.
    fn started(&mut self, send: &impl Fn(u64, Event)) {
        if self.stage != Stage::Waiting {
            return;
        }
        self.stage = Stage::Opening;
        self.stated.set(None);
        self.seeking = None;
        if std::mem::take(&mut self.queued) == Queued::File
            && let Some((number, file)) = self.next.take()
        {
            self.number = number;
            self.file = file;
            send(number, Event::Follows);
        }
    }

    /// Why the file could not be played. An error of libmpv does not say why it could not open a
    /// file.
    fn failure(&self, error: &Error) -> Event {
        match (source::check(&self.file.path), error) {
            (Err(error), _) => Event::Unplayable(access_reason(&error)),
            (Ok(()), Error::Raw(mpv_error::LoadingFailed | mpv_error::UnknownFormat))
                if let Some(disc) = &self.disc =>
            {
                Event::Unplayable(translation::find(disc.failure(self.cause.get())).to_owned())
            }
            (Ok(()), Error::Raw(mpv_error::NothingToPlay))
                if self.video && self.running.is_none() =>
            {
                Event::Unplayable(
                    tr!(
                        // Translators: A reason why the video could not be played.
                        "it has no sound, and its picture cannot be shown"
                    )
                    .to_owned(),
                )
            }
            (Ok(()), Error::Raw(mpv_error::AoInitFailed)) => {
                Event::Failed(
                    tr!(
                        // Translators: A reason why a song or video could not be played.
                        "no sound device could be opened"
                    )
                    .to_owned(),
                )
            }
            (Ok(()), error) => Event::Unplayable(reason(error)),
        }
    }
}

/// A libmpv that plays files as they are heard, with the picture of videos or without.
fn core(output: Output, picture: bool) -> Result<Mpv, Error> {
    let mpv = Mpv::with_initializer(|options| {
        options.set_option("audio-client-name", "Media Organizer")?;
        options.set_option("audio-buffer", BUFFER.as_secs_f64())?;
        options.set_option("af", Filters::default().to_string().as_str())?;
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
    })?;
    source::add_own(&mpv)?;
    Ok(mpv)
}

/// Have libmpv draw the picture of videos where the window wants it.
fn with_picture(options: &MpvInitializer) -> Result<(), Error> {
    options.set_option("video", "auto")?;
    options.set_option("vo", "libmpv")?;
    // The cover of a song is none.
    options.set_option("audio-display", "no")?;
    // Of the files beside a video, those with its name and perhaps a language are its subtitles.
    options.set_option("autoload-files", "yes")?;
    options.set_option("sub-auto", "exact")?;
    options.set_option("audio-file-auto", "no")?;
    options.set_option("cover-art-auto", "no")?;
    options.set_option("demuxer-lavf-o", WITH_SUBTITLES)?;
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
    match known_reason(error) {
        Some(text) => translation::find(text).to_owned(),
        None => reported(error),
    }
}

/// When probing files, the library stores the original message.
fn english_reason(error: &Error) -> String {
    known_reason(error).map_or_else(
        || format!("the player reported an error ({error})"),
        str::to_owned,
    )
}

fn known_reason(error: &Error) -> Option<&'static str> {
    match *error {
        Error::Raw(mpv_error::UnknownFormat | mpv_error::LoadingFailed) => Some(tr_mark!(
            // Translators: In “The file cannot be played: {reason}”. “It” is the file.
            "it is not a recognized audio or video file"
        )),
        Error::Raw(mpv_error::NothingToPlay) => Some(tr_mark!(
            // Translators: In “The file cannot be played: {reason}”. “It” is the file.
            "it has no audio or video that can be played"
        )),
        _ => None,
    }
}

/// Translate the player's own messages, leaving details supplied by libmpv alone.
pub(crate) fn display_reason(reason: &str) -> Cow<'_, str> {
    if let Some(error) = reason
        .strip_prefix("the player reported an error (")
        .and_then(|s| s.strip_suffix(')'))
    {
        return reported(error).into();
    }
    translation::find(reason).into()
}

fn reported(error: impl Display) -> String {
    tr!(
        // Translators: A reason in “The file cannot be played: {reason}”. The error is from libmpv.
        "the player reported an error ({error})",
        error
    )
}

#[cfg(test)]
mod tests;
