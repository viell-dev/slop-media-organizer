use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use super::*;
use crate::tags::Field::*;

const ID: &str = "11111111-2222-3333-4444-555555555555";
const DATA: &str = include_str!("lanterns.json");

fn release(data: &str) -> Release {
    let request = Request::release(ID).unwrap();
    let Answer::Release(album) = read::answer(&request, data.as_bytes()).unwrap() else {
        panic!()
    };
    album
}

#[test]
fn search_links_terms_and_pages() {
    assert!(Request::search(" ", "", "").is_err());
    assert!(Request::search("", "", "https://elsewhere.test/release/123").is_err());
    assert!(Request::release("../release").is_err());
    for suffix in ["/?view=1", "/disc/2", "#disc1"] {
        let link = format!("https://musicbrainz.org/release/{ID}{suffix}");
        assert_eq!(
            Request::search("album", "artist", &link).unwrap(),
            Request::release(ID).unwrap()
        );
    }
    let query = |album| match Request::search(album, "", "").unwrap().0 {
        client::Kind::Search(query, 0) => query,
        _ => panic!(),
    };
    for (album, expected) in [
        (
            "Harbor (Live) [Disc 2]",
            r#"release:("Harbor (Live) [Disc 2]" OR "Harbor (Live)" OR "Harbor")"#,
        ),
        ("港（Harbor）", r#"release:("港（Harbor）" OR "港")"#),
        ("(Harbor)", r#"release:("(Harbor)")"#),
        ("(The) Harbor", r#"release:("(The) Harbor")"#),
        ("Harbor)", r#"release:("Harbor)")"#),
    ] {
        assert_eq!(query(album), expected);
    }
    let request = Request::search("A \"name\"", "A + B", "CAT 7").unwrap();
    let client::Kind::Search(q, 0) = &request.0 else {
        panic!()
    };
    assert_eq!(
        q,
        r#"release:("A \"name\"") AND artist:"A + B" AND (barcode:"CAT 7" OR catno:"CAT 7")"#
    );
    let response = format!(r#"{{"count":2,"releases":[{DATA}]}}"#);
    let Answer::Page(rows, Some(next)) = read::answer(&request, response.as_bytes()).unwrap()
    else {
        panic!()
    };
    assert_eq!(rows[0].count, 5);
    assert!(matches!(
        read::answer(&next, response.as_bytes()),
        Ok(Answer::Page(_, None))
    ));
    assert!(read::answer(&request, b"{}").is_err());
    assert!(read::answer(&request, b"{").is_err());
    assert_eq!(
        Request::disc([Some(1000), Some(2000)].into_iter())
            .unwrap()
            .0,
        client::Kind::Disc("1+2+375+150+225".into())
    );
    assert_eq!(Request::disc([Some(1000), None].into_iter()), None);
}

#[test]
fn distinct_values_and_credits_never_copy_unscoped_people() {
    let album = release(DATA);
    let tags = &album.edition.tags;
    assert_eq!(tags[&Label], ["Pier Nine", "Low Tide"]);
    assert_eq!(tags[&CatalogNumber], ["PIER 012", "LT 12"]);
    assert_eq!(tags[&ReleaseType], ["album", "compilation"]);
    assert!(!tags.contains_key(&Compilation));
    assert_eq!(tags[&OriginalDate], ["2004"]);
    assert_eq!(tags[&ReleaseDate], ["2019-05-10"]);
    assert_eq!(tags[&ReleaseCountry], ["XW"]);
    assert!(!tags.contains_key(&Producer));
    let song = &album.tracks[1].tags;
    assert_eq!(song[&Artist], ["Ada Fern feat. Tom Reed"]);
    assert_eq!(song[&ArtistSplit], ["␟Ada Fern␟ feat. ␟Tom Reed␟"]);
    assert_eq!(song[&ArtistSort], ["Fern, Ada feat. Reed, Thomas"]);
    assert_eq!(song[&Isrc], ["XX0000000001", "XX0000000002"]);
    assert_eq!(song[&Composer], ["Ada Fern", "Tom Reed"]);
    assert_eq!(song[&Work], ["At the Quay"]);
    assert_eq!(song[&Producer], ["Nora Vale"]);
    assert_eq!(song[&Performer], ["Tom Reed (guitar)"]);
    assert_eq!(song[&DiscSubtitle], ["Winter"]);
    assert!(!album.tracks[2].tags.contains_key(&Producer));
    assert!(!album.tracks[2].tags.contains_key(&DjMixer));
    assert_eq!(album.tracks[5].tags[&DjMixer], ["The Quiet Hours"]);
}

#[test]
fn ids_follow_the_edition_track_and_each_credited_person_in_order() {
    let album = release(DATA);
    let tags = &album.edition.tags;
    let ada = "22222222-2222-3333-4444-555555555555";
    let tom = "55555555-2222-3333-4444-555555555555";
    assert_eq!(tags[&MbReleaseId], [ID]);
    assert_eq!(tags[&MbReleaseArtistId], [ada]);
    assert_eq!(
        tags[&MbReleaseGroupId],
        ["33333333-2222-3333-4444-555555555555"]
    );
    let song = &album.tracks[1].tags;
    assert_eq!(
        song[&MbRecordingId],
        ["66666666-2222-3333-4444-555555555555"]
    );
    assert_eq!(
        song[&MbReleaseTrackId],
        ["44444444-2222-3333-4444-555555555555"]
    );
    assert_eq!(song[&MbWorkId], ["77777777-2222-3333-4444-555555555555"]);
    assert_eq!(song[&MbArtistId], [ada, tom]);
    assert_eq!(song[&MbComposerId], [ada, tom]);
    // Neither a missing ID nor the malformed "once" on the next recording is an edit.
    assert!(!album.tracks[2].tags.contains_key(&MbReleaseTrackId));
    assert!(!album.tracks[2].tags.contains_key(&MbRecordingId));
}

#[test]
fn special_tracks_are_separate_and_missing_data_stays_missing() {
    let album = release(DATA);
    assert_eq!(album.tracks.len(), 7);
    assert!(!album.incomplete);
    assert_eq!(album.tracks[0].position, 0);
    assert_eq!(album.tracks[4].tags[&TrackTotal], ["3"]);
    assert_eq!(album.tracks[5].number, "A1");
    assert_eq!(album.tracks[5].tags[&TrackNumber], ["1"]);
    assert_eq!(album.tracks[5].tags[&DiscTotal], ["2"]);
    assert_eq!(album.tracks[6].length, None);
    let album = release(
        &DATA
            .replace("\"track-count\": 3", "\"track-count\": 4")
            .replace("\"date\"", "\"missing\"")
            .replace(
                "22222222-2222-3333-4444-555555555555",
                "89ad4ac3-39f7-470e-963a-56509c546377",
            ),
    );
    assert!(album.incomplete);
    assert!(!album.edition.tags.contains_key(&ReleaseDate));
    assert_eq!(album.edition.tags[&Compilation], ["1"]);
}

#[test]
fn exact_ids_before_other_claims_and_no_shifts_or_ties() {
    let album = release(DATA);
    let mut songs = vec![Song::default(); 7];
    songs[0].title = "THE FERRY HOME".into();
    songs[1].track.clone_from(&album.tracks[1].id);
    songs[1].recording = "once".into();
    songs[2].recording = "once".into();
    songs[3].recording.clone_from(&album.tracks[1].recording);
    songs[4].title = "Glass Harbor".into();
    songs[5].position = Some(1);
    songs[5].disc = Some(2);
    assert_eq!(
        match_tracks(&songs, &album.tracks),
        [Some(3), Some(1), Some(2), None, None, Some(5), None]
    );
    songs[1] = Song {
        length: Some(252_500),
        ..Song::default()
    };
    assert_eq!(match_tracks(&songs[..2], &album.tracks), [Some(3), Some(1)]);
    songs[2] = songs[1].clone();
    assert_eq!(
        match_tracks(&songs[..3], &album.tracks),
        [Some(3), None, None]
    );
}

#[test]
fn files_that_all_fit_in_order_need_no_names() {
    let mut album = release(DATA);
    album.tracks.truncate(4);
    for (track, length) in album
        .tracks
        .iter_mut()
        .zip([90_000, 200_000, 201_000, 250_000])
    {
        track.length = Some(length);
    }
    let songs = [91_000, 201_000, 200_000, 257_000].map(|length| Song {
        length: Some(length),
        ..Song::default()
    });
    let found = |change: &dyn Fn(&mut Vec<Song>)| {
        let mut songs = songs.to_vec();
        change(&mut songs);
        match_tracks(&songs, &album.tracks)
    };
    let in_order = [Some(0), Some(1), Some(2), Some(3)];
    assert_eq!(found(&|_| ()), in_order, "two of them have the same length");
    let title = album.tracks[2].tags[&Title][0].clone();
    assert_eq!(found(&|songs| songs[2].title.clone_from(&title)), in_order);

    // Each of these says that the order is another one, or that it is not known.
    let alone = [Some(0), None, None, None];
    assert_eq!(found(&|songs| songs[3].length = None), alone);
    assert_eq!(found(&|songs| songs[3].length = Some(261_000)), alone);
    assert_eq!(
        found(&|songs| songs[1].title.clone_from(&title)),
        [Some(0), Some(2), None, None]
    );
    assert_eq!(found(&|songs| drop(songs.pop())), alone[..3]);

    // The second and third are copies of the same track, so the other one is missing.
    let id = &album.tracks[1].id;
    let copies: [&dyn Fn(&mut Song); 4] = [
        &|song| song.track.clone_from(id),
        &|song| song.recording.clone_from(&album.tracks[1].recording),
        &|song| song.title.clone_from(&album.tracks[1].tags[&Title][0]),
        &|song| song.position = Some(album.tracks[1].position),
    ];
    for copy in copies {
        assert_eq!(found(&|songs| songs[1..3].iter_mut().for_each(copy)), alone);
    }
}

#[test]
fn files_of_swapped_discs_are_not_matched_in_order() {
    let mut album = release(DATA);
    album.tracks.truncate(4);
    for (place, track) in album.tracks.iter_mut().enumerate() {
        track.disc = place / 2 + 1;
        track.length = Some(200_000);
    }
    let found = |discs: [usize; 4]| {
        let songs = discs.map(|disc| Song {
            disc: Some(disc),
            length: Some(200_000),
            ..Song::default()
        });
        match_tracks(&songs, &album.tracks)
    };
    assert_eq!(found([1, 1, 2, 2]), [Some(0), Some(1), Some(2), Some(3)]);
    assert_eq!(found([2, 2, 1, 1]), [None; 4]);
}

#[test]
fn busy_then_success_cached_and_stoppable() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let mut last = None;
        for status in ["503 Busy", "200 OK", "200 OK"] {
            let (mut socket, _) = listener.accept().unwrap();
            let now = Instant::now();
            if let Some(start) = last {
                assert!(now.duration_since(start) >= Duration::from_secs(1));
            }
            last = Some(now);
            let request = BufReader::new(&socket)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(request.contains(env!("CARGO_PKG_REPOSITORY")));
            assert!(request.contains("query="));
            let body = if request.contains("broken") {
                "{"
            } else {
                r#"{"releases":[]}"#
            };
            write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let client = Client::default();
    let stop = AtomicBool::new(false);
    let retry = AtomicBool::new(false);
    let fetch = |base: &str, name, seconds| {
        client.fetch(
            &Request::search(name, "", "").unwrap(),
            &stop,
            || retry.store(true, Ordering::Relaxed),
            base,
            Duration::from_secs(seconds),
        )
    };
    let first = fetch(&base, "normal", 15).unwrap();
    assert!(retry.load(Ordering::Relaxed));
    assert!(std::sync::Arc::ptr_eq(
        &first,
        &fetch(&base, "normal", 15).unwrap()
    ));
    assert!(fetch(&base, "broken", 15).unwrap_err().contains("read"));
    server.join().unwrap();
    stop.store(true, Ordering::Relaxed);
    assert!(fetch(&base, "stop", 15).unwrap_err().contains("stopped"));
    stop.store(false, Ordering::Relaxed);

    // Nothing waits for this request, as it may not be sent in time on a busy computer.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", silent.local_addr().unwrap());
    assert!(fetch(&base, "silent", 2).unwrap_err().contains("time"));
}

#[test]
fn a_connection_that_ends_late_is_tried_again() {
    let search = |base: &str| {
        let retry = AtomicBool::new(false);
        let answer = Client::default().fetch(
            &Request::search("late", "", "").unwrap(),
            &AtomicBool::new(false),
            || retry.store(true, Ordering::Relaxed),
            base,
            Duration::from_secs(15),
        );
        (answer, retry.into_inner())
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        for wait in [0, 1100] {
            let (socket, _) = listener.accept().unwrap();
            thread::sleep(Duration::from_millis(wait));
            drop(socket);
        }
        let (mut socket, _) = listener.accept().unwrap();
        let lines = BufReader::new(&socket).lines().map(Result::unwrap);
        assert!(lines.take_while(|line| !line.is_empty()).count() > 1);
        let answer = "HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n";
        write!(socket, "{answer}{{\"releases\":[]}}").unwrap();
    });
    let (answer, retried) = search(&base);
    assert!(answer.unwrap_err().contains("Could not reach") && !retried);
    let (answer, retried) = search(&base);
    assert!(answer.is_ok() && retried);
    server.join().unwrap();
}

// What a request may ask for with `inc`. MusicBrainz answers any other word with an error. A release
// takes more kinds of relationships than the ones here.
const INC_FOR_DISC: &[&str] = &[
    "artist-credits",
    "artists",
    "isrcs",
    "labels",
    "recordings",
    "release-groups",
];
const INC_FOR_RELEASE: &[&str] = &[
    "artist-credits",
    "artist-rels",
    "artists",
    "discids",
    "isrcs",
    "labels",
    "media",
    "recording-level-rels",
    "recordings",
    "release-groups",
    "work-level-rels",
    "work-rels",
];

#[test]
fn requests_ask_only_for_what_the_service_knows() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let page = format!(r#"{{"release-count":1,"releases":[{DATA}]}}"#);
    let disc = Request::disc([Some(1000), Some(2000)].into_iter()).unwrap();
    let cases = [
        (disc, "/discid/-?", INC_FOR_DISC, page),
        (
            Request::release(ID).unwrap(),
            "/release/",
            INC_FOR_RELEASE,
            DATA.to_owned(),
        ),
    ];
    for (request, start, known, body) in cases {
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                let (mut socket, _) = listener.accept().unwrap();
                let lines = BufReader::new(&socket).lines().map(Result::unwrap);
                let lines: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                lines[0].split(' ').nth(1).unwrap().to_owned()
            });
            let stop = AtomicBool::new(false);
            let wait = Duration::from_secs(15);
            let answer = Client::default().fetch(&request, &stop, || (), &base, wait);
            // The formats and track counts are there without a word for them.
            let edition = match &*answer.unwrap() {
                Answer::Page(rows, _) => rows[0].clone(),
                Answer::Release(album) => album.edition.clone(),
            };
            assert_eq!(edition.media.len(), 2);
            let path = server.join().unwrap();
            assert!(path.starts_with(start), "{path}");
            let (_, asked) = path.split_once("&inc=").unwrap();
            for word in asked.split('+') {
                assert!(known.contains(&word), "{word} in {path}");
            }
        });
    }
}

#[test]
fn hundreds_of_tracks_across_media_and_an_incomplete_last_disc() {
    let mut box_set: serde_json::Value = serde_json::from_str(DATA).unwrap();
    let mut media = Vec::new();
    for disc in 1..=20 {
        let tracks: Vec<_> = (1..=20)
            .map(|p| serde_json::json!({"position":p,"title":format!("Song {p}")}))
            .collect();
        media.push(serde_json::json!({"position":disc,"track-count":20,"tracks":tracks}));
    }
    box_set["media"] = media.into();
    box_set["track-count"] = 401.into();
    let album = release(&box_set.to_string());
    assert_eq!(album.tracks.len(), 400);
    assert!(album.incomplete);
    let songs: Vec<_> = album
        .tracks
        .iter()
        .rev()
        .map(|track| Song {
            position: Some(track.position),
            disc: Some(track.disc),
            ..Song::default()
        })
        .collect();
    let expected: Vec<_> = (0..400).rev().map(Some).collect();
    assert_eq!(match_tracks(&songs, &album.tracks), expected);
}

#[test]
fn the_archive_gets_only_the_release_id_and_redirects_to_the_picture() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        for step in 0..5 {
            let (mut socket, _) = listener.accept().unwrap();
            let request = BufReader::new(&socket)
                .lines()
                .map(Result::unwrap)
                .take_while(|line| !line.is_empty())
                .collect::<Vec<_>>();
            let path = if step == 1 {
                "/art.jpg".to_owned()
            } else {
                format!("/release/{ID}/front-1200")
            };
            assert_eq!(request[0], format!("GET {path} HTTP/1.1"));
            assert!(
                request
                    .iter()
                    .any(|line| line.contains(env!("CARGO_PKG_REPOSITORY")))
            );
            let (status, data) = match step {
                0 => (
                    format!("307 Redirect\r\nLocation: http://127.0.0.1:{port}/art.jpg"),
                    vec![],
                ),
                1 => ("200 OK".into(), b"\xff\xd8\xff\xe0picture".to_vec()),
                2 => ("404 Missing".into(), vec![]),
                3 => ("200 OK".into(), b"not an image".to_vec()),
                _ => ("200 OK".into(), vec![0; crate::tags::pictures::LIMIT + 1]),
            };
            // The client can leave as soon as it sees Location. Send the headers together.
            let headers = format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                data.len()
            );
            socket.write_all(headers.as_bytes()).unwrap();
            socket.write_all(&data).unwrap();
        }
    });
    let client = Client::loopback(port);
    assert!(client.front("../other").unwrap_err().contains("release ID"));
    let cover = client.front(ID).unwrap();
    assert_eq!(cover.kind, crate::tags::pictures::Kind::FRONT);
    assert_eq!(cover.bytes().unwrap().as_ref(), b"\xff\xd8\xff\xe0picture");
    assert!(client.front(ID).unwrap_err().contains("No front cover"));
    assert!(client.front(ID).unwrap_err().contains("JPEG"));
    assert!(client.front(ID).unwrap_err().contains("12 MB"));
    server.join().unwrap();
}
