use std::{cell::RefCell, ffi::OsStr, fs, time::Instant};

use rustix::fs::{CWD, Mode};

use super::*;
use crate::tags::{self, Custom, CustomId, CustomTag, Field};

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
fn a_file_goes_on_from_another_place() {
    let (player, events) = player();
    let number = player.play(fixture("../playback/silence.flac"));
    let next = player.set_next(number, Some(fixture("tone.flac")));
    wait(&events, number, |event| *event == Event::Position(1));
    player.seek(number, 40);
    wait(&events, number, |event| *event == Event::Sought);
    wait(&events, number, |event| *event == Event::Position(41));
    player.pause(true);
    player.seek(number, 10);
    wait(&events, number, |event| *event == Event::Sought);
    // The first one can still be the place itself.
    player.pause(false);
    wait(&events, number, |event| *event == Event::Position(11));
    // What follows still does, and a late wish for the file before it changes nothing.
    player.seek(number, 59);
    wait(&events, number, |event| *event == Event::Sought);
    while wait_for_number(&events, next) != Event::Follows {}
    player.seek(number, 0);
    while wait_for_number(&events, next) != Event::Ended {}
}

#[test]
fn a_stopped_file_is_not_heard_of_again() {
    let (player, events) = player();
    let number = player.play(fixture("../playback/silence.flac"));
    wait(&events, number, |event| *event == Event::Position(1));
    player.stop();
    while events.recv_timeout(Duration::from_millis(500)).is_ok() {}
    assert!(events.recv_timeout(Duration::from_millis(1200)).is_err());
}

#[test]
fn only_the_last_of_several_files_is_played() {
    let (player, events) = player();
    let start = Instant::now();
    let files = 200;
    for _ in 1..files {
        let _ = player.play(fixture("../playback/silence.flac"));
    }
    let number = player.play(fixture("tone.flac"));
    assert_eq!(number, files);
    while wait_for_number(&events, number) != Event::Ended {}
    // Each one that was heard would take the time of a fade.
    assert!(start.elapsed() < FADE * files.try_into().unwrap());
}

#[test]
fn the_sound_can_fade_while_a_file_is_played() {
    let (wake, inbox) = mpsc::channel();
    let mut engine = Engine::start(Output::Silent, 100.0, ReplayGain::Off, wake).unwrap();
    engine.play(1, fixture("../playback/silence.flac")).unwrap();
    let start = Instant::now();
    while engine.mpv.get_property("core-idle").unwrap_or(true) {
        assert!(start.elapsed() < TIMEOUT);
        let _ = inbox.recv_timeout(Duration::from_millis(20));
    }
    for up in [false, true] {
        engine.fade(up).unwrap();
    }
}

impl Engine {
    /// Have the sound go into a file.
    fn record(&self, samples: &Path) {
        for (name, value) in [
            ("ao", "pcm"),
            ("ao-pcm-file", samples.to_str().unwrap()),
            ("ao-pcm-waveheader", "no"),
            ("audio-format", "float"),
        ] {
            self.mpv.set_property(name, value).unwrap();
        }
    }
}

fn read_samples(path: &Path) -> Vec<f32> {
    let samples = fs::read(path).unwrap();
    let (samples, _) = samples.as_chunks();
    let samples = samples.iter().map(|sample| f32::from_ne_bytes(*sample));
    samples.collect()
}

/// Play a file into a file of samples and return the loudest one. The engine starts with the
/// first gain and changes to the second.
fn loudest(path: &Path, start: ReplayGain, gain: ReplayGain) -> f32 {
    let dir = tempfile::tempdir().unwrap();
    let samples = dir.path().join("samples");
    let (wake, inbox) = mpsc::channel();
    let mut engine = Engine::start(Output::Silent, 100.0, start, wake).unwrap();
    if gain != start {
        engine.set_replay_gain(gain).unwrap();
    }
    engine.record(&samples);
    engine.play(1, path.to_owned()).unwrap();
    let ended = RefCell::new(None);
    while ended.borrow().is_none() {
        inbox.recv_timeout(TIMEOUT).unwrap();
        let news = |_, event| {
            if over(&event) {
                ended.replace(Some(event));
            }
        };
        engine.take_events(&news).unwrap();
    }
    assert_eq!(ended.take(), Some(Event::Ended), "{path:?}");
    drop(engine);
    let samples = read_samples(&samples).into_iter();
    samples.map(f32::abs).fold(0.0, f32::max)
}

#[test]
fn the_stored_gain_is_used_in_every_kind_of_file() {
    let dir = tempfile::tempdir().unwrap();
    let names = ["TRACK_GAIN", "TRACK_PEAK", "ALBUM_GAIN", "ALBUM_PEAK"];
    let tags = (0..).map(CustomId).zip(names);
    let custom: Custom = tags
        .map(|(id, name)| CustomTag::named(id, &format!("REPLAYGAIN_{name}")))
        .collect();
    let store = |path: &Path, values: &[&str]| {
        let values = values.iter().map(|value| vec![(*value).to_owned()]);
        let tags = custom.iter().map(|tag| Field::Custom(tag.id));
        tags::write(path, &tags.zip(values).collect(), &custom).unwrap();
    };
    // AIFF and WAV files need an ID3 tag for it, which the editor does not add.
    let tones = ["flac", "m4a", "mp3", "ogg", "opus", "wv"];
    let mut files: Vec<_> = tones.map(|kind| fixture(&format!("tone.{kind}"))).into();
    files.push(fixture("../../crates/lofty/tests/taglib/data/mac-399.ape"));
    for file in files {
        let path = dir.path().join(file.file_name().unwrap());
        fs::copy(&file, &path).unwrap();
        let own = loudest(&path, ReplayGain::Off, ReplayGain::Off);
        assert!(own > 0.1, "{path:?}");
        let check = |start, gain, decibels: f32| {
            let expected = own * 10f32.powf(decibels / 20.0);
            let level = loudest(&path, start, gain);
            assert!(
                (level / expected - 1.0).abs() < 0.02,
                "{path:?} {start:?} {gain:?}: {level}, not {expected}"
            );
        };
        check(ReplayGain::Off, ReplayGain::Track, 0.0);
        store(&path, &["-12.00 dB", "0.5"]);
        check(ReplayGain::Album, ReplayGain::Off, 0.0);
        check(ReplayGain::Track, ReplayGain::Track, -12.0);
        check(ReplayGain::Album, ReplayGain::Album, -12.0);
        store(&path, &["-12.00 dB", "0.5", "-6.00 dB", "0.5"]);
        check(ReplayGain::Off, ReplayGain::Track, -12.0);
        check(ReplayGain::Track, ReplayGain::Album, -6.0);
    }
}

#[test]
fn a_failure_is_noticed_however_late_the_events_are_taken() {
    let (wake, _inbox) = mpsc::channel();
    let mut engine = Engine::start(Output::Silent, 100.0, ReplayGain::Off, wake).unwrap();
    for _ in 0..2 {
        engine.play(1, "/gone.mp3".into()).unwrap();
        let events = RefCell::new(Vec::new());
        let start = Instant::now();
        while events.borrow().is_empty() && start.elapsed() < TIMEOUT {
            // Usually plenty for libmpv to give up on the file.
            thread::sleep(Duration::from_millis(200));
            engine
                .take_events(&|_, event| events.borrow_mut().push(event))
                .unwrap();
        }
        let expected = [Event::Unplayable("not found".to_owned())];
        assert_eq!(events.into_inner(), expected);
    }
}

/// Write a WAV file with these samples.
fn write_samples(path: &Path, samples: &[i16]) {
    let size = u32::try_from(samples.len() * 2).unwrap();
    let mut file = Vec::new();
    for (name, number) in [(b"RIFF", 36 + size), (b"WAVE", 0), (b"fmt ", 16)] {
        file.extend(name);
        if name != b"WAVE" {
            file.extend(number.to_le_bytes());
        }
    }
    // PCM with one channel, at 44.1 kHz with 16 bits.
    file.extend([1, 1].map(u16::to_le_bytes).concat());
    file.extend([44_100, 88_200].map(u32::to_le_bytes).concat());
    file.extend([2, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    fs::write(path, file).unwrap();
}

fn tone(samples: u16) -> Vec<i16> {
    let tone = (0..samples).map(|index| (f32::from(index) / 10.0).sin() * 20_000.0);
    #[expect(clippy::cast_possible_truncation, reason = "they are in range")]
    tone.map(|sample| sample as i16).collect()
}

#[test]
fn two_halves_of_a_tone_are_played_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name| dir.path().join(name);
    let tone = tone(30_000);
    let (first, second) = tone.split_at(17_321);
    write_samples(&path("first.wav"), first);
    write_samples(&path("second.wav"), second);
    let (wake, inbox) = mpsc::channel();
    let mut engine = Engine::start(Output::Silent, 100.0, ReplayGain::Off, wake).unwrap();
    let samples = path("samples");
    engine.record(&samples);
    engine.play(1, path("first.wav")).unwrap();
    let events = RefCell::new(Vec::new());
    let news = |number, event| {
        if over(&event) {
            events.borrow_mut().push((number, event));
        }
    };
    engine
        .set_next(1, Some((2, path("second.wav"))), &news)
        .unwrap();
    while events.borrow().last() != Some(&(2, Event::Ended)) {
        inbox.recv_timeout(TIMEOUT).unwrap();
        engine.take_events(&news).unwrap();
    }
    assert_eq!(*events.borrow(), [(2, Event::Follows), (2, Event::Ended)]);
    drop(engine);
    // A sound device that was opened again would have started the file again.
    let played = read_samples(&samples);
    assert_eq!(played.len(), tone.len());
    for (index, (played, sample)) in played.iter().zip(&tone).enumerate() {
        let sample = f32::from(*sample) / 32768.0;
        assert!((played - sample).abs() < 1e-4, "{index}: {played} {sample}");
    }
}

#[test]
fn what_follows_can_change_until_the_file_is_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("short.wav");
    write_samples(&path, &tone(8820));
    let (player, events) = player();
    let first_news = |after| loop {
        let (number, event) = events.recv_timeout(TIMEOUT).unwrap();
        if number >= after && over(&event) {
            break (number, event);
        }
    };
    // The file takes 200 ms, and starts a little after it was asked for.
    for (round, wait) in (150..290).step_by(10).enumerate() {
        let file = player.play(path.clone());
        let before = player.set_next(file, Some(path.clone()));
        thread::sleep(Duration::from_millis(wait));
        let more = round % 3 > 0;
        let next = player.set_next(file, more.then(|| path.clone()));
        let mut news = first_news(file);
        if news == (before, Event::Follows) {
            // It was too late for the change.
            news = first_news(file);
            assert_eq!(news, (before, Event::Ended), "after {wait} ms");
        } else if more {
            assert_eq!(news, (next, Event::Follows), "after {wait} ms");
            assert_eq!(first_news(file), (next, Event::Ended), "after {wait} ms");
        } else {
            assert_eq!(news, (file, Event::Ended), "after {wait} ms");
        }
    }
}

/// The file can end between the moment that libmpv is told not to go on and the next look at
/// the events.
#[test]
fn a_file_can_end_while_what_follows_is_taken_out() {
    type Change = fn(&mut Engine, &Path, &dyn Fn(u64, Event));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("short.wav");
    write_samples(&path, &tone(8820));
    let changes: [(Change, &[(u64, Event)]); 3] = [
        (
            |engine, path, send| {
                let next = Some((3, path.to_owned()));
                engine.set_next(1, next, &send).unwrap();
            },
            &[(3, Event::Follows), (3, Event::Ended)],
        ),
        (
            |engine, _, send| engine.set_next(1, None, &send).unwrap(),
            &[(1, Event::Ended)],
        ),
        (
            |engine, _, send| {
                engine.pause(true, &send).unwrap();
                engine.pause(false, &send).unwrap();
            },
            &[(2, Event::Follows), (2, Event::Ended)],
        ),
    ];
    for (change, expected) in changes {
        let (wake, inbox) = mpsc::channel();
        let mut engine = Engine::start(Output::Silent, 100.0, ReplayGain::Off, wake).unwrap();
        let events = RefCell::new(Vec::new());
        let news = |number, event| {
            if over(&event) {
                events.borrow_mut().push((number, event));
            }
        };
        engine.play(1, path.clone()).unwrap();
        // Otherwise the file could end before the next one is out.
        engine.mpv.set_property("pause", true).unwrap();
        engine.set_next(1, Some((2, path.clone())), &news).unwrap();
        while !engine.queued {
            inbox.recv_timeout(TIMEOUT).unwrap();
            engine.take_events(&news).unwrap();
        }
        engine.mpv.command("playlist-clear", &[]).unwrap();
        engine.mpv.set_property("pause", false).unwrap();
        let start = Instant::now();
        while !engine.mpv.get_property("idle-active").unwrap_or(false) {
            assert!(start.elapsed() < TIMEOUT);
            thread::sleep(Duration::from_millis(10));
        }
        change(&mut engine, &path, &news);
        while events.borrow().last() != expected.last() {
            inbox.recv_timeout(TIMEOUT).unwrap();
            engine.take_events(&news).unwrap();
        }
        assert_eq!(*events.borrow(), expected);
    }
}

#[test]
fn a_file_that_was_paused_is_followed_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("short.wav");
    write_samples(&path, &tone(44_100));
    let (player, events) = player();
    let file = player.play(path.clone());
    let next = player.set_next(file, Some(path));
    wait(&events, file, |event| *event == Event::Position(0));
    for paused in [true, false] {
        player.pause(paused);
        thread::sleep(Duration::from_millis(100));
    }
    while wait_for_number(&events, next) != Event::Ended {}

    // What cannot be played tells so after it has followed.
    let file = player.play(fixture("tone.wav"));
    let gone = player.set_next(file, Some("/gone.mp3".into()));
    assert_eq!(wait_for_number(&events, gone), Event::Follows);
    let reason = Event::Unplayable("not found".to_owned());
    assert_eq!(wait_for_number(&events, gone), reason);

    // Nothing follows a file that cannot be played, or one that was stopped.
    let file = player.play("/gone.mp3".into());
    let _ = player.set_next(file, Some(fixture("tone.wav")));
    assert_eq!(wait(&events, file, over), [reason]);
    let file = player.play(fixture("../playback/silence.flac"));
    let _ = player.set_next(file, Some(fixture("tone.wav")));
    wait(&events, file, |event| *event == Event::Position(0));
    player.stop();
    while let Ok((_, event)) = events.recv_timeout(Duration::from_millis(500)) {
        assert!(!over(&event), "{event:?}");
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
