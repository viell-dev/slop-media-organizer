use std::{
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    time::Instant,
};

use super::{
    super::{
        Contents, Player, Track, core,
        tests::{TIMEOUT, at, fixture, over, player, wait, write_samples},
    },
    *,
};

const MILLISECOND: Duration = Duration::from_millis(1);

#[test]
fn a_crossfade_is_prepared_in_time_and_no_longer_than_the_songs_allow() {
    let ms = |ms: u32| MILLISECOND * ms;
    let wait = |time| Step::Wait(Some(ms(time)));
    let song = Progress {
        wanted: ms(5000),
        left: Some(ms(60_000)),
        length: Some(ms(200_000)),
        next: None,
        busy: false,
        opening: false,
    };
    let left = |time| Progress {
        left: Some(ms(time)),
        ..song
    };
    let opening = |time| Progress {
        opening: true,
        ..left(time)
    };
    let open = |time, length| Progress {
        next: Some(ms(length)),
        ..opening(time)
    };
    // The next song is opened ten seconds before it is to start.
    assert_eq!(song.step(), wait(44_900));
    assert_eq!(left(15_101).step(), wait(1));
    assert_eq!(left(15_100).step(), Step::Open);
    assert_eq!(opening(15_100).step(), wait(14_100));
    // It starts while the other one has the length of the crossfade left, besides what the sound
    // system already has of it.
    assert_eq!(open(15_100, 200_000).step(), wait(10_000));
    assert_eq!(open(5101, 200_000).step(), wait(1));
    assert_eq!(open(5100, 200_000).step(), Step::Cross(ms(5000)));
    assert_eq!(open(5060, 200_000).step(), Step::Cross(ms(5000)));
    // Without it, there is still the usual way.
    assert_eq!(opening(1001).step(), wait(1));
    assert_eq!(opening(1000).step(), Step::LeaveIt);
    assert_eq!(left(1000).step(), Step::LeaveIt);
    // The user can go to a place that is close to the end.
    assert_eq!(open(3100, 200_000).step(), Step::Cross(ms(3000)));
    assert_eq!(open(599, 200_000).step(), Step::Wait(None));
    // The song is over.
    let ended = |progress| Progress {
        left: None,
        ..progress
    };
    assert_eq!(ended(open(0, 200_000)).step(), Step::Start);
    assert_eq!(ended(opening(0)).step(), Step::LeaveIt);
    assert_eq!(ended(song).step(), Step::LeaveIt);
    // It takes at most a third of either song, and is no longer worth it at some point.
    assert_eq!(open(4000, 6000).step(), wait(1900));
    assert_eq!(open(2100, 6000).step(), Step::Cross(ms(2000)));
    assert_eq!(open(60_000, 1499).step(), Step::LeaveIt);
    let short = |length| Progress {
        length: Some(ms(length)),
        ..left(length)
    };
    assert_eq!(short(6000).step(), Step::Open);
    assert_eq!(short(1499).step(), Step::LeaveIt);
    // The player that is to open it can still have the song before.
    let busy = Progress { busy: true, ..song };
    assert_eq!(busy.step(), wait(44_900));
    let busy = |time| Progress {
        busy: true,
        ..left(time)
    };
    assert_eq!(busy(15_100).step(), Step::Wait(Some(LOOK)));
    assert_eq!(busy(1000).step(), Step::LeaveIt);
}

/// Three songs without any sound of 2.5 seconds each. With a crossfade, those before the last one
/// do not come to their second second.
fn songs(directory: &Path) -> [PathBuf; 3] {
    ["a", "b", "c"].map(|name| {
        let path = directory.join(format!("{name}.wav"));
        write_samples(&path, &vec![0; 110_250]);
        path
    })
}

const CROSSFADE: Option<Duration> = Some(Duration::from_millis(800));

/// What is told about these files until the last one ends, besides that they are open, and their length.
fn told(events: &Receiver<(u64, Event)>, last: u64) -> Vec<(u64, Event)> {
    let mut told = Vec::new();
    while !told.contains(&(last, Event::Ended)) {
        let news = events.recv_timeout(TIMEOUT).unwrap();
        if !matches!(news.1, Event::Opened(_) | Event::Length(..)) {
            told.push(news);
        }
    }
    told
}

/// The last second that a song is told to have come to.
fn last_second(told: &[(u64, Event)], number: u64) -> Option<u64> {
    let seconds = told.iter().filter_map(|(about, event)| match event {
        Event::Position(second) if *about == number => Some(second.as_secs()),
        _ => None,
    });
    seconds.max()
}

#[test]
fn songs_go_over_into_each_other() {
    let directory = tempfile::tempdir().unwrap();
    let songs = songs(directory.path());
    let (player, events) = player();
    let start = Instant::now();
    let first = player.play(songs[0].clone());
    let second = player.set_next(first, Some(songs[1].clone()), CROSSFADE);
    let mut seen = Vec::new();
    while !seen.contains(&(second, Event::Follows)) {
        seen.push(events.recv_timeout(TIMEOUT).unwrap());
    }
    // It is told its length and place at once, as they were known before.
    let news = events.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(news, (second, Event::Opened(Contents::default())));
    let news = events.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(
        news,
        (second, Event::Length(Duration::from_millis(2500), true))
    );
    let news = events.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(news.0, second);
    assert!(at(&news.1, 0), "{news:?}");
    // Its player takes its turn again.
    let third = player.set_next(second, Some(songs[2].clone()), CROSSFADE);
    seen.extend(told(&events, third));
    // Without a crossfade it would be 7.5 seconds.
    let time = start.elapsed();
    assert!(time < Duration::from_secs(7), "{time:?}");
    let news = seen.iter().filter(|(_, event)| over(event));
    let expected = [
        (second, Event::Follows),
        (third, Event::Follows),
        (third, Event::Ended),
    ];
    assert!(news.eq(&expected), "{seen:?}");
    let seconds = [first, second, third].map(|number| last_second(&seen, number));
    assert_eq!(seconds, [Some(1), Some(1), Some(2)], "{seen:?}");
}

/// A player that goes from one song over into another, with the news about it and the number of
/// the song that comes up.
fn crossing() -> (Player, Receiver<(u64, Event)>, u64) {
    let directory = tempfile::tempdir().unwrap();
    let songs = songs(directory.path());
    let (player, events) = player();
    let first = player.play(songs[0].clone());
    let second = player.set_next(first, Some(songs[1].clone()), CROSSFADE);
    wait_for(&events, second, |event| *event == Event::Follows);
    (player, events, second)
}

/// Take what is still on its way. Nothing is to be told after that.
fn is_quiet(events: &Receiver<(u64, Event)>) {
    while events.recv_timeout(Duration::from_millis(300)).is_ok() {}
    let news = events.recv_timeout(Duration::from_millis(1200));
    assert!(news.is_err(), "{news:?}");
}

#[test]
fn a_crossfade_can_be_paused() {
    let (player, events, second) = crossing();
    player.pause(true);
    is_quiet(&events);
    player.pause(false);
    wait(&events, second, |event| at(event, 1));
    wait(&events, second, |event| *event == Event::Ended);
}

#[test]
fn going_to_another_place_in_a_crossfade_is_about_the_song_that_comes_up() {
    let (player, events, second) = crossing();
    player.seek(second, Duration::from_secs(1));
    wait(&events, second, |event| matches!(event, Event::Sought(_)));
    let seen = wait(&events, second, |event| *event == Event::Ended);
    // The place can be a sample before the one that was asked for.
    let before = |event: &Event| matches!(event, Event::Position(position) if *position < Duration::from_millis(999));
    assert!(!seen.iter().any(before), "{seen:?}");
    assert!(seen.iter().any(|event| at(event, 2)), "{seen:?}");
}

#[test]
fn nothing_is_left_of_a_crossfade_that_was_stopped() {
    let (player, events, _) = crossing();
    let other = player.play(fixture("tone.flac"));
    wait_for(&events, other, |event| *event == Event::Ended);
    is_quiet(&events);
    let (player, events, _) = crossing();
    player.stop();
    is_quiet(&events);
}

fn wait_for(events: &Receiver<(u64, Event)>, number: u64, found: impl Fn(&Event) -> bool) {
    loop {
        let (about, event) = events.recv_timeout(TIMEOUT).unwrap();
        if about == number && found(&event) {
            return;
        }
    }
}

#[test]
fn what_is_to_come_after_a_song_can_change_once_it_is_open() {
    let directory = tempfile::tempdir().unwrap();
    let songs = songs(directory.path());
    let gone = directory.path().join("gone.wav");
    let unplayable = Event::Unplayable("not found".to_owned());
    // What follows the first song instead of the second one, with which crossfade, and how that
    // ends. The first song comes to this second.
    let cases = [
        (None, CROSSFADE, Event::Ended, 2),
        (Some(&songs[2]), CROSSFADE, Event::Ended, 1),
        (Some(&songs[1]), None, Event::Ended, 2),
        // It is the same one, but has another number.
        (Some(&songs[1]), CROSSFADE, Event::Ended, 1),
        // The song before it is heard to its end.
        (Some(&gone), CROSSFADE, unplayable, 2),
    ];
    let first_song = &songs[0];
    thread::scope(|scope| {
        for (path, crossfade, end, last) in cases {
            let second_song = &songs[1];
            scope.spawn(move || {
                let (player, events) = player();
                let first = player.play(first_song.clone());
                let _ = player.set_next(first, Some(second_song.clone()), CROSSFADE);
                let mut seen = Vec::new();
                while last_second(&seen, first) != Some(1) {
                    seen.push(events.recv_timeout(TIMEOUT).unwrap());
                }
                let next = player.set_next(first, path.cloned(), crossfade);
                let expected = if path.is_some() {
                    vec![(next, Event::Follows), (next, end)]
                } else {
                    vec![(first, end)]
                };
                while seen.last() != expected.last() {
                    seen.push(events.recv_timeout(TIMEOUT).unwrap());
                }
                assert_eq!(last_second(&seen, first), Some(last), "{seen:?}");
                seen.retain(|(_, event)| over(event));
                assert_eq!(seen, expected);
            });
        }
    });
}

/// A player that decodes the picture of videos, which goes nowhere.
fn cinema() -> (Player, Receiver<(u64, Event)>) {
    let (player, events) = player();
    let mpv = core(Output::Silent, true).unwrap();
    mpv.set_property("vo", "null").unwrap();
    player.send(Message::Screen(Core { mpv, running: None }));
    (player, events)
}

fn video(name: &str) -> PathBuf {
    fixture(&format!("../playback/{name}.mp4"))
}

/// Whether this says that the file is open, and whether it is a video.
fn opened(news: &(u64, Event), number: u64, picture: bool) -> bool {
    let (about, event) = news;
    *about == number && matches!(event, Event::Opened(contents) if contents.picture == picture)
}

/// Play a video twice between two short songs. Nothing goes over into something else.
fn play_between_songs((player, events): (Player, Receiver<(u64, Event)>)) {
    let start = Instant::now();
    let song = || fixture("tone.flac");
    let mut number = player.play(song());
    for (path, picture) in [
        (video("video"), true),
        (video("video"), true),
        (song(), false),
    ] {
        let before = number;
        number = player.set_next(number, Some(path), CROSSFADE);
        let mut seen = Vec::new();
        while !seen
            .last()
            .is_some_and(|news| opened(news, number, picture))
        {
            seen.push(events.recv_timeout(TIMEOUT).unwrap());
        }
        assert!(seen.contains(&(number, Event::Follows)), "{seen:?}");
        if !picture {
            assert_eq!(last_second(&seen, before), Some(2), "{seen:?}");
        }
    }
    told(&events, number);
    // Each was heard as a whole, but what the sound system has of the end can overlap the start.
    let time = start.elapsed();
    assert!(time > Duration::from_millis(5700), "{time:?}");
}

#[test]
fn songs_and_videos_follow_each_other() {
    play_between_songs(cinema());
}

#[test]
fn a_video_is_heard_without_a_screen() {
    play_between_songs(player());
}

#[test]
fn a_video_is_paused_and_goes_on_from_another_place() {
    let (player, events) = cinema();
    // It has no sound to go by.
    let number = player.play(video("silent"));
    let seen = wait(&events, number, |event| at(event, 1));
    assert!(opened(&(number, seen[0].clone()), number, true));
    assert_eq!(seen[1], Event::Length(Duration::from_secs(3), true));
    player.pause(true);
    player.seek(number, Duration::from_secs(2));
    let sought = Event::Sought(Duration::from_secs(2));
    wait(&events, number, |event| *event == sought);
    while let Ok(news) = events.recv_timeout(Duration::from_millis(1200)) {
        assert!(!over(&news.1), "{news:?}");
    }
    // What is to follow can change until it is over, also while it is paused.
    player.set_next(number, Some(video("silent")), None);
    let song = player.set_next(number, Some(fixture("tone.flac")), None);
    player.pause(false);
    while events.recv_timeout(TIMEOUT).unwrap() != (song, Event::Follows) {}
    wait(&events, song, |event| *event == Event::Ended);
}

#[test]
fn a_video_that_was_stopped_or_replaced_is_not_heard_of_again() {
    let (player, events) = cinema();
    let number = player.play(video("video"));
    player.set_next(number, Some(fixture("tone.flac")), None);
    wait(&events, number, |event| at(event, 1));
    let song = player.play(fixture("../playback/silence.flac"));
    while !opened(&events.recv_timeout(TIMEOUT).unwrap(), song, false) {}
    let number = player.play(video("video"));
    while !opened(&events.recv_timeout(TIMEOUT).unwrap(), number, true) {}
    player.stop();
    // News about where it is can still be on their way. It has three seconds, and would be over.
    let start = Instant::now();
    let left = || Duration::from_millis(3500).saturating_sub(start.elapsed());
    while let Ok(news) = events.recv_timeout(left()) {
        assert!(news.0 == number && !over(&news.1), "{news:?}");
        assert!(start.elapsed() < Duration::from_millis(500), "{news:?}");
    }
}

#[test]
fn the_tracks_of_a_video_can_be_chosen() {
    let (player, events) = cinema();
    let concert = fixture("../playback/concert.mkv");
    let contents = |number, chosen: [Option<i64>; 2]| {
        let mut news = wait(&events, number, |event| matches!(event, Event::Opened(_)));
        let Some(Event::Opened(contents)) = news.pop() else {
            unreachable!("it was waited for");
        };
        let tracks = [&contents.audio, &contents.subtitles];
        let playing = tracks.map(|tracks| {
            let mut tracks = tracks.iter();
            tracks.find(|track| track.chosen).map(|track| track.number)
        });
        assert_eq!(playing, chosen);
        contents
    };
    let number = player.play(concert.clone());
    let found = contents(number, [Some(1), None]);
    let chapters = found.chapters.iter();
    let chapters = chapters.map(|chapter| (chapter.title.as_str(), chapter.start.as_millis()));
    let expected = [("First_song", 0), ("Second song", 1000), ("", 2500)];
    assert!(chapters.eq(expected), "{:?}", found.chapters);
    let describe = |track: &Track| {
        let channels = track.channels.unwrap_or_default();
        let parts = (&track.title, &track.language, &track.codec);
        format!("{parts:?} {channels}")
    };
    let audio: Vec<_> = found.audio.iter().map(describe).collect();
    let expected = [r#"("", "eng", "flac") 2"#, r#"("Hall", "jpn", "ac3") 6"#];
    assert_eq!(audio, expected);
    let languages = found.subtitles.iter().map(|track| &track.language);
    assert!(languages.eq(["eng", "ger"]));

    player.choose(number, Kind::Audio, Some(2));
    contents(number, [Some(2), None]);
    player.choose(number, Kind::Subtitles, Some(1));
    contents(number, [Some(2), Some(1)]);
    player.choose(number, Kind::Subtitles, None);
    contents(number, [Some(2), None]);
    // The next video starts with its own.
    player.choose(number, Kind::Subtitles, Some(2));
    contents(number, [Some(2), Some(2)]);
    let next = player.play(concert);
    player.choose(number, Kind::Audio, Some(2));
    contents(next, [Some(1), None]);
    player.stop();
    is_quiet(&events);
}

#[test]
fn a_video_has_the_subtitles_beside_it() {
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| folder.path().join(name);
    let concert = file("Live & loud #1.mp4");
    std::fs::copy(video("video"), &concert).unwrap();
    let text = "1\n00:00:00,000 --> 00:00:03,000\nHello\n";
    let others = [
        "Live & loud #10.srt",
        "Live & loud.srt",
        "Live & loud #1.txt",
    ];
    let own = ["Live & loud #1.srt", "Live & loud #1.de.srt"];
    for name in own.into_iter().chain(others) {
        std::fs::write(file(name), text).unwrap();
    }
    let (player, events) = cinema();
    let number = player.play(concert);
    let opened = wait(&events, number, |event| matches!(event, Event::Opened(_))).pop();
    let Some(Event::Opened(contents)) = opened else {
        unreachable!("it was waited for");
    };
    let found = contents.subtitles.iter();
    let mut found: Vec<_> = found
        .map(|track| (&*track.title, &*track.language))
        .collect();
    found.sort_unstable();
    assert_eq!(found, [(".de.srt", "de"), (".srt", "")]);
    assert!(contents.subtitles.iter().any(|track| track.chosen));
}
