use std::{cell::RefCell, path::Path, sync::mpsc, time::Instant};

use super::{
    super::{
        Event, Level, Levels, Queued, ReplayGain, Stage,
        tests::{
            TIMEOUT, at, engine, fixture, over, player, read_samples, tone, wait, write_samples,
        },
    },
    *,
};

const SECOND: u32 = 44_100;

/// What there is between these samples of a file.
fn part(path: &Path, start: u32, end: Option<u32>) -> Playable {
    let time = |samples: u32| Duration::from_secs_f64(f64::from(samples) / f64::from(SECOND));
    Playable {
        part: Some(Part {
            start: time(start),
            end: end.map(time),
        }),
        ..path.to_owned().into()
    }
}

/// A file with this many seconds of silence, and the folder that it is in.
fn silence(seconds: usize) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recording.wav");
    write_samples(&path, &vec![0; seconds * SECOND as usize]);
    (dir, path)
}

#[test]
fn a_part_has_a_length_and_places_of_its_own() {
    let seconds = Duration::from_secs;
    let song = Part {
        start: seconds(100),
        end: Some(seconds(300)),
    };
    let last = Part { end: None, ..song };
    assert_eq!(song.length(None), Some(seconds(200)));
    assert_eq!(last.length(None), None);
    assert_eq!(last.length(Some(seconds(250))), Some(seconds(150)));
    // The file is shorter than the list of its songs says.
    assert_eq!(song.length(Some(seconds(250))), Some(seconds(150)));
    assert_eq!(song.length(Some(seconds(50))), Some(Duration::ZERO));

    let near = Duration::from_millis(25);
    for (position, place) in [
        (seconds(99), None),
        (seconds(100).saturating_sub(near), Some(Duration::ZERO)),
        (seconds(100), Some(Duration::ZERO)),
        (seconds(130), Some(seconds(30))),
        (seconds(300).saturating_sub(near), None),
        (seconds(300), None),
    ] {
        assert_eq!(song.place(position), place, "{position:?}");
    }
    assert_eq!(last.place(seconds(400)), Some(seconds(300)));
}

#[test]
fn only_the_part_right_after_it_goes_on() {
    let path = Path::new("/recording.flac");
    let first = part(path, 0, Some(SECOND));
    assert!(first.goes_on_in(&part(path, SECOND, None)));
    for next in [
        first.clone(),
        part(path, SECOND + 588, None),
        part(Path::new("/other.flac"), SECOND, None),
        Path::new("/recording.flac").to_owned().into(),
    ] {
        assert!(!first.goes_on_in(&next), "{next:?}");
    }
    let last = part(path, SECOND, None);
    assert!(!last.goes_on_in(&last));
}

/// Play the first file and then the second one, and return the samples that were heard. They are
/// written without waiting for the time that they take.
fn heard(first: Playable, second: Playable) -> Vec<f32> {
    let dir = tempfile::tempdir().unwrap();
    let samples = dir.path().join("samples");
    let (wake, inbox) = mpsc::channel();
    let mut engine = engine(ReplayGain::Off, wake).unwrap();
    engine.record(&samples);
    // The sound device is opened again if the first part is over before the second one is known.
    engine.mpv.set_property("ao-pcm-append", true).unwrap();
    let events = RefCell::new(Vec::new());
    let news = |number, event| {
        if over(&event) {
            events.borrow_mut().push((number, event));
        }
    };
    engine.play(1, first, false).unwrap();
    engine.set_next(1, Some((2, second)), false, &news).unwrap();
    while events.borrow().last() != Some(&(2, Event::Ended)) {
        inbox.recv_timeout(TIMEOUT).unwrap();
        engine.take_events(&news).unwrap();
    }
    assert_eq!(*events.borrow(), [(2, Event::Follows), (2, Event::Ended)]);
    drop(engine);
    read_samples(&samples)
}

#[test]
fn parts_are_heard_from_their_first_sample_to_their_last() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recording.wav");
    let tone = tone(60_000);
    write_samples(&path, &tone);
    // The border is one of the frames of a CD, as in a CUE sheet. It comes too soon for playing on.
    let (start, border, end) = (588 * 7, 588 * 40, 588 * 90);
    for (second, expected) in [
        (part(&path, border, Some(end)), [start..end, 0..0]),
        (part(&path, border, None), [start..60_000, 0..0]),
        (part(&path, 0, Some(588 * 20)), [start..border, 0..588 * 20]),
    ] {
        let played = heard(part(&path, start, Some(border)), second);
        let expected = expected.into_iter().flatten();
        let expected: Vec<_> = expected.map(|index| tone[index as usize]).collect();
        assert_eq!(played.len(), expected.len());
        for (index, (played, sample)) in played.iter().zip(&expected).enumerate() {
            let sample = f32::from(*sample) / 32768.0;
            assert!((played - sample).abs() < 1e-4, "{index}: {played} {sample}");
        }
    }
}

#[test]
fn parts_are_told_of_like_files() {
    let (_dir, path) = silence(6);
    let (player, events) = player();
    let border = SECOND * 5 / 2;
    let first = player.play(part(&path, SECOND, Some(border)));
    let start = Instant::now();
    let second = player.set_next(first, Some(part(&path, border, Some(SECOND * 4))), None);
    let length = Duration::from_millis(1500);
    for number in [first, second] {
        let mut seen = Vec::new();
        let next = loop {
            let (about, event) = events.recv_timeout(TIMEOUT).unwrap();
            if event == Event::Follows || event == Event::Ended {
                break (about, event);
            }
            assert_eq!(about, number, "{event:?} after {seen:?}");
            seen.push(event);
        };
        let ended = if number == first {
            (second, Event::Follows)
        } else {
            (second, Event::Ended)
        };
        assert_eq!(next, ended, "{seen:?}");
        assert!(seen.contains(&Event::Length(length, true)), "{seen:?}");
        let positions = seen.iter().filter_map(|event| match event {
            Event::Position(position) => Some(*position),
            _ => None,
        });
        let positions: Vec<_> = positions.collect();
        assert!(positions.is_sorted(), "{positions:?}");
        assert!(positions[0] < Duration::from_millis(500), "{positions:?}");
        assert!(positions.last().is_some_and(|last| *last <= length));
    }
    let took = start.elapsed();
    // The silent output is ahead by a part of a second with the first file, also with a whole one.
    assert!(took > Duration::from_millis(2500), "{took:?}");
}

#[test]
fn a_file_can_begin_later_without_losing_what_is_before() {
    let (_dir, path) = silence(60);
    let whole = Playable::from(path.clone());
    for file in [whole, part(&path, SECOND * 10, Some(SECOND * 50))] {
        let length = file.part.map_or(60, |_| 40);
        let from = Duration::from_secs(20);
        let (player, events) = player();
        let number = player.play(Playable { from, ..file });
        let seen = wait(&events, number, |event| matches!(event, Event::Position(_)));
        let length = Duration::from_secs(length);
        let is_length = |event: &Event| matches!(event, Event::Length(told, _) if *told == length);
        assert!(seen.iter().any(is_length), "{seen:?}");
        let Some(&Event::Position(first)) = seen.last() else {
            unreachable!();
        };
        assert!(
            first >= from && first < from + Duration::from_secs(1),
            "{first:?}"
        );
        let start = Duration::from_secs(1);
        player.seek(number, start);
        wait(&events, number, |event| *event == Event::Sought(start));
    }
}

#[test]
fn a_jump_stays_within_the_part() {
    let (_dir, path) = silence(60);
    let (player, events) = player();
    let border = SECOND * 30;
    let first = player.play(part(&path, SECOND * 10, Some(border)));
    let second = player.set_next(first, Some(part(&path, border, None)), None);
    wait(&events, first, |event| at(event, 1));
    let sought = |seconds| {
        player.seek(first, Duration::from_secs(seconds));
        wait(&events, first, |event| {
            *event == Event::Sought(Duration::from_secs(seconds))
        });
    };
    sought(15);
    wait(&events, first, |event| at(event, 16));
    player.pause(true);
    sought(3);
    player.pause(false);
    wait(&events, first, |event| at(event, 4));
    sought(19);
    while events.recv_timeout(TIMEOUT).unwrap() != (second, Event::Follows) {}
    wait(&events, second, |event| {
        *event == Event::Length(Duration::from_secs(30), true)
    });
    // It would be behind the end of the file otherwise.
    player.seek(second, Duration::from_secs(29));
    wait(&events, second, |event| *event == Event::Ended);
}

#[test]
fn what_follows_a_part_can_change() {
    let (_dir, path) = silence(6);
    let (player, events) = player();
    let first = player.play(part(&path, 0, Some(SECOND * 3 / 2)));
    let on = player.set_next(first, Some(part(&path, SECOND * 3 / 2, None)), None);
    wait(&events, first, |event| at(event, 1));
    let other = player.set_next(first, Some(fixture("tone.flac")), None);
    let mut told = Vec::new();
    while told.last() != Some(&(other, Event::Ended)) {
        told.push(events.recv_timeout(TIMEOUT).unwrap());
    }
    assert!(told.contains(&(other, Event::Follows)), "{told:?}");
    assert!(told.iter().all(|(number, _)| *number != on), "{told:?}");

    // Nothing may follow it at all.
    let first = player.play(part(&path, 0, Some(SECOND * 3 / 2)));
    let _ = player.set_next(first, Some(part(&path, SECOND * 3 / 2, None)), None);
    wait(&events, first, |event| at(event, 1));
    let _ = player.set_next(first, None::<Playable>, None);
    let seen = wait(&events, first, over);
    assert_eq!(seen.last(), Some(&Event::Ended));
}

#[test]
fn the_player_plays_on_into_the_next_part_with_its_own_gain() {
    let (_dir, path) = silence(3);
    let (wake, inbox) = mpsc::channel();
    let mut engine = engine(ReplayGain::Track, wake).unwrap();
    let with = |file: Playable, gain: &str| Playable {
        levels: Levels {
            track: Level::from_texts(Some(gain), Some("0.1")),
            ..Levels::default()
        },
        ..file
    };
    let first = with(part(&path, 0, Some(SECOND)), "-6.02 dB");
    let second = with(part(&path, SECOND, None), "-12.04 dB");
    engine.play(1, first, false).unwrap();
    engine
        .set_next(1, Some((2, second)), false, &|_, _| {})
        .unwrap();
    let mut seen = Vec::new();
    let start = Instant::now();
    while engine.stage != Stage::Over {
        assert!(start.elapsed() < TIMEOUT);
        let _ = inbox.recv_timeout(Duration::from_millis(20));
        engine.take_events(&|_, _| {}).unwrap();
        engine.flow(&|_, _| {}).unwrap();
        let now = (
            engine.number,
            engine.stage,
            engine.queued,
            engine.gain.get(),
        );
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    // The file is only opened once.
    let playing = seen
        .iter()
        .filter(|(_, stage, ..)| *stage == Stage::Playing);
    let playing: Vec<_> = playing
        .map(|(number, _, queued, _)| (*number, *queued))
        .collect();
    assert_eq!(
        playing,
        [(1, Queued::Part), (2, Queued::Nothing)],
        "{seen:?}"
    );
    let gains = [1, 2].map(|number| seen.iter().rfind(|now| now.0 == number).unwrap().3);
    assert!(
        (gains[0] - 0.5).abs() < 1e-3 && (gains[1] - 0.25).abs() < 1e-3,
        "{seen:?}"
    );
}
