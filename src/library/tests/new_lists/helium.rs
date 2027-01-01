//! What becomes of the field of Helium when a recording gets another list of subtracks.

use super::{
    super::kinds::{HELIUM, KINDS, Kind, chosen, stored},
    *,
};

/// The recording of a kind of metadata, with this text in the field.
fn with_helium(kind: &Kind, text: &str) -> Recording {
    let dir = kind.folder(&[(kind.helium, text)]);
    let path = dir.path().join(kind.file);
    Recording::open(dir, path).in_library()
}

fn place(start: u64, was: Option<u32>) -> Placed {
    Placed {
        start: Position::millis(start),
        was,
    }
}

/// Everything that the field says about a song with these in place of what it says itself.
fn track(title: &str, artist: &str, rest: &str, length: u32) -> String {
    format!(
        "<Track>\n<Title>{title}</Title>\n<Artist>{artist}</Artist>\n{rest}\n\
         <SongLength>{length}</SongLength>\n</Track>"
    )
}

#[test]
fn the_field_follows_a_change_of_the_starts() {
    let own = "<Rating>4</Rating>\n<Mark>A&amp;B</Mark>";
    let text = HELIUM.replacen("<Rating>0</Rating>", own, 1);
    for kind in &KINDS {
        let mut recording = with_helium(kind, &text);
        assert_eq!(recording.songs().len(), 2, "{}", kind.file);
        // The first one ends earlier, a new one comes after it, and the last one starts a bit later.
        let songs = vec![
            place(0, Some(1)),
            place(30_400, None),
            place(75_600, Some(2)),
        ];
        let mut edits = titled(2, "Low Tide");
        edits.extend(titled(3, "Signal"));
        let data = read(recording.path(), &recording.custom).unwrap();
        let places = match Places::possible(&data, None) {
            [Ok(()), _] => TAGS,
            _ => BESIDE,
        };
        let effects = recording.effects(&songs, &edits, places);
        assert_eq!(effects, Effects::default(), "{}", kind.file);
        let saved = recording.save_songs(songs, edits, places);
        assert_eq!(saved, Ok(None), "{}", kind.file);
        let now = stored(recording.path(), kind.location, kind.helium).unwrap();
        let empty = "<Rating>0</Rating>\n<Mark></Mark>";
        let end = if kind.format == tags::Format::Wav {
            47
        } else {
            44
        };
        let tracks = [
            track("Tidewater", "Nora&#32;Vale", own, 30),
            track("Low&#32;Tide", "", empty, 46),
            track("Signal", "", "<Rating>0</Rating>", end),
        ];
        let expected = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Tracks>\n{}\n</Tracks>",
            tracks.join("\n")
        );
        assert_eq!(now, expected, "{}", kind.file);

        // Both lists are of the same songs, and the exact one comes first.
        let data = read(recording.path(), &recording.custom).unwrap();
        let (length, sheet) = (data.properties.duration(), Beside::read(recording.path()));
        let sheet = sheet.unwrap();
        assert_eq!(sheet.is_some(), places.beside);
        let found = subtracks::check(data.in_file(), sheet.as_ref(), length);
        assert_eq!(found, None, "{}", kind.file);
        let songs = recording.songs();
        let starts = songs.iter().map(|song| song.part.start.as_millis() / 100);
        assert_eq!(starts.collect::<Vec<_>>(), [0, 304, 756], "{}", kind.file);

        // Another title changes nothing but that, and one song takes the field out.
        let mut draft = recording.draft();
        draft.edit(&[], &[(1, Title, "Ebb".into())]).unwrap();
        assert_eq!(recording.save(&draft, places), Ok(None));
        let now = stored(recording.path(), kind.location, kind.helium);
        let expected = expected.replace("Low&#32;Tide", "Ebb");
        assert_eq!(now.as_deref(), Some(&*expected), "{}", kind.file);
        let saved = recording.save_songs(Vec::new(), SongEdits::new(), places);
        assert_eq!(saved, Ok(None), "{}", kind.file);
        assert_eq!(stored(recording.path(), kind.location, kind.helium), None);
        assert_eq!(recording.songs(), []);
    }
}

/// It has whole seconds, the first song at the start and the last one before the end.
#[test]
fn a_list_without_room_for_the_subtracks_stays() {
    for songs in [
        vec![place(2_000, Some(1)), place(60_000, Some(2))],
        vec![place(300, Some(1)), place(45_000, Some(2))],
        vec![place(0, Some(1)), place(119_800, Some(2))],
        vec![
            place(0, Some(1)),
            place(60_000, Some(2)),
            place(60_300, None),
        ],
    ] {
        for places in [TAGS, BESIDE, BOTH] {
            let mut recording = with_helium(&KINDS[0], HELIUM);
            let effects = recording.effects(&songs, &titled(1, "Tide"), places);
            assert!(
                effects.no_room.len() == 1 && effects.removed.is_empty(),
                "{effects:?}"
            );
            let saved = recording.save_songs(songs.clone(), titled(1, "Tide"), places);
            assert_eq!(saved, Ok(None));
            let now = stored(recording.path(), Location::Vorbis, "H2_SUBTRACKS");
            assert_eq!(now.as_deref(), Some(HELIUM));
            assert_eq!(recording.songs().len(), songs.len());
            assert_eq!(recording.songs()[0].own(Title), ["Tide"]);
            assert_eq!(recording.in_tags().is_some(), places.tags);
            assert_eq!(recording.sheet().is_some(), places.beside);
        }
    }
}

#[test]
fn a_new_list_does_with_the_field_what_the_settings_say() {
    for (usage, stays) in [
        (Use::Read, true),
        (Use::Take, false),
        (Use::Remove, false),
        (Use::Ignore, true),
    ] {
        let mut recording = with_helium(&KINDS[0], HELIUM);
        recording.custom = chosen(&[("H2_SUBTRACKS", usage)]);
        let counts = usage.reads();
        assert_eq!(recording.songs().len(), if counts { 2 } else { 0 });
        let was = |number| counts.then_some(number);
        let songs = vec![place(0, was(1)), place(45_000, was(2))];
        let effects = recording.effects(&songs, &titled(2, "Encore"), TAGS);
        assert_eq!(effects.removed.len(), usize::from(!stays), "{usage:?}");
        // Nobody has seen what one says that did not count.
        let lost: &[&str] = match usage {
            Use::Remove => &["0:00 Nora Vale – Tidewater", "1:00 Slow Signal"],
            _ => &[],
        };
        assert_eq!(effects.lost, lost, "{usage:?}");
        assert_eq!(effects.no_room, [] as [Box<str>; 0]);
        let saved = recording.save_songs(songs, titled(2, "Encore"), TAGS);
        assert_eq!(saved, Ok(None), "{usage:?}");
        let now = stored(recording.path(), Location::Vorbis, "H2_SUBTRACKS");
        assert_eq!(now.as_deref(), stays.then_some(HELIUM), "{usage:?}");
        let first = if counts { "0 Tidewater" } else { "0 " };
        assert_eq!(recording.listed(), [first, "45 Encore"], "{usage:?}");

        // The file is one song again unless a list is to stay that counts.
        let saved = recording.save_songs(Vec::new(), SongEdits::new(), TAGS);
        if usage == Use::Read {
            let refused = saved.unwrap_err();
            assert!(refused.contains("do not let a save"), "{refused}");
            assert_eq!(recording.songs().len(), 2);
        } else {
            assert_eq!(saved, Ok(None), "{usage:?}");
            assert_eq!(recording.songs(), []);
            let now = stored(recording.path(), Location::Vorbis, "H2_SUBTRACKS");
            assert_eq!(now.is_some(), usage == Use::Ignore);
        }
    }
}

/// The last second before the end is room enough, and the list is right for the file.
#[test]
fn the_last_song_can_start_just_before_the_end() {
    let mut recording = with_helium(&KINDS[0], HELIUM);
    let songs = vec![place(0, Some(1)), place(119_400, Some(2))];
    let effects = recording.effects(&songs, &SongEdits::new(), TAGS);
    assert_eq!(effects, Effects::default());
    assert_eq!(
        recording.save_songs(songs, SongEdits::new(), TAGS),
        Ok(None)
    );
    let now = stored(recording.path(), Location::Vorbis, "H2_SUBTRACKS").unwrap();
    assert!(
        now.contains(">119</SongLength>") && now.contains(">1</SongLength>"),
        "{now}"
    );
    let data = read(recording.path(), &recording.custom).unwrap();
    let length = data.properties.duration();
    assert_eq!(subtracks::check(data.in_file(), None, length), None);
}

/// A list that has the same subtracks gets new values where it is, also if it could not have been
/// made for them.
#[test]
fn a_list_with_the_same_subtracks_gets_their_values() {
    let sheet = SHEET.replace("INDEX 01 00:00:00", "INDEX 01 00:00:23");
    assert_ne!(sheet, SHEET);
    let dir = KINDS[0].folder(&[("CUESHEET", &sheet), ("H2_SUBTRACKS", HELIUM)]);
    let path = dir.path().join("a.flac");
    let mut recording = Recording::open(dir, path).in_library();
    let first = Placed {
        start: Position::frames(23),
        was: Some(1),
    };
    let songs = vec![first, place(60_000, Some(2))];
    let effects = recording.effects(&songs, &titled(2, "Encore"), TAGS);
    assert_eq!(effects, Effects::default());
    assert_eq!(
        recording.save_songs(songs, titled(2, "Encore"), TAGS),
        Ok(None)
    );
    let now = stored(recording.path(), Location::Vorbis, "H2_SUBTRACKS");
    let expected = HELIUM.replace("Slow&#32;Signal", "Encore");
    assert_eq!(now.as_deref(), Some(&*expected));
}

/// The line in **Edit Subtracks** has what nothing else has before the save, also if the only change is
/// to another song.
#[test]
fn what_goes_with_the_field_is_known_before_the_save() {
    let helium = HELIUM.replacen("<Rating>0<", "<Rating>4<", 1);
    let genre = helium.replacen("<Rating>", "<Genre>Jazz</Genre>\n<Rating>", 2);
    for usage in [Use::Take, Use::Remove] {
        // The second song goes as it is joined with the first one, and the list goes with them.
        let dir = KINDS[0].folder(&[("CUESHEET", SHEET), ("H2_SUBTRACKS", &genre)]);
        let path = dir.path().join("a.flac");
        let mut recording = Recording::open(dir, path).in_library();
        recording.custom = chosen(&[("H2_SUBTRACKS", usage)]);
        let effects = recording.effects(&[place(0, Some(1))], &SongEdits::new(), TAGS);
        assert_eq!(effects.lost, ["1. Genre: Jazz", "1. Rating: 4"]);
        assert!(matches!(effects.removed[..], [Source::Helium(_)]));

        let dir = KINDS[0].folder(&[("CUESHEET", SHEET), ("H2_SUBTRACKS", &helium)]);
        let path = dir.path().join("a.flac");
        let mut recording = Recording::open(dir, path).in_library();
        recording.custom = chosen(&[("H2_SUBTRACKS", usage)]);
        let songs = vec![place(0, Some(1)), place(60_000, Some(2))];
        for places in [TAGS, BOTH] {
            let effects = recording.effects(&songs, &titled(2, "Encore"), places);
            assert_eq!(effects.lost, ["1. Rating: 4"], "{usage:?}");
            assert!(matches!(effects.removed[..], [Source::Helium(_)]));
        }
        let saved = recording.save_songs(songs, titled(2, "Encore"), TAGS);
        assert_eq!(saved, Ok(None));
        let now = stored(recording.path(), Location::Vorbis, "H2_SUBTRACKS");
        assert_eq!(now, None);
    }

    // Without a change in the tags, a list that is only to be removed stays for the next save.
    let dir = KINDS[0].folder(&[("H2_SUBTRACKS", &helium)]);
    let path = dir.path().join("a.flac");
    fs::write(path.with_extension("cue"), SHEET).unwrap();
    let mut recording = Recording::open(dir, path).in_library();
    recording.custom = chosen(&[("H2_SUBTRACKS", Use::Remove)]);
    let songs = vec![place(0, Some(1)), place(60_000, Some(2))];
    let effects = recording.effects(&songs, &titled(2, "Encore"), BESIDE);
    assert_eq!(effects, Effects::default());
    assert_eq!(
        recording.save_songs(songs, titled(2, "Encore"), BESIDE),
        Ok(None)
    );
    let now = stored(recording.path(), Location::Vorbis, "H2_SUBTRACKS");
    assert_eq!(now.as_deref(), Some(&*helium));
}

/// What the library cannot save leaves the file with the list that it had.
#[test]
fn a_new_list_that_is_stopped_leaves_the_field() {
    for places in [TAGS, BOTH] {
        let mut recording = with_helium(&KINDS[0], HELIUM);
        recording.stops = AtomicBool::new(true);
        let songs = vec![place(0, Some(1)), place(45_000, Some(2))];
        let saved = recording.save_songs(songs, SongEdits::new(), places);
        let now = stored(recording.path(), Location::Vorbis, "H2_SUBTRACKS");
        assert_eq!(now.as_deref(), Some(HELIUM));
        assert_eq!(recording.in_tags(), None);
        // The sheet is there first. What is left is for the next save.
        let expected = if places.beside {
            "0 Tidewater, 45 Slow Signal"
        } else {
            "0 Tidewater, 60 Slow Signal"
        };
        assert_eq!(recording.listed().join(", "), expected);
        assert_eq!(saved.is_ok(), places.beside, "{saved:?}");
    }
}

#[test]
fn added_subtrack_fields_can_be_copied_and_follow_new_starts() {
    for text in [super::super::edited_songs::SHEET, HELIUM] {
        for usage in [Use::Read, Use::Update] {
            let key = "TRACK_LIST";
            let dir = KINDS[0].folder(&[(key, text)]);
            let path = dir.path().join("a.flac");
            let mut recording = Recording::open(dir, path).in_library();
            recording.custom = super::super::kinds::added(key, usage);
            assert_eq!(recording.songs().len(), 2);
            let songs = vec![place(0, Some(1)), place(30_000, Some(2))];
            assert_eq!(
                recording.save_songs(songs, titled(1, "Tide"), BESIDE),
                Ok(None)
            );
            assert!(recording.sheet().unwrap().contains("Tide"));
            let now = stored(recording.path(), Location::Vorbis, key).unwrap();
            if usage == Use::Read {
                assert_eq!(now, text);
            } else {
                assert!(!now.contains("Tidewater"), "{now}");
                let start = if text == HELIUM {
                    "<SongLength>30</SongLength>"
                } else {
                    "00:30:00"
                };
                assert!(now.contains(start), "{now}");
            }
        }
    }
}

/// A data track can stand in the way of a new start in only one of the lists.
#[test]
fn an_added_cue_sheet_that_cannot_follow_a_move_is_named() {
    let key = "TRACK_LIST";
    let cue = super::super::edited_songs::SHEET;
    let data = format!("{cue}  TRACK 03 MODE1/2352\r\n    INDEX 01 01:15:00\r\n");
    let dir = KINDS[0].folder(&[("CUESHEET", cue), (key, &data)]);
    let path = dir.path().join("a.flac");
    let mut recording = Recording::open(dir, path).in_library();
    recording.custom = super::super::kinds::added(key, Use::Update);
    let songs = vec![place(0, Some(1)), place(90_000, Some(2))];
    let edits = SongEdits::new();
    let effects = recording.effects(&songs, &edits, TAGS);
    assert_eq!(effects.no_room, [Box::<str>::from(key)]);
    assert_eq!(recording.save_songs(songs, edits, TAGS), Ok(None));
    assert_eq!(stored(recording.path(), Location::Vorbis, key), Some(data));
}
