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
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

use libmpv2::{
    Error, Format, Mpv,
    events::{Event as MpvEvent, PropertyData},
    mpv_end_file_reason, mpv_error,
};

use crate::issues::access_reason;

/// How long dropping a [`Player`] waits for the sound device to be closed.
const CLOSE_TIME: Duration = Duration::from_secs(1);

/// The containers that are played, by `FFmpeg`'s names: those of the files that
/// [`EXTENSIONS`](crate::folder::EXTENSIONS) lists. Others can name files and addresses to play.
const CONTAINERS: &str = r#"format_whitelist="aiff,ape,flac,mov,mp3,ogg,wav,wv""#;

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
    /// The length in whole seconds, which can be an estimate that gets better.
    Length(u64),
    /// The seconds played.
    Position(u64),
    /// The file was played to its end.
    Ended,
    /// The file could not be played, or not to its end, for this reason.
    Unplayable(String),
    /// No file can be played at the moment, for this reason.
    Failed(String),
}

/// Plays one audio file at a time.
#[derive(Debug)]
pub struct Player {
    /// The number of files played so far, which is the number of the current one.
    played: Cell<u64>,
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
    Pause(bool),
    Stop,
    Volume(f64),
    /// libmpv has events.
    Wake,
    Quit,
}

impl Player {
    /// Start the engine thread, which passes news to `send`, each with the number that
    /// [`play`](Self::play) gave the file. libmpv itself starts with the first file.
    ///
    /// # Panics
    ///
    /// Panics if the thread cannot be started.
    pub fn new(output: Output, send: impl Fn(u64, Event) + Send + 'static) -> Self {
        let (messages, inbox) = mpsc::channel();
        let (running, ended) = mpsc::channel();
        let wake = messages.clone();
        thread::Builder::new()
            .name("player".into())
            .spawn(move || {
                run(output, &inbox, &wake, &send);
                drop(running);
            })
            .expect("player thread starts");
        Self {
            played: Cell::new(0),
            messages,
            ended,
        }
    }

    /// Play the file at `path`, an absolute path, from its start instead of the current one.
    /// Return the number that news about it have.
    pub fn play(&self, path: PathBuf) -> u64 {
        let number = self.played.get() + 1;
        self.played.set(number);
        self.send(Message::Play(number, path));
        number
    }

    /// Pause, or go on from where the file was paused.
    pub fn pause(&self, paused: bool) {
        self.send(Message::Pause(paused));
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
    wake: &Sender<Message>,
    send: &impl Fn(u64, Event),
) {
    let mut volume = 100.0;
    let mut current = 0;
    let mut engine = None;
    while let Ok(message) = inbox.recv() {
        let result = match (message, &mut engine) {
            (Message::Quit, _) => return,
            (Message::Volume(new), engine) => {
                volume = new;
                engine
                    .as_mut()
                    .map_or(Ok(()), |engine: &mut Engine| engine.set_volume(volume))
            }
            (Message::Play(number, path), engine) => {
                current = number;
                let started = match engine.take() {
                    Some(engine) => Ok(engine),
                    None => Engine::start(output, volume, wake.clone()),
                };
                started.and_then(|started| engine.insert(started).play(path))
            }
            (Message::Pause(paused), Some(engine)) => engine.mpv.set_property("pause", paused),
            (Message::Wake, Some(engine)) => {
                engine.take_events(|event| send(current, event));
                Ok(())
            }
            (Message::Stop, Some(engine)) => engine.stop(),
            (Message::Pause(_) | Message::Stop | Message::Wake, None) => Ok(()),
        };
        if let Err(error) = result {
            send(current, Event::Failed(reason(&error)));
        }
    }
}

struct Engine {
    mpv: Mpv,
    file: PathBuf,
    /// Whether events are about this file rather than about the one before it.
    started: bool,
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
    fn start(output: Output, volume: f64, wake: Sender<Message>) -> Result<Self, Error> {
        let mut mpv = Mpv::with_initializer(|options| {
            options.set_option("audio-client-name", "Media Organizer")?;
            options.set_option("volume", volume)?;
            // Pictures in the files, and files beside them, are not to be opened.
            options.set_option("video", "no")?;
            options.set_option("autoload-files", "no")?;
            // What is a playlist or script is not followed to other files and servers.
            options.set_option("demuxer", "lavf")?;
            options.set_option("demuxer-lavf-o", CONTAINERS)?;
            options.set_option("load-scripts", false)?;
            options.set_option("ytdl", false)?;
            if output == Output::Silent {
                options.set_option("ao", "null")?;
            }
            Ok(())
        })?;
        mpv.observe_property("time-pos", Format::Int64, 0)?;
        mpv.observe_property("duration", Format::Int64, 0)?;
        mpv.set_wakeup_callback(move || {
            let _ = wake.send(Message::Wake);
        });
        Ok(Self {
            mpv,
            file: PathBuf::new(),
            started: false,
        })
    }

    fn stop(&mut self) -> Result<(), Error> {
        self.mpv.command("stop", &[])?;
        while self.mpv.wait_event(0.0).is_some() {}
        self.started = false;
        Ok(())
    }

    fn play(&mut self, file: PathBuf) -> Result<(), Error> {
        // No earlier file starts after this, so the next start is this file's.
        self.stop()?;
        let address = address(&file);
        self.file = file;
        self.mpv.set_property("pause", false)?;
        self.mpv.command("loadfile", &[&address])
    }

    fn set_volume(&self, volume: f64) -> Result<(), Error> {
        self.mpv.set_property("volume", volume)
    }

    fn take_events(&mut self, send: impl Fn(Event)) {
        while let Some(event) = self.mpv.wait_event(0.0) {
            let news = match event {
                Ok(MpvEvent::StartFile) => {
                    self.started = true;
                    continue;
                }
                Ok(MpvEvent::PropertyChange {
                    name,
                    change: PropertyData::Int64(seconds),
                    ..
                }) => {
                    let seconds = u64::try_from(seconds).unwrap_or(0);
                    if name == "duration" {
                        Event::Length(seconds)
                    } else {
                        Event::Position(seconds)
                    }
                }
                Ok(MpvEvent::EndFile(mpv_end_file_reason::Eof)) => Event::Ended,
                // Nothing else that is asked of libmpv answers with an error event.
                Err(error) => self.failure(&error),
                Ok(_) => continue,
            };
            let ended = !matches!(news, Event::Length(_) | Event::Position(_));
            if self.started {
                send(news);
                self.started = !ended;
            }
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
mod tests {
    use std::{cell::RefCell, ffi::OsStr, fs, time::Instant};

    use rustix::fs::{CWD, Mode};

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(20);

    fn player() -> (Player, Receiver<(u64, Event)>) {
        let (send, events) = mpsc::channel();
        let player = Player::new(Output::Silent, move |number, event| {
            let _ = send.send((number, event));
        });
        (player, events)
    }

    /// Wait for an event that `found` accepts, and return it with those before it. All have to be
    /// about the file with this number.
    fn wait(
        events: &Receiver<(u64, Event)>,
        number: u64,
        found: impl Fn(&Event) -> bool,
    ) -> Vec<Event> {
        let mut seen = Vec::new();
        while !seen.last().is_some_and(&found) {
            match events.recv_timeout(TIMEOUT) {
                Ok((about, event)) => {
                    assert_eq!(about, number, "{event:?} after {seen:?}");
                    seen.push(event);
                }
                Err(error) => panic!("{error} after {seen:?}"),
            }
        }
        seen
    }

    fn over(event: &Event) -> bool {
        !matches!(event, Event::Length(_) | Event::Position(_))
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn every_kind_of_file_plays_to_its_end() {
        let (player, events) = player();
        for kind in ["aiff", "flac", "m4a", "mp3", "ogg", "opus", "wav", "wv"] {
            let number = player.play(fixture(&format!("tone.{kind}")));
            // They are so short that they can be over before their length and position are asked for.
            let seen = wait(&events, number, over);
            assert_eq!(seen.last(), Some(&Event::Ended), "{kind}: {seen:?}");
        }
    }

    #[test]
    fn a_file_is_paused_continued_and_replaced() {
        let dir = tempfile::tempdir().unwrap();
        // Not Unicode, and with characters that mean something in an address.
        let name = OsStr::from_bytes(b"50% #1? \xe9 \xc3\xa9.flac");
        let path = dir.path().join(name);
        fs::copy(fixture("../playback/silence.flac"), &path).unwrap();
        let (player, events) = player();
        player.set_volume(30.0);
        let long = player.play(path);
        let seen = wait(&events, long, |event| *event == Event::Position(1));
        assert!(seen.contains(&Event::Length(60)), "{seen:?}");

        player.pause(true);
        // It may have come to the next second by now, but not to another one.
        let more = events.recv_timeout(Duration::from_millis(1500));
        assert!(events.recv_timeout(Duration::from_millis(1500)).is_err());
        let last = match more {
            Ok((_, Event::Position(position))) => position,
            _ => 1,
        };
        player.pause(false);
        wait(&events, long, |event| *event == Event::Position(last + 1));

        // The end of a file that is replaced is not reported, and its pause goes with it.
        player.pause(true);
        for _ in 0..2 {
            let short = player.play(fixture("tone.flac"));
            let mut after = wait_for_number(&events, short);
            if !over(&after) {
                after = wait(&events, short, over).pop().unwrap();
            }
            assert_eq!(after, Event::Ended);
        }
        assert!(events.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn a_failure_is_noticed_however_late_the_events_are_taken() {
        let (wake, _inbox) = mpsc::channel();
        let mut engine = Engine::start(Output::Silent, 100.0, wake).unwrap();
        for _ in 0..2 {
            engine.play("/gone.mp3".into()).unwrap();
            let events = RefCell::new(Vec::new());
            let start = Instant::now();
            while events.borrow().is_empty() && start.elapsed() < TIMEOUT {
                // Usually plenty for libmpv to give up on the file.
                thread::sleep(Duration::from_millis(200));
                engine.take_events(|event| events.borrow_mut().push(event));
            }
            let expected = [Event::Unplayable("not found".to_owned())];
            assert_eq!(events.into_inner(), expected);
        }
    }

    #[test]
    fn files_beside_the_one_that_is_played_are_not_opened() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.flac");
        fs::copy(fixture("tone.flac"), &path).unwrap();
        // Opening a pipe that nothing writes to takes forever.
        for name in ["song.jpg", "cover.jpg", "song.srt", "song.mka"] {
            let mode = Mode::RUSR | Mode::WUSR;
            rustix::fs::mkfifoat(CWD, dir.path().join(name), mode).unwrap();
        }
        let (player, events) = player();
        let number = player.play(path);
        assert_eq!(wait(&events, number, over).last(), Some(&Event::Ended));
    }

    /// Wait for the first event about the file with this number.
    fn wait_for_number(events: &Receiver<(u64, Event)>, number: u64) -> Event {
        loop {
            let (about, event) = events.recv_timeout(TIMEOUT).unwrap();
            if about == number {
                return event;
            }
        }
    }

    #[test]
    fn a_file_that_cannot_be_played_gives_the_reason() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("text.mp3");
        fs::write(&text, "not audio").unwrap();
        // These would play the file they name, which could also be on a server.
        fs::copy(fixture("tone.mp3"), dir.path().join("tone.mp3")).unwrap();
        let playlists = [
            ("m3u.mp3", "#EXTM3U\ntone.mp3\n"),
            ("concat.mp3", "ffconcat version 1.0\nfile tone.mp3\n"),
            (
                "dash.mp3",
                r#"<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" type="static"
                    mediaPresentationDuration="PT1S"><Period><AdaptationSet mimeType="audio/mp4">
                    <Representation id="1" bandwidth="1"><BaseURL>tone.mp3</BaseURL>
                    </Representation></AdaptationSet></Period></MPD>"#,
            ),
        ];
        let unknown = "it is not a recognized audio file";
        let playlists = playlists.map(|(name, text)| {
            let path = dir.path().join(name);
            fs::write(&path, text).unwrap();
            (path, unknown)
        });
        let (player, events) = player();
        let gone = dir.path().join("gone.mp3");
        let files = [(gone, "not found"), (text, unknown)];
        for (path, reason) in files.into_iter().chain(playlists) {
            let number = player.play(path.clone());
            let seen = wait(&events, number, over);
            assert_eq!(seen, [Event::Unplayable(reason.to_owned())], "{path:?}");
        }
        let number = player.play(fixture("tone.mp3"));
        assert_eq!(wait(&events, number, over).last(), Some(&Event::Ended));
    }
}
