use std::{cell::RefCell, env, fs, path::Path, time::Instant};

mod equalizer;

use super::*;
use crate::{
    tags::{self, Custom, CustomId, CustomTag, Field},
    testing,
};

pub(super) const TIMEOUT: Duration = Duration::from_secs(20);

pub(super) fn player() -> (Player, Receiver<(u64, Event)>) {
    let (send, events) = mpsc::channel();
    let player = Player::new(Output::Silent, move |number, event| {
        let _ = send.send((number, event));
    });
    (player, events)
}

pub(super) fn engine(replay_gain: ReplayGain, wake: Sender<Message>) -> Result<Engine, Error> {
    let settings = Settings {
        replay_gain,
        ..Settings::default()
    };
    Engine::start(Core::sound(Output::Silent)?, false, settings, wake)
}

/// Wait for an event that `found` accepts, and return it with those before it. All have to be
/// about the file with this number.
pub(super) fn wait(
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

pub(super) fn over(event: &Event) -> bool {
    !matches!(
        event,
        Event::Opened(_) | Event::Length(..) | Event::Position(_)
    )
}

pub(super) fn at(event: &Event, second: u64) -> bool {
    matches!(event, Event::Position(position) if position.as_secs() == second)
}

pub(super) fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn every_kind_of_file_plays_to_its_end() {
    let (player, events) = player();
    for kind in [
        "aac", "aiff", "dff", "dsf", "flac", "m4a", "mka", "mp2", "mp3", "mpc", "oga", "ogg",
        "opus", "spx", "tak", "tta", "wav", "webm", "wma", "wv",
    ] {
        let number = player.play(fixture(&format!("tone.{kind}")));
        // They are so short that they can be over before their length and position are asked for.
        let seen = wait(&events, number, over);
        assert_eq!(seen.last(), Some(&Event::Ended), "{kind}: {seen:?}");
    }
}

#[test]
fn the_windows_encoders_play_to_the_end() {
    let (player, events) = player();
    for file in ["tagged", "voice-short", "lossless-short", "pro-short"] {
        let number = player.play(fixture(&format!("../windows-media/{file}.wma")));
        let seen = wait(&events, number, over);
        assert_eq!(seen.last(), Some(&Event::Ended), "{file}: {seen:?}");
    }
}

#[test]
fn tak_plays_from_behind_an_id3_tag() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.tak");
    let sound = fs::read(fixture("tone.tak")).unwrap();
    let tag = [&b"ID3\x03\0\0\0\0\x01\0"[..], &[0; 128]].concat();
    fs::write(&path, [tag, sound].concat()).unwrap();
    let (player, events) = player();
    let seen = wait(&events, player.play(path), over);
    assert_eq!(seen.last(), Some(&Event::Ended), "{seen:?}");
}

#[test]
fn rf64_and_bw64_play_to_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.wav");
    let (player, events) = player();
    for kind in [b"RF64", b"BW64"] {
        fs::write(&path, testing::long_wav(*kind)).unwrap();
        let number = player.play(path.clone());
        let seen = wait(&events, number, over);
        assert_eq!(seen.last(), Some(&Event::Ended), "{kind:?}: {seen:?}");
        let edits = [(Field::ReplayGainTrackGain, vec!["-6.02 dB".into()])];
        tags::write(&path, &edits.into(), &Custom::default()).unwrap();
        let own = loudest(&path, ReplayGain::Off, ReplayGain::Off);
        let adjusted = loudest(&path, ReplayGain::Track, ReplayGain::Track);
        assert!((adjusted / own - 0.5).abs() < 0.01, "{own}, {adjusted}");
    }
}

#[test]
fn a_large_cover_does_not_make_a_dsd_file_longer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.dsf");
    fs::write(&path, testing::dsf_with_large_tag(2)).unwrap();
    let (player, events) = player();
    let number = player.play(path);
    let lengths = wait(&events, number, over).into_iter().filter_map(|event| {
        let Event::Length(length, _) = event else {
            return None;
        };
        Some(length)
    });
    let lengths: Vec<_> = lengths.collect();
    assert_eq!(lengths.last(), Some(&Duration::from_secs(2)), "{lengths:?}");
}

/// The lengths that a player has told of a file until it was over.
fn lengths(player: &Player, events: &Receiver<(u64, Event)>, file: Playable) -> Vec<Duration> {
    let number = player.play(file);
    let seen = wait(events, number, over);
    assert_eq!(seen.last(), Some(&Event::Ended), "{seen:?}");
    let lengths = seen.into_iter().filter_map(|event| match event {
        Event::Length(length, _) => Some(length),
        _ => None,
    });
    lengths.collect()
}

/// `FFmpeg` only knows whole packets of the first, and nothing of the second one's end.
#[test]
fn the_length_of_musepack_and_aac_files_is_the_one_in_the_library() {
    let dir = tempfile::tempdir().unwrap();
    let (player, events) = player();
    let sound = fs::read(fixture("tone.mpc")).unwrap();
    // As some programs have left them, with a tag that FFmpeg does not skip.
    let tag = [&b"ID3\x03\0\0\0\0\x01\0"[..], &[0; 128]].concat();
    let colon = if cfg!(windows) { "" } else { ":" };
    let tagged = dir.path().join(format!("50% ,,{colon} \u{e9}.mpc"));
    fs::write(&tagged, [tag, sound].concat()).unwrap();
    for path in [fixture("tone.mpc"), tagged] {
        let known = lengths(&player, &events, path.into());
        assert_ne!(known, []);
        assert!(
            known.iter().all(|length| length.as_millis() == 300),
            "{known:?}"
        );
    }
    let radio = Playable {
        length: Some(Duration::from_millis(2182)),
        ..fixture("../playback/radio.aac").into()
    };
    let known = lengths(&player, &events, radio.clone());
    assert_ne!(known, []);
    assert!(
        known.iter().all(|length| Some(*length) == radio.length),
        "{known:?}"
    );
}

#[test]
fn the_player_reports_the_whole_length_of_an_ogg_flac_chain() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recording.oga");
    let mut bytes = include_bytes!("../tags/tests/second.oga").to_vec();
    bytes.extend(fs::read(fixture("tone.oga")).unwrap());
    fs::write(&path, bytes).unwrap();
    let data = tags::read(&path, &Custom::default()).unwrap();
    let length = data.properties.duration();
    let file = Playable {
        length: Some(length),
        ..path.into()
    };
    let (player, events) = player();
    let seen = lengths(&player, &events, file);
    assert!(
        !seen.is_empty() && seen.iter().all(|&reported| reported == length),
        "{seen:?}"
    );
}

#[test]
fn a_file_is_paused_continued_and_replaced() {
    let dir = tempfile::tempdir().unwrap();
    // Not Unicode where that can be, and with characters that mean something in an address.
    let mut name = b"50% #1? \xe9 \xc3\xa9.flac".to_vec();
    name.retain(|&byte| cfg!(not(windows)) || byte != b'?');
    let path = dir.path().join(testing::name(&name));
    fs::copy(fixture("../playback/silence.flac"), &path).unwrap();
    let (player, events) = player();
    player.set_volume(30.0);
    let long = player.play(path);
    let seen = wait(&events, long, |event| at(event, 1));
    assert!(
        seen.contains(&Event::Length(Duration::from_secs(60), true)),
        "{seen:?}"
    );

    player.pause(true);
    // The fade and output buffer can advance the position before it settles.
    let mut last = 1;
    while let Ok((about, event)) = events.recv_timeout(Duration::from_millis(1500)) {
        assert_eq!(about, long);
        if let Event::Position(position) = event {
            last = position.as_secs();
            assert!(last <= 2, "{position:?}");
        }
    }
    player.pause(false);
    wait(&events, long, |event| at(event, last + 1));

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
    let next = player.set_next(number, Some(fixture("tone.flac")), None);
    wait(&events, number, |event| at(event, 1));
    player.seek(number, Duration::from_secs(40));
    wait(
        &events,
        number,
        |event| matches!(event, Event::Sought(position) if position.as_secs() == 40),
    );
    wait(&events, number, |event| at(event, 41));
    player.pause(true);
    player.seek(number, Duration::from_secs(10));
    wait(
        &events,
        number,
        |event| matches!(event, Event::Sought(position) if position.as_secs() == 10),
    );
    // The first one can still be the place itself.
    player.pause(false);
    wait(&events, number, |event| at(event, 11));
    // What follows still does, and a late wish for the file before it changes nothing.
    player.seek(number, Duration::from_secs(59));
    wait(
        &events,
        number,
        |event| matches!(event, Event::Sought(position) if position.as_secs() == 59),
    );
    while wait_for_number(&events, next) != Event::Follows {}
    player.seek(number, Duration::from_secs(0));
    while wait_for_number(&events, next) != Event::Ended {}
}

#[test]
fn a_stopped_file_is_not_heard_of_again() {
    let (player, events) = player();
    let number = player.play(fixture("../playback/silence.flac"));
    wait(&events, number, |event| at(event, 1));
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
    let mut engine = engine(ReplayGain::Off, wake).unwrap();
    engine
        .play(1, fixture("../playback/silence.flac").into(), false)
        .unwrap();
    let start = Instant::now();
    while engine.mpv.get_property("core-idle").unwrap_or(true) {
        assert!(start.elapsed() < TIMEOUT);
        let _ = inbox.recv_timeout(Duration::from_millis(20));
        engine.take_events(&|_, _| {}).unwrap();
    }
    for up in [false, true] {
        engine.fade(up).unwrap();
    }
}

impl Engine {
    fn set_gain(&mut self, replay_gain: ReplayGain) -> Result<(), Error> {
        self.set(Settings {
            replay_gain,
            ..self.settings
        })
    }

    /// Have the sound go into a file.
    pub(super) fn record(&self, samples: &Path) {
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

pub(super) fn read_samples(path: &Path) -> Vec<f32> {
    let samples = fs::read(path).unwrap();
    let (samples, _) = samples.as_chunks();
    let samples = samples.iter().map(|sample| f32::from_ne_bytes(*sample));
    samples.collect()
}

/// Play these files one after the other, and return the samples that were heard. The engine starts
/// with the first gain and changes to the second.
fn heard(files: &[&Path], start: ReplayGain, gain: ReplayGain) -> Vec<f32> {
    let dir = tempfile::tempdir().unwrap();
    let samples = dir.path().join("samples");
    let (wake, inbox) = mpsc::channel();
    let mut engine = engine(start, wake).unwrap();
    if gain != start {
        engine.set_gain(gain).unwrap();
    }
    engine.record(&samples);
    // The files are so short that one can be over before the next one is known. The sound device
    // is opened again then.
    engine.mpv.set_property("ao-pcm-append", true).unwrap();
    let events = RefCell::new(Vec::new());
    let news = |number, event| {
        if over(&event) {
            events.borrow_mut().push((number, event));
        }
    };
    engine.play(1, files[0].to_owned().into(), false).unwrap();
    let mut expected = Vec::new();
    for (number, next) in (2..).zip(&files[1..]) {
        engine
            .set_next(
                number - 1,
                Some((number, (*next).to_owned().into())),
                false,
                &news,
            )
            .unwrap();
        expected.push((number, Event::Follows));
        while *events.borrow() != expected {
            inbox.recv_timeout(TIMEOUT).unwrap();
            engine.take_events(&news).unwrap();
        }
    }
    expected.push((files.len().try_into().unwrap(), Event::Ended));
    while events.borrow().len() < expected.len() {
        inbox.recv_timeout(TIMEOUT).unwrap();
        engine.take_events(&news).unwrap();
    }
    assert_eq!(*events.borrow(), expected, "{files:?}");
    drop(engine);
    read_samples(&samples)
}

/// The loudest sample of a file, played as by [`heard`].
fn loudest(path: &Path, start: ReplayGain, gain: ReplayGain) -> f32 {
    let samples = heard(&[path], start, gain).into_iter();
    samples.map(f32::abs).fold(0.0, f32::max)
}

/// Give a file these gains and peaks: those of the track, and then those of the album.
fn store(path: &Path, values: &[&str]) {
    let names = ["TRACK_GAIN", "TRACK_PEAK", "ALBUM_GAIN", "ALBUM_PEAK"];
    let names = names.map(|name| format!("REPLAYGAIN_{name}"));
    let values = names.iter().map(String::as_str).zip(values.iter().copied());
    store_as(path, &values.collect::<Vec<_>>());
}

/// Give a file these tags, or take those with an empty value away.
fn store_as(path: &Path, values: &[(&str, &str)]) {
    let tags = (0..).map(CustomId).zip(values);
    let custom: Custom = tags
        .map(|(id, (name, _))| CustomTag::named(id, name))
        .collect();
    let values = values.iter().map(|&(_, value)| {
        let value = Some(value).filter(|value| !value.is_empty());
        value.map(str::to_owned).into_iter().collect()
    });
    let tags = custom.iter().map(|tag| Field::Custom(tag.id));
    tags::write(path, &tags.zip(values).collect(), &custom).unwrap();
}

#[test]
fn the_stored_gain_is_used_in_every_kind_of_file() {
    let dir = tempfile::tempdir().unwrap();
    // AIFF and WAV files need an ID3 tag for it, which the editor does not add.
    let tones = [
        "aac", "flac", "m4a", "mp2", "mp3", "mpc", "oga", "ogg", "opus", "spx", "tak", "tta", "wv",
    ];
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
        check(ReplayGain::Album, ReplayGain::Album, 0.0);
        // An album can have been measured without its songs.
        let album = ["REPLAYGAIN_ALBUM_GAIN", "REPLAYGAIN_ALBUM_PEAK"];
        store_as(&path, &[(album[0], "-9.00 dB"), (album[1], "0.5")]);
        check(ReplayGain::Album, ReplayGain::Album, -9.0);
        check(ReplayGain::Track, ReplayGain::Track, 0.0);
        check(ReplayGain::Off, ReplayGain::Album, -9.0);
        store_as(&path, &[(album[0], "+12.00 dB"), (album[1], "0.625")]);
        check(ReplayGain::Album, ReplayGain::Album, 4.08);
        store_as(&path, &[(album[0], ""), (album[1], "")]);
        store(&path, &["-12.00 dB", "0.5"]);
        check(ReplayGain::Album, ReplayGain::Off, 0.0);
        check(ReplayGain::Track, ReplayGain::Track, -12.0);
        check(ReplayGain::Album, ReplayGain::Album, -12.0);
        store(&path, &["-12.00 dB", "0.5", "-6.00 dB", "0.5"]);
        check(ReplayGain::Off, ReplayGain::Track, -12.0);
        check(ReplayGain::Track, ReplayGain::Album, -6.0);
        // It is lowered where the peak would go beyond 1.
        store(&path, &["+12.00 dB", "0.625"]);
        check(ReplayGain::Track, ReplayGain::Track, 4.08);
    }
}

/// Opus files have tags of their own for it, in parts of a decibel and for a level 5 dB lower.
#[test]
fn the_gain_of_an_opus_file_can_be_for_its_album_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.opus");
    fs::copy(fixture("tone.opus"), &path).unwrap();
    let own = loudest(&path, ReplayGain::Off, ReplayGain::Off);
    for (tags, album, track) in [
        (&[("R128_ALBUM_GAIN", "-2304")][..], -4.0, 0.0),
        (&[("R128_TRACK_GAIN", "-3840")], -4.0, -10.0),
    ] {
        store_as(&path, tags);
        for (gain, decibels) in [(ReplayGain::Album, album), (ReplayGain::Track, track)] {
            let expected = own * 10f32.powf(decibels / 20.0);
            let level = loudest(&path, gain, gain);
            assert!(
                (level / expected - 1.0).abs() < 0.02,
                "{tags:?} {gain:?}: {level}"
            );
        }
    }
}

#[test]
fn each_file_has_its_own_gain_up_to_its_last_sample() {
    let dir = tempfile::tempdir().unwrap();
    let files = ["-12.00 dB", "-3.00 dB", ""].map(|gain| {
        let path = dir.path().join(format!("{gain}.flac"));
        fs::copy(fixture("tone.flac"), &path).unwrap();
        if !gain.is_empty() {
            store(&path, &[gain, "0.5"]);
        }
        path
    });
    let files: Vec<_> = files.iter().map(PathBuf::as_path).collect();
    let plain = heard(&files, ReplayGain::Off, ReplayGain::Off);
    let changed = heard(&files, ReplayGain::Track, ReplayGain::Track);
    assert_eq!(plain.len(), changed.len());
    let length = plain.len() / files.len();
    for (index, (plain, changed)) in plain.iter().zip(&changed).enumerate() {
        let decibels = [-12.0, -3.0, 0.0][index / length];
        let expected = plain * 10f32.powf(decibels / 20.0);
        assert!(
            (changed - expected).abs() < 1e-4,
            "{index} of {length}: {changed}, not {expected}"
        );
    }
}

/// Wait until the player has some of the sound of a file ready that it was told to open.
fn wait_until_ready(engine: &mut Engine, inbox: &Receiver<Message>) {
    let start = Instant::now();
    let ready = |mpv: &Mpv| mpv.get_property::<i64>("audio-out-params/samplerate");
    while engine.stage != Stage::Playing || ready(&engine.mpv).is_err() {
        assert!(start.elapsed() < TIMEOUT);
        let _ = inbox.recv_timeout(Duration::from_millis(20));
        engine.take_events(&|_, _| {}).unwrap();
    }
}

/// Add an ID3 tag with these gains to a WAV file, for the track and for the album.
fn add_gains(path: &Path, gains: [&str; 2]) {
    let mut frames = Vec::new();
    for (name, gain) in ["TRACK", "ALBUM"].iter().zip(gains) {
        let text = format!("\x03REPLAYGAIN_{name}_GAIN\0{gain}");
        frames.extend(b"TXXX\0\0\0");
        frames.push(u8::try_from(text.len()).unwrap());
        frames.extend([0, 0]);
        frames.extend(text.bytes());
    }
    let mut chunk = b"id3 ".to_vec();
    let size = u8::try_from(frames.len()).unwrap();
    chunk.extend(u32::from(size + 10).to_le_bytes());
    chunk.extend(b"ID3\x04\0\0\0\0\0");
    chunk.push(size);
    chunk.extend(frames);
    let mut file = fs::read(path).unwrap();
    file.extend(chunk);
    fs::write(path, file).unwrap();
}

#[test]
fn the_gain_changes_while_a_file_plays() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("level.wav");
    // Much longer than what goes to the sound system before it is to be heard.
    write_samples(&path, &vec![16_384; 132_300]);
    add_gains(&path, ["-12.00 dB", "-6.00 dB"]);
    let samples = dir.path().join("samples");
    let (wake, inbox) = mpsc::channel();
    let mut engine = engine(ReplayGain::Track, wake).unwrap();
    engine.record(&samples);
    engine.load(1, path.into(), true).unwrap();
    wait_until_ready(&mut engine, &inbox);
    engine.set_gain(ReplayGain::Album).unwrap();
    engine.set_paused(false).unwrap();
    while engine.stage != Stage::Over {
        inbox.recv_timeout(TIMEOUT).unwrap();
        engine.take_events(&|_, _| {}).unwrap();
    }
    // libmpv would have it early for the next file.
    let gain: String = engine.mpv.get_property("replaygain").unwrap();
    assert_eq!(gain, "no");
    drop(engine);
    let samples = read_samples(&samples);
    assert_eq!(samples.len(), 132_300);
    let [before, after] = [-12.0, -6.0].map(|gain: f32| 0.5 * 10f32.powf(gain / 20.0));
    let is = |level: f32| move |sample: &&f32| (**sample - level).abs() < 1e-4;
    let old = samples.iter().take_while(is(before)).count();
    let new = samples.iter().rev().take_while(is(after)).count();
    assert!(old > 0 && new > 0, "{old} {new}");
    // It gets there in the time of a fade, without a jump.
    let between = &samples[old..samples.len() - new];
    assert!((1000..=1323).contains(&between.len()), "{}", between.len());
    let steps = samples.windows(2).map(|pair| (pair[1] - pair[0]).abs());
    assert!(steps.fold(0.0, f32::max) < 0.01);
}

/// Open a file of three seconds with a crossfade of a length, start it with one of another length, and
/// check that it has that one from its first sample. Return how much was given to the sound device
/// until it was over.
fn check_start(path: &Path, opened: Duration, started: Duration) -> usize {
    let dir = tempfile::tempdir().unwrap();
    let samples = dir.path().join("samples");
    let (wake, inbox) = mpsc::channel();
    let mut engine = engine(ReplayGain::Off, wake).unwrap();
    engine.record(&samples);
    engine.open(1, path.to_owned().into(), opened).unwrap();
    wait_until_ready(&mut engine, &inbox);
    engine.fade_in(started).unwrap();
    engine.set_paused(false).unwrap();
    while engine.stage != Stage::Over {
        inbox.recv_timeout(TIMEOUT).unwrap();
        engine.take_events(&|_, _| {}).unwrap();
    }
    drop(engine);
    let samples = read_samples(&samples);
    let fade = started.as_secs_f32() * 44_100.0;
    let last = &samples[samples.len() - 132_300..];
    for (index, sample) in (0..u16::MAX).zip(last) {
        let done = (f32::from(index) / fade).min(1.0);
        let expected = 0.5 * (done * std::f32::consts::FRAC_PI_2).sin();
        // It goes in steps.
        assert!(
            (sample - expected).abs() < 5e-3,
            "{opened:?} {started:?} {index}: {sample}, not {expected}"
        );
    }
    samples.len()
}

#[test]
fn a_crossfade_starts_with_silence_and_comes_to_the_level_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("level.wav");
    // Longer than what is ready of it before it is to be heard.
    write_samples(&path, &vec![16_384; 132_300]);
    let short = Duration::from_millis(150);
    let third = Duration::from_secs(3) / decks::PART;
    assert_eq!(check_start(&path, short, short), 132_300);
    // The player finds out that the file is short before it has any sound of it.
    assert_eq!(check_start(&path, Duration::from_secs(5), third), 132_300);
    // A sound device drops what it has ready of another crossfade, but this one writes it down.
    assert!(check_start(&path, third, short) >= 132_300);
}

#[test]
fn a_failure_is_noticed_however_late_the_events_are_taken() {
    let (wake, _inbox) = mpsc::channel();
    let mut engine = engine(ReplayGain::Off, wake).unwrap();
    for _ in 0..2 {
        engine
            .play(1, PathBuf::from("/gone.mp3").into(), false)
            .unwrap();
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

pub(super) use testing::write_samples;

pub(super) fn tone(samples: u16) -> Vec<i16> {
    let tone = (0..samples).map(|index| (f32::from(index) / 10.0).sin() * 20_000.0);
    #[expect(clippy::cast_possible_truncation, reason = "they are in range")]
    tone.map(|sample| sample as i16).collect()
}

#[test]
fn two_halves_of_a_tone_are_played_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name| dir.path().join(name);
    // The first half has to wait at its start, and libmpv is over with a file at once then if all of it
    // goes to the sound device before it is to be heard.
    let tone = tone(60_000).repeat(3);
    let (first, second) = tone.split_at(137_321);
    write_samples(&path("first.wav"), first);
    write_samples(&path("second.wav"), second);
    let (wake, inbox) = mpsc::channel();
    let mut engine = engine(ReplayGain::Off, wake).unwrap();
    let samples = path("samples");
    engine.record(&samples);
    // Once it plays, it is over in no time, and libmpv has to know the next one by then.
    engine.play(1, path("first.wav").into(), true).unwrap();
    wait_until_ready(&mut engine, &inbox);
    let events = RefCell::new(Vec::new());
    let news = |number, event| {
        if over(&event) {
            events.borrow_mut().push((number, event));
        }
    };
    engine
        .set_next(1, Some((2, path("second.wav").into())), false, &news)
        .unwrap();
    engine.set_paused(false).unwrap();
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
        let before = player.set_next(file, Some(path.clone()), None);
        thread::sleep(Duration::from_millis(wait));
        let more = round % 3 > 0;
        let next = player.set_next(file, more.then(|| path.clone()), None);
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
                let next = Some((3, path.to_owned().into()));
                engine.set_next(1, next, false, &send).unwrap();
            },
            &[(3, Event::Follows), (3, Event::Ended)],
        ),
        (
            |engine, _, send| {
                engine.set_next(1, None, false, &send).unwrap();
            },
            &[(1, Event::Ended)],
        ),
        (
            |engine, _, send| {
                engine.unqueue(&send).unwrap();
                engine.queue(&send).unwrap();
            },
            &[(2, Event::Follows), (2, Event::Ended)],
        ),
    ];
    for (change, expected) in changes {
        let (wake, inbox) = mpsc::channel();
        let mut engine = engine(ReplayGain::Off, wake).unwrap();
        let events = RefCell::new(Vec::new());
        let news = |number, event| {
            if over(&event) {
                events.borrow_mut().push((number, event));
            }
        };
        engine.play(1, path.clone().into(), false).unwrap();
        // Otherwise the file could end before the next one is out.
        engine.mpv.set_property("pause", true).unwrap();
        engine
            .set_next(1, Some((2, path.clone().into())), false, &news)
            .unwrap();
        while engine.queued != Queued::File {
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
    let next = player.set_next(file, Some(path), None);
    wait(&events, file, |event| at(event, 0));
    for paused in [true, false] {
        player.pause(paused);
        thread::sleep(Duration::from_millis(100));
    }
    while wait_for_number(&events, next) != Event::Ended {}

    // What cannot be played tells so after it has followed.
    let file = player.play(fixture("tone.wav"));
    let gone = player.set_next(file, Some(PathBuf::from("/gone.mp3")), None);
    assert_eq!(wait_for_number(&events, gone), Event::Follows);
    let reason = Event::Unplayable("not found".to_owned());
    assert_eq!(wait_for_number(&events, gone), reason);

    // Nothing follows a file that cannot be played, or one that was stopped.
    let file = player.play(PathBuf::from("/gone.mp3"));
    let _ = player.set_next(file, Some(fixture("tone.wav")), None);
    assert_eq!(wait(&events, file, over), [reason]);
    let file = player.play(fixture("../playback/silence.flac"));
    let _ = player.set_next(file, Some(fixture("tone.wav")), None);
    wait(&events, file, |event| at(event, 0));
    player.stop();
    while let Ok((_, event)) = events.recv_timeout(Duration::from_millis(500)) {
        assert!(!over(&event), "{event:?}");
    }
}

/// Windows has no files like these.
#[cfg(not(windows))]
#[test]
fn files_beside_the_one_that_is_played_are_not_opened() {
    use rustix::fs::{CWD, Mode, mkfifoat};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.flac");
    fs::copy(fixture("tone.flac"), &path).unwrap();
    // Opening a pipe that nothing writes to takes forever.
    for name in ["song.jpg", "cover.jpg", "song.srt", "song.mka"] {
        let mode = Mode::RUSR | Mode::WUSR;
        mkfifoat(CWD, dir.path().join(name), mode).unwrap();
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
    let unknown = "it is not a recognized audio or video file";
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

/// The sound tracks of a video can have different gains.
#[test]
fn another_track_is_played_with_its_own_gain() {
    let (wake, inbox) = mpsc::channel();
    let mut engine = engine(ReplayGain::Track, wake).unwrap();
    let concert = Playable::from(fixture("../playback/concert.mkv"));
    engine.play(1, concert.clone(), true).unwrap();
    wait_until_ready(&mut engine, &inbox);
    let is = |engine: &Engine, decibels: f64| {
        let factor = 10_f64.powf(decibels / 20.0);
        let filters: String = engine.mpv.get_property("af").unwrap();
        assert!(
            (engine.gain.get() / factor - 1.0).abs() < 1e-6,
            "{} {filters}",
            engine.gain.get()
        );
    };
    is(&engine, -6.0);
    engine.choose(Kind::Audio, Some(2)).unwrap();
    is(&engine, -12.0);
    engine.choose(Kind::Audio, Some(1)).unwrap();
    is(&engine, -6.0);

    // What the library has is for the whole file.
    let levels = Levels {
        track: Level::from_texts(Some("-3.00 dB"), None),
        album: Level::from_texts(Some("+20.00 dB"), Some("0.5")),
    };
    engine.give_up().unwrap();
    engine
        .play(2, Playable { levels, ..concert }, true)
        .unwrap();
    wait_until_ready(&mut engine, &inbox);
    is(&engine, -3.0);
    engine.choose(Kind::Audio, Some(2)).unwrap();
    is(&engine, -3.0);
    engine.set_gain(ReplayGain::Album).unwrap();
    is(&engine, 6.0206);
    engine.set_gain(ReplayGain::Off).unwrap();
    is(&engine, 0.0);
}

/// Play all songs of a CD that is in a drive, given by `CD`, and compare them with the files that the
/// test of the drive has made of them in the folder `CD_SONGS`.
#[test]
#[ignore = "it needs a drive with a music CD"]
fn the_cd_in_a_drive_sounds_as_it_was_read() {
    let path = |name| PathBuf::from(env::var_os(name).expect(name));
    let found = crate::folder::scan(&path("CD"), true).unwrap();
    println!("{found:?}");
    let files = found.files.iter().map(|file| path("CD").join(file));
    let songs: Vec<_> = files
        .filter(|file| tags::is_on_cd(file))
        .map(|file| (tags::number_on_cd(&file).unwrap(), file))
        .collect();
    for (_, song) in &songs {
        let data = tags::read(song, &Custom::default()).unwrap();
        println!("{:?} {:?}", data.properties.duration(), data.fields);
    }
    let sound = |files: Vec<PathBuf>| {
        let files: Vec<_> = files.iter().map(PathBuf::as_path).collect();
        heard(&files, ReplayGain::Off, ReplayGain::Off)
    };
    let read = songs
        .iter()
        .map(|(number, _)| path("CD_SONGS").join(format!("{number}-false.wav")));
    let read = sound(read.collect());
    let played = sound(songs.iter().map(|(_, song)| song.clone()).collect());
    println!("{} and {} samples", read.len(), played.len());
    assert!(!songs.is_empty() && played == read);
}
