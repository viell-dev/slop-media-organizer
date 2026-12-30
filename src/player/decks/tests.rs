use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
    time::Instant,
};

use super::{
    super::{
        Contents, DiscMenu, DiscTitle, Player, Track, core, probe,
        tests::{TIMEOUT, at, fixture, over, player, wait, write_samples},
    },
    *,
};

use crate::disc::tests::{blu_ray, disc, unpack_dvd};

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
    // The last one can end before its place is told again.
    let seconds = [first, second].map(|number| last_second(&seen, number));
    assert_eq!(seconds, [Some(1), Some(1)], "{seen:?}");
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

/// Those of these files that this program has open.
#[cfg(target_os = "linux")]
fn open(files: &[PathBuf]) -> Vec<bool> {
    let open = fs::read_dir("/proc/self/fd").unwrap();
    let open = open.filter_map(|file| fs::read_link(file.ok()?.path()).ok());
    let open: Vec<_> = open.collect();
    files.iter().map(|file| open.contains(file)).collect()
}

#[cfg(target_os = "linux")]
#[test]
fn files_that_are_not_needed_any_more_are_closed_when_it_says_so() {
    let directory = tempfile::tempdir().unwrap();
    let songs = songs(directory.path());
    let (player, events) = player();
    for crossfade in [CROSSFADE, None] {
        let first = player.play(songs[0].clone());
        let _ = player.set_next(first, Some(songs[1].clone()), crossfade);
        wait_for(&events, first, |event| at(event, 0));
        let start = Instant::now();
        while open(&songs) != [true, true, false] {
            assert!(start.elapsed() < TIMEOUT, "{:?}", open(&songs));
            thread::sleep(MILLISECOND);
        }
        if crossfade.is_some() {
            let _ = player.set_next(first, None::<PathBuf>, None);
            player.closed().wait();
            assert_eq!(open(&songs), [true, false, false]);
        }
        player.stop();
        player.closed().wait();
        assert_eq!(open(&songs), [false; 3], "{crossfade:?}");
    }
    // It plays again afterwards.
    let last = player.play(songs[2].clone());
    wait_for(&events, last, |event| *event == Event::Ended);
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
    player.send(Message::Screen(screen()));
    (player, events)
}

fn screen() -> Core {
    let mpv = core(Output::Silent, true).unwrap();
    mpv.set_property("vo", "null").unwrap();
    Core {
        mpv,
        running: Some(std::sync::mpsc::channel().0),
    }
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
    fs::copy(video("video"), &concert).unwrap();
    let text = "1\n00:00:00,000 --> 00:00:03,000\nHello\n";
    let others = [
        "Live & loud #10.srt",
        "Live & loud.srt",
        "Live & loud #1.txt",
    ];
    let own = ["Live & loud #1.srt", "Live & loud #1.de.srt"];
    for name in own.into_iter().chain(others) {
        fs::write(file(name), text).unwrap();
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

/// Wait until this file is open, and return what it has.
fn contents(events: &Receiver<(u64, Event)>, number: u64) -> Contents {
    let opened = |event: &Event| matches!(event, Event::Opened(_));
    match wait(events, number, opened).pop() {
        Some(Event::Opened(contents)) => contents,
        _ => unreachable!("it was waited for"),
    }
}

/// Play the rest, and return the furthest position. What comes after a title of a DVD can have been
/// reported before it was noticed, as the window only takes a later one.
fn play_out(events: &Receiver<(u64, Event)>, number: u64) -> Duration {
    let mut last = Duration::ZERO;
    for event in wait(events, number, |event| *event == Event::Ended) {
        if let Event::Position(position) | Event::Sought(position) = event {
            last = last.max(position);
        }
    }
    last
}

#[test]
fn a_title_of_a_disc_plays_to_its_end_and_no_further() {
    let folder = tempfile::tempdir().unwrap();
    let flat = folder.path().join("Live, 100% ü #1");
    unpack_dvd(&flat);
    let play = |path: PathBuf, length: u32, from: u32| {
        let (player, events) = cinema();
        let number = player.play(path.clone());
        assert!(contents(&events, number).picture);
        let start = Instant::now();
        if from > 0 {
            player.seek(number, Duration::from_secs(from.into()));
        }
        let last = play_out(&events, number).as_secs_f64();
        let taken = start.elapsed().as_secs_f64();
        let (length, left) = (f64::from(length), f64::from(length - from));
        let about = |time: f64, expected: f64| (expected - 2.0..expected + 2.0).contains(&time);
        assert!(about(last, length), "{path:?} {last}");
        assert!(about(taken, left), "{path:?} {taken}");
    };
    thread::scope(|scope| {
        scope.spawn(|| play(disc("dvd.iso"), 6, 0));
        scope.spawn(|| play(flat.join("VIDEO_TS.IFO"), 6, 3));
        // Up to 0.40, the clock of mpv starts where it has read ahead to. In such a small Blu-ray
        // that is far from the start, so a jump would go somewhere else.
        scope.spawn(|| play(blu_ray(), 8, 0));
        scope.spawn(|| play(disc("bluray.iso"), 3, 0));
    });
}

#[test]
fn a_disc_has_titles_to_choose_from() {
    let (player, events) = cinema();
    let number = player.play(disc("dvd.iso"));
    let first = contents(&events, number);
    let languages = first.audio.iter().map(|track| &*track.language);
    assert!(languages.eq(["en", "ja"]), "{:?}", first.audio);
    assert_eq!(first.chapters.len(), 3);
    let title = |number, seconds, chosen| DiscTitle {
        number,
        length: Duration::from_secs(seconds),
        chosen,
    };
    let version = libmpv2::Mpv::new()
        .unwrap()
        .get_property::<String>("mpv-version");
    if version.unwrap().contains("0.37.") {
        assert_eq!(first.titles, []);
        return;
    }
    assert_eq!(first.titles, [title(0, 3, false), title(1, 6, true)]);
    let next = player.set_next(number, Some(fixture("tone.flac")), None);
    player.seek(number, Duration::from_secs(4));
    player.pause(true);
    player.choose_title(number, 0);
    wait(&events, number, |event| {
        *event == Event::Sought(Duration::ZERO)
    });
    let second = contents(&events, number);
    assert_eq!(second.titles, [title(0, 3, true), title(1, 6, false)]);
    let news = wait(&events, number, |event| matches!(event, Event::Length(..)));
    assert_eq!(
        news.last(),
        Some(&Event::Length(Duration::from_secs(3), true))
    );
    // It waits, and then goes on with what was to follow.
    let until = Instant::now() + Duration::from_millis(300);
    while let Ok((_, news)) = events.recv_timeout(until.saturating_duration_since(Instant::now())) {
        assert!(!matches!(news, Event::Follows | Event::Ended), "{news:?}");
        // libmpv 0.40 has its start a few milliseconds late.
        let moved = matches!(news, Event::Position(position) if position > MILLISECOND * 50);
        assert!(!moved, "{news:?}");
    }
    player.pause(false);
    while events.recv_timeout(TIMEOUT).unwrap() != (next, Event::Follows) {}
}

#[test]
fn a_disc_without_a_screen_does_not_offer_its_menu() {
    let (player, events) = player();
    let number = player.play(disc("menu.iso"));
    let first = contents(&events, number);
    assert!(first.picture);
    assert_eq!(first.menu, DiscMenu::Unavailable);
}

/// A four-second video with silence, made with dvdauthor without any menus.
#[test]
fn a_dvd_without_a_menu_keeps_playing_its_title() {
    let (player, events) = cinema();
    let number = player.play(disc("no-menu/VIDEO_TS/VIDEO_TS.IFO"));
    if contents(&events, number).menu == DiscMenu::Unavailable {
        return;
    }
    player.open_menu(number);
    let seen = wait(&events, number, |event| {
        matches!(event, Event::NoMenu(_) | Event::Ended)
    });
    assert!(matches!(seen.last(), Some(Event::NoMenu(_))), "{seen:?}");
    assert!(play_out(&events, number).as_secs() >= 3);
}

/// A second handle can see the menu clip that is hidden from the playlist.
fn with_menu() -> (Player, Receiver<(u64, Event)>, libmpv2::Mpv) {
    let (player, events) = player();
    let screen = screen();
    let mpv = screen.mpv.create_client(None).unwrap();
    player.send(Message::Screen(screen));
    (player, events, mpv)
}

fn buttons(mpv: &libmpv2::Mpv, dvd: bool) {
    let start = Instant::now();
    loop {
        // The highlight of the DVD button is a subtitle. The Blu-ray buttons
        // appear during the first second of the menu clip.
        if dvd {
            if mpv.get_property::<i64>("current-tracks/sub/id").is_ok() {
                return;
            }
        } else if mpv.get_property::<f64>("time-pos").is_ok_and(|t| t > 0.5) {
            return;
        }
        assert!(start.elapsed() < TIMEOUT, "no menu buttons");
        thread::sleep(TICK);
    }
}

#[test]
fn a_dvd_with_only_a_title_menu_opens_it() {
    let (player, events) = cinema();
    let number = player.play(disc("dvd.iso"));
    if contents(&events, number).menu == DiscMenu::Unavailable {
        return;
    }
    player.open_menu(number);
    let seen = wait(&events, number, |event| {
        matches!(event, Event::Opened(c) if c.menu == DiscMenu::Shown)
            || matches!(event, Event::NoMenu(_) | Event::Ended)
    });
    assert!(matches!(seen.last(), Some(Event::Opened(_))), "{seen:?}");
}

#[test]
fn the_dvd_menu_has_a_highlight_and_returns_to_the_film() {
    let (player, events, mpv) = with_menu();
    let number = player.play(disc("menu.iso"));
    if contents(&events, number).menu == DiscMenu::Unavailable {
        return;
    }
    player.choose(number, Kind::Subtitles, None);
    wait(&events, number, |event| at(event, 4));
    player.open_menu(number);
    wait(
        &events,
        number,
        |event| matches!(event, Event::Opened(c) if c.menu == DiscMenu::Shown),
    );
    buttons(&mpv, true);
    player.navigate(number, DiscAction::Back);
    let seen = wait(&events, number, |event| at(event, 5) || at(event, 6));
    let mut length = 0;
    let mut jump = None;
    for event in &seen {
        match event {
            Event::Length(d, _) => length = d.as_secs(),
            Event::Sought(d) => jump = Some((length, d.as_secs())),
            _ => {}
        }
    }
    assert!(matches!(jump, Some((24, 3..=5))), "{seen:?}");
    seek_in_menu_mode(&player, &events, number);
}

// A seek from the controls has just one destination, also in menu mode.
fn seek_in_menu_mode(player: &Player, events: &Receiver<(u64, Event)>, number: u64) {
    let to = Duration::from_secs(9);
    player.seek(number, to);
    let mut seen = wait(events, number, |event| at(event, 10) || at(event, 11));
    seen.retain(|event| matches!(event, Event::Sought(_)));
    assert_eq!(seen, [Event::Sought(to)]);
}

#[test]
fn closing_a_blu_ray_popup_reports_the_position_in_the_video() {
    let (player, events, mpv) = with_menu();
    let number = player.play(disc("hdmv/BDMV/index.bdmv"));
    if contents(&events, number).menu == DiscMenu::Unavailable {
        return;
    }
    let shown = |event: &Event| matches!(event, Event::Opened(c) if c.menu == DiscMenu::Shown);
    player.open_menu(number);
    wait(&events, number, shown);
    buttons(&mpv, false);
    player.navigate(number, DiscAction::Select);
    wait(&events, number, |event| at(event, 4));
    // This first key comes before mpv has noticed the pop-up itself.
    player.open_menu(number);
    player.navigate(number, DiscAction::Back);
    wait(&events, number, shown);
    player.navigate(number, DiscAction::Back);
    let seen = wait(&events, number, |event| at(event, 6) || at(event, 7));
    assert!(
        seen.iter()
            .any(|e| matches!(e, Event::Sought(d) if (4..=6).contains(&d.as_secs()))),
        "{seen:?}"
    );
    seek_in_menu_mode(&player, &events, number);
}

fn copy_all(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let to = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_all(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// Many discs from a shop go on to their video after an introduction, instead of their menu.
#[test]
fn the_menu_of_a_blu_ray_opens_even_if_the_disc_starts_with_its_video() {
    let folder = tempfile::tempdir().unwrap();
    let index = disc("hdmv/BDMV/index.bdmv");
    copy_all(index.parent().unwrap(), &folder.path().join("BDMV"));
    let objects = folder.path().join("BDMV/MovieObject.bdmv");
    let mut data = fs::read(&objects).unwrap();
    // The disc begins with the fourth object, which jumps to title 3, the one with the menu.
    assert_eq!(data[138..146], [0x21, 0x81, 0, 0, 0, 0, 0, 3]);
    data[145] = 1;
    fs::write(&objects, data).unwrap();
    let (player, events, mpv) = with_menu();
    let number = player.play(folder.path().join("BDMV/index.bdmv"));
    if contents(&events, number).menu == DiscMenu::Unavailable {
        return;
    }
    player.open_menu(number);
    let seen = wait(&events, number, |event| {
        matches!(event, Event::Opened(c) if c.menu == DiscMenu::Shown)
            || matches!(event, Event::NoMenu(_) | Event::Ended)
    });
    assert!(matches!(seen.last(), Some(Event::Opened(_))), "{seen:?}");
    buttons(&mpv, false);
    player.navigate(number, DiscAction::Select);
    let menu = |event: &Event| match event {
        Event::Opened(contents) => Some(contents.menu),
        _ => None,
    };
    wait(&events, number, |event| {
        menu(event) == Some(DiscMenu::Playing)
    });
    // The menu does not come back while the video that was chosen there plays.
    let seen = wait(&events, number, |event| at(event, 7));
    let mut menus = seen.iter().filter_map(menu);
    assert!(menus.all(|menu| menu == DiscMenu::Playing), "{seen:?}");
}

/// A DVD made with dvdauthor and a Blu-ray made with bdmvkit. Each starts with
/// a blue video, with an orange one on the second button of a two-button menu.
#[test]
fn disc_menus_play_the_chosen_video_in_the_same_playlist_entry() {
    for name in ["menu.iso", "hdmv/BDMV/index.bdmv"] {
        let (player, events, mpv) = with_menu();
        let number = player.play(disc(name));
        let first = contents(&events, number);
        if first.menu == DiscMenu::Unavailable {
            let version = mpv.get_property::<String>("mpv-version").unwrap();
            assert!(!version.contains("0.42."), "{name} {first:?}");
            continue;
        }
        assert_eq!(first.menu, DiscMenu::Available);
        assert_eq!(first.titles.len(), 2, "{name} {first:?}");
        // On Blu-ray, mpv numbers titles in the order it finds the playlists.
        // The short menu clip can have a number between the two videos.
        let title = |seconds| {
            first
                .titles
                .iter()
                .find(|t| t.length.as_secs() == seconds)
                .unwrap_or_else(|| panic!("{name} {first:?}"))
        };
        assert!(title(24).chosen);
        let mut interview = *title(13);
        assert!(!interview.chosen);
        interview.chosen = true;
        let next = player.set_next(
            number,
            Some(fixture("tone.flac")),
            Some(Duration::from_secs(8)),
        );
        let go = |action| player.navigate(number, action);
        let until = |found: &dyn Fn(&Event) -> bool| {
            let start = Instant::now();
            loop {
                let (about, event) = events.recv_timeout(TIMEOUT).unwrap();
                assert_eq!(about, number, "{name} {event:?}");
                assert!(
                    !matches!(
                        event,
                        Event::Ended | Event::Failed(_) | Event::Unplayable(_) | Event::NoMenu(_)
                    ),
                    "{name} {event:?}"
                );
                assert!(start.elapsed() < TIMEOUT, "{name} {event:?}");
                if found(&event) {
                    break;
                }
            }
        };
        player.open_menu(number);
        until(
            &|event| matches!(event, Event::Opened(c) if c.menu == DiscMenu::Shown && c.picture && c.chapters.is_empty() && c.titles.len() == 2),
        );
        until(&|event| *event == Event::Length(Duration::ZERO, false));
        player.seek(number, Duration::from_secs(8));
        buttons(&mpv, name == "menu.iso");
        go(DiscAction::Right);
        go(DiscAction::Select);
        until(
            &|event| matches!(event, Event::Opened(c) if c.menu == DiscMenu::Playing && c.chapters.len() == 2 && c.titles.contains(&interview)),
        );
        until(&|event| matches!(event, Event::Length(d, true) if d.as_secs() == 13));
        // Two seconds into the Blu-ray interview there is no pop-up, and the top
        // menu can take more than a second to appear after mpv is asked for it.
        until(&|event| at(event, 2));
        player.open_menu(number);
        until(&|event| matches!(event, Event::Opened(c) if c.menu == DiscMenu::Shown));
        player.choose_title(number, interview.number);
        until(
            &|event| matches!(event, Event::Opened(c) if c.menu == DiscMenu::Available && c.titles.contains(&interview)),
        );
        until(&|event| matches!(event, Event::Length(d, true) if d.as_secs() == 13));
        player.seek(number, Duration::from_secs(11));
        wait(&events, number, |event| at(event, 11) || at(event, 12));
        while events.recv_timeout(TIMEOUT).unwrap() != (next, Event::Follows) {}
    }
}

/// A BD-J disc can wait indefinitely for its menu to draw. Choosing a title must
/// interrupt the open itself, even before the player gets the first picture.
#[test]
fn a_title_can_replace_a_blu_ray_menu_while_it_opens() {
    let (player, events) = cinema();
    let number = player.play(disc("hdmv/BDMV/index.bdmv"));
    let first = contents(&events, number);
    if first.menu == DiscMenu::Unavailable {
        return;
    }
    let mut interview = *first
        .titles
        .iter()
        .find(|t| t.length.as_secs() == 13)
        .unwrap();
    player.open_menu(number);
    player.choose_title(number, interview.number);
    let opening = contents(&events, number);
    assert_eq!(opening.menu, DiscMenu::Opening);
    assert!(opening.picture && opening.chapters.is_empty());
    assert_eq!(opening.titles.len(), first.titles.len());
    assert!(opening.titles.iter().all(|t| !t.chosen));
    // The menu might already have appeared by the time the command reaches the player.
    interview.chosen = true;
    let start = Instant::now();
    loop {
        let next = contents(&events, number);
        assert!(start.elapsed() < TIMEOUT, "{next:?}");
        if next.menu == DiscMenu::Available {
            assert!(next.titles.contains(&interview));
            break;
        }
    }
    wait(
        &events,
        number,
        |event| matches!(event, Event::Length(d, true) if d.as_secs() == 13),
    );
    wait(&events, number, |event| at(event, 1));
}

/// What is missing depends on the libraries that are here. None has a key for this one.
#[test]
fn a_protected_blu_ray_disc_says_what_it_needs() {
    let folder = tempfile::tempdir().unwrap();
    let index = folder.path().join("BDMV/index.bdmv");
    let keys = folder.path().join("AACS/Unit_Key_RO.inf");
    for path in [&index, &keys] {
        fs::create_dir(path.parent().unwrap()).unwrap();
    }
    fs::copy(blu_ray(), &index).unwrap();
    fs::write(keys, "none").unwrap();
    let reason = probe(&index).unwrap_err();
    assert!(reason.starts_with("it is copy-protected, and"), "{reason}");
    let (player, events) = cinema();
    let number = player.play(index);
    let news = wait(&events, number, |event| {
        matches!(event, Event::Unplayable(_))
    });
    assert_eq!(news, [Event::Unplayable(reason)]);
    // The next one has nothing to do with that.
    let number = player.play(disc("bluray.iso"));
    assert!(contents(&events, number).picture);
}

#[test]
fn a_file_after_a_disc_is_played_as_usual() {
    let (player, events) = cinema();
    let number = player.play(disc("dvd.iso"));
    contents(&events, number);
    let next = player.play(video("video"));
    let what = loop {
        let (about, event) = events.recv_timeout(TIMEOUT).unwrap();
        if let (true, Event::Opened(contents)) = (about == next, event) {
            break contents;
        }
    };
    assert_eq!(what.titles, []);
    assert!(play_out(&events, next) >= Duration::from_secs(2));
    // A file without a disc is no reason to stop for long.
    let gone = player.play(PathBuf::from("/gone/VIDEO_TS/VIDEO_TS.IFO"));
    let news = wait(&events, gone, |event| matches!(event, Event::Unplayable(_)));
    assert_eq!(
        news.last(),
        Some(&Event::Unplayable("not found".to_owned()))
    );
}
