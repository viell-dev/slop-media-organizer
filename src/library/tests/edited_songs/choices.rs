//! What **Tag Mapping** says about the lists of subtracks in the tags, in saves of the grid.

use std::{borrow::Cow, iter};

use super::{
    super::kinds::{HELIUM, KINDS, added, chosen, put, stored},
    *,
};

/// The values that the issues name, as text.
fn details(open: &Open) -> Vec<String> {
    let issues = open.records().issues();
    let details = issues.iter().filter_map(|(issue, _)| issue.detail());
    details.map(Cow::into_owned).collect()
}

/// The titles of the subtracks that have a row.
fn titles(open: &Open) -> Vec<String> {
    let rows = open.records().records();
    (1..rows).map(|row| open.value(row, Title)).collect()
}

/// The lists that a save moves.
fn moves(open: &Open) -> Vec<String> {
    let previews = open.records().previews(iter::empty());
    let changes = previews.into_iter().flat_map(|file| file.preview.other);
    let moves = changes.filter_map(|change| match change {
        SaveChange::MoveSubtracks { from, to } => Some(format!("{from} > {to}")),
        _ => None,
    });
    moves.collect()
}

#[test]
fn info_names_both_fields_when_a_wav_list_is_copied() {
    let mix = "TXXX:#Helium2 MixTag";
    for (has_id3, edit) in [
        (false, Some(Album)),
        (false, None),
        (true, Some(Album)),
        (true, Some(Title)),
    ] {
        let dir = KINDS[5].folder(&[("SBTR", HELIUM)]);
        let path = dir.path().join("a.wav");
        if has_id3 {
            let album = Fields::from([(Album, vec!["Bay".to_owned()])]);
            tags::write(&path, &album, &chosen(&[(mix, Use::Ignore)])).unwrap();
        }
        assert_eq!(stored(&path, Location::Id3, mix), None);
        let mut open = Open::from_library(dir, &["a.wav"]);
        if let Some(field) = edit {
            open.edit(u32::from(field == Title), field, "Pier");
        } else {
            add_cover(&mut open, &[0], 1);
        }
        let changes = |open: &Open| {
            open.records().review(open.grid.changes());
            let previews = open.records().previews(iter::empty());
            previews
                .into_iter()
                .flat_map(|file| file.preview.other)
                .collect::<Vec<_>>()
        };
        let copy = SaveChange::CopySubtracks {
            from: (TagKind::Riff, "SBTR"),
            to: (TagKind::Id3v24, mix),
        };
        let shown = changes(&open);
        assert_eq!(shown.contains(&SaveChange::Add(TagKind::Id3v24)), !has_id3);
        assert!(shown.contains(&copy), "{has_id3} {edit:?}: {shown:?}");
        assert_eq!(open.save(), [true]);
        assert_eq!(
            stored(&path, Location::Id3, mix),
            stored(&path, Location::Riff, "SBTR")
        );
        open.edit(0, Album, "Cape");
        assert!(!changes(&open).contains(&copy));
    }
}

/// The files as the library has them after a look at the folder.
fn again(open: Open, files: &[&str], custom: Custom) -> Open {
    let mut open = Open::from_library(open.dir, files);
    open.set_custom(custom);
    open
}

#[test]
fn each_choice_holds_in_each_kind_of_metadata() {
    for kind in KINDS {
        for (key, text) in kind.fields() {
            for usage in [Use::Update, Use::Read, Use::Take, Use::Remove, Use::Ignore] {
                let about = format!("{} {key} {usage:?}", kind.file);
                let mut open = Open::from_library(kind.folder(&[(key, text)]), &[kind.file]);
                let custom = chosen(&[(key, usage)]);
                open.set_custom(custom.clone());
                let expected = if usage.reads() {
                    &["Tidewater", "Slow Signal"][..]
                } else {
                    &[]
                };
                assert_eq!(titles(&open), expected, "{about}");

                open.edit(0, Album, "Pier");
                if usage.reads() {
                    open.edit(1, Title, "Tide");
                }
                open.records().review(open.grid.changes());
                let told = open.issues();
                let (moved, is_sheet) = (moves(&open), text == SHEET);
                let data = read(&open.files[0], &Custom::default()).unwrap();
                let has_place = Places::possible(&data, None)[0].is_ok();
                if usage == Use::Remove {
                    let [told] = &told[..] else {
                        panic!("{about}: {told:?}");
                    };
                    assert!(told.contains("nothing else has them"), "{told}");
                } else {
                    assert_eq!(told, [""; 0], "{about}");
                }
                assert_eq!(moved.len(), usize::from(usage == Use::Take), "{about}");

                assert_eq!(open.save(), [true], "{about}: {:?}", open.issues());
                let path = open.files[0].clone();
                let data = read(&path, &Custom::default()).unwrap();
                assert_eq!(data.fields[&Album], ["Pier"], "{about}");
                let edited = text.replace("Tidewater", "Tide");
                let expected = match usage {
                    Use::Update => Some(&*edited),
                    Use::Read | Use::Ignore => Some(text),
                    _ => None,
                };
                let now = stored(&path, kind.location, key);
                assert_eq!(now.as_deref(), expected, "{about}");
                let sheet = fs::read_to_string(path.with_extension("cue")).ok();
                let goes_beside = usage == Use::Take && (is_sheet || !has_place);
                assert_eq!(sheet.is_some(), goes_beside, "{about}");
                if let Some(sheet) = sheet.filter(|_| is_sheet) {
                    let form = if kind.format == Format::Mp3 {
                        "MP3"
                    } else {
                        "WAVE"
                    };
                    let file = format!("\"{}\" {form}", kind.file);
                    let expected = edited.replace("\"Harbor Sessions.wav\" WAVE", &file);
                    let sheet = sheet.trim_start_matches('\u{feff}');
                    assert_eq!(sheet, expected, "{about}");
                }

                // The library finds the same ones again, with everything that they had.
                let open = again(open, &[kind.file], custom);
                let expected = if usage.reads() {
                    &["Tide", "Slow Signal"][..]
                } else {
                    &[]
                };
                assert_eq!(titles(&open), expected, "{about}");
                if usage.reads() {
                    let expected = if is_sheet { "Ambient" } else { "" };
                    assert_eq!(open.value(2, Genre), expected, "{about}");
                    assert_eq!(open.value(1, Artist), "Nora Vale", "{about}");
                }
                assert_eq!(moves(&open), [""; 0], "{about}");
            }
        }
    }
}

/// Nothing but the edit changes in files that have no list of Helium, and none gets one.
#[test]
fn files_without_a_list_of_helium_are_saved_as_before() {
    for kind in KINDS {
        let Some(key) = kind.sheet else {
            continue;
        };
        let mut open = Open::from_library(kind.folder(&[(key, SHEET)]), &[kind.file]);
        let path = open.files[0].clone();
        let items = || -> Vec<_> {
            let data = read(&path, &Custom::default()).unwrap();
            let items = data.tags.iter().flat_map(|(kind, items)| {
                let items = items.iter().filter(|(_, values)| !values.is_empty());
                let items = items.map(|(key, values)| format!("{kind:?} {key} {values:?}"));
                items.collect::<Vec<_>>()
            });
            items.collect()
        };
        let before = items();
        open.records().review(iter::empty());
        assert_eq!(open.records().others(), [], "{}", kind.file);
        open.edit(1, Title, "Tide");
        open.edit(2, Mood, "Calm");
        open.edit(2, Artist, "Tom Reed");
        assert_eq!(open.save(), [true]);
        let expected = SHEET.replace("Tidewater", "Tide").replace(
            "    REM GENRE",
            "    PERFORMER \"Tom Reed\"\r\n    REM GENRE",
        );
        assert_eq!(stored(&path, kind.location, key), Some(expected));
        let others = |items: Vec<String>| -> Vec<_> {
            let items = items.into_iter();
            items.filter(|item| !item.contains("CUESHEET")).collect()
        };
        assert_eq!(others(items()), others(before), "{}", kind.file);
        assert!(!path.with_extension("cue").exists());
    }
}

/// An unchanged file is part of a save if its list is to go, as with any other field.
#[test]
fn a_save_converts_the_lists_of_several_files() {
    for (beside, goes_to) in [(false, "list in CUESHEET"), (true, "CUE sheet beside it")] {
        let dir = KINDS[0].folder(&[("H2_SUBTRACKS", HELIUM)]);
        let path = |name: &str| dir.path().join(name);
        fs::copy(path("a.flac"), path("b.flac")).unwrap();
        put(&path("b.flac"), Location::Vorbis, "CUESHEET", SHEET);
        recording(&path("c.flac"), &[(Album, "Harbor")]);
        fs::copy(path("a.flac"), path("d.flac")).unwrap();
        // This one is for several files, and not in the way of a list in the tags.
        let several = "FILE \"1.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n\
            FILE \"2.wav\" WAVE\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n";
        fs::write(path("d.cue"), several).unwrap();
        let untouched = fs::read(path("c.flac")).unwrap();
        let files = ["a.flac", "b.flac", "c.flac", "d.flac"];
        let mut open = Open::from_library(dir, &files);
        let custom = chosen(&[("H2_SUBTRACKS", Use::Take)]);
        open.beside = beside;
        open.set_custom(custom.clone());
        open.records().review(iter::empty());
        assert_eq!(open.records().other_count(), 3);
        let moves = moves(&open);
        assert_eq!(moves.len(), 3);
        assert!(moves[0].ends_with(goes_to), "{moves:?}");
        assert_eq!(open.issues(), [""; 0]);
        assert_eq!(open.save(), [true; 3]);

        let field = |name: &str, key| stored(&open.dir.path().join(name), Location::Vorbis, key);
        for name in files {
            assert_eq!(field(name, "H2_SUBTRACKS"), None, "{name}");
        }
        assert_eq!(field("a.flac", "CUESHEET").is_some(), !beside);
        assert_eq!(open.files[0].with_extension("cue").exists(), beside);
        assert_eq!(field("b.flac", "CUESHEET").as_deref(), Some(SHEET));
        assert!(!open.files[1].with_extension("cue").exists());
        assert_eq!(fs::read(&open.files[2]).unwrap(), untouched);
        assert!(field("d.flac", "CUESHEET").is_some());
        let now = fs::read_to_string(open.files[3].with_extension("cue")).unwrap();
        assert_eq!(now, several);

        let open = again(open, &files, custom);
        for file in open.records().files() {
            let songs = open.records().songs_beside(file).len();
            let name = open.records().path(file);
            let expected = if name.ends_with("c.flac") { 0 } else { 2 };
            assert_eq!(songs, expected, "{}", name.display());
        }
        open.records().review(iter::empty());
        assert_eq!(open.records().others(), []);
    }
}

/// What only the list that goes has is for the others, or **Info** names it first.
#[test]
fn a_list_that_goes_leaves_its_values_or_says_what_is_lost() {
    let helium = HELIUM
        .replace("<Artist></Artist>", "<Artist></Artist>\n<BPM>90</BPM>")
        .replace(
            "<Title>Tidewater</Title>",
            "<Title>Tide</Title>\n<Genre>Folk</Genre>",
        )
        .replacen("<Rating>0<", "<Rating>4<", 1);
    let files = ["a.flac"];
    let custom = chosen(&[("H2_SUBTRACKS", Use::Take)]);
    let fields = [("CUESHEET", SHEET), ("H2_SUBTRACKS", &*helium)];
    let mut open = Open::from_library(KINDS[0].folder(&fields), &files);
    open.set_custom(custom.clone());
    assert_eq!(titles(&open), ["Tidewater", "Slow Signal"]);
    open.records().review(iter::empty());
    let expected = "0: The settings remove these values from the Vorbis comment tag, and nothing \
                    else has them";
    assert_eq!(open.issues(), [expected]);
    assert_eq!(
        details(&open),
        ["List in H2_SUBTRACKS: 1. Title: Tide; 1. Rating: 4"]
    );
    assert_eq!(open.save(), [true]);
    let path = open.files[0].clone();
    assert_eq!(stored(&path, Location::Vorbis, "H2_SUBTRACKS"), None);
    let sheet = stored(&path, Location::Vorbis, "CUESHEET").unwrap();
    assert!(sheet.contains("REM GENRE Folk"), "{sheet}");
    let open = again(open, &files, custom.clone());
    let values = [1, 2].map(|row| [Title, Genre, Field::Bpm].map(|field| open.value(row, field)));
    let expected = [["Tidewater", "Folk", ""], ["Slow Signal", "Ambient", "90"]];
    assert_eq!(values, expected);

    // Outside the library, nothing can have the last one. So the list stays, and that is said.
    let mut open = Open::new(KINDS[0].folder(&fields), &files, |rows| rows);
    let before = fs::read(&open.files[0]).unwrap();
    open.set_custom(custom);
    open.records().review(iter::empty());
    assert_eq!(open.records().others(), []);
    let expected =
        "0: These values stay in Vorbis comment because nothing else has a place for them";
    assert_eq!(open.issues(), [expected]);
    assert_eq!(moves(&open), [""; 0]);
    open.edit(0, Album, "Pier");
    assert_eq!(open.save(), [true]);
    let path = open.files[0].clone();
    assert_ne!(fs::read(&path).unwrap(), before);
    assert_eq!(
        stored(&path, Location::Vorbis, "H2_SUBTRACKS"),
        Some(helium)
    );
}

/// Each of several lists that go is compared with what the file has in the end, also with what came
/// from another one of them, and with starts that are not quite the same.
#[test]
fn several_lists_that_go_say_what_each_of_them_loses() {
    let genre = "    REM GENRE Ambient\r\n";
    assert_eq!(SHEET.matches(genre).count(), 1);
    let helium = HELIUM.replace(
        "<Title>Slow&#32;Signal</Title>",
        "<Title>Slow&#32;Signal</Title>\n<Genre>Jazz</Genre>",
    );
    let custom = chosen(&[("CUESHEET", Use::Take), ("H2_SUBTRACKS", Use::Take)]);
    let started = |start: &str| SHEET.replace("01:00:00", start);
    for (beside, sheet, helium, typed, expected) in [
        // The genre of the sheet goes into the one beside the file, which has none.
        (
            SHEET.replace(genre, ""),
            SHEET.to_owned(),
            &*helium,
            None,
            "2. Genre: Jazz",
        ),
        (
            SHEET.replace(genre, ""),
            SHEET.to_owned(),
            &helium,
            Some("Folk"),
            "",
        ),
        // A sheet has steps of 1/75 second, and both starts are in the same second.
        (
            SHEET.to_owned(),
            started("01:00:30"),
            HELIUM,
            None,
            "2. Start: 1:00.400",
        ),
        (
            SHEET.to_owned(),
            started("01:00:01"),
            HELIUM,
            None,
            "2. Start: 1:00.013",
        ),
        (started("01:00:30"), started("01:00:30"), HELIUM, None, ""),
        // Helium cuts a length to whole seconds, which explains less than one.
        (started("01:00:74"), started("01:00:74"), HELIUM, None, ""),
        (started("00:59:40"), started("00:59:40"), HELIUM, None, ""),
        (
            started("01:01:10"),
            started("01:01:10"),
            HELIUM,
            None,
            "2. Start: 1:00.000",
        ),
        (
            started("00:59:10"),
            started("00:59:10"),
            HELIUM,
            None,
            "2. Start: 1:00.000",
        ),
    ] {
        let dir = KINDS[0].folder(&[("CUESHEET", &sheet), ("H2_SUBTRACKS", helium)]);
        fs::write(dir.path().join("a.cue"), &beside).unwrap();
        let mut open = Open::from_library(dir, &["a.flac"]);
        open.set_custom(custom.clone());
        if let Some(genre) = typed {
            open.edit(2, Genre, genre);
        }
        open.records().review(open.grid.changes());
        let told = details(&open).concat();
        let told = told.trim_start_matches("List in H2_SUBTRACKS: ");
        let told = told.trim_start_matches("List in CUESHEET: ");
        assert_eq!(told, expected, "{beside}");
        assert_eq!(open.save(), [true]);
        let path = open.files[0].clone();
        for key in ["CUESHEET", "H2_SUBTRACKS"] {
            assert_eq!(stored(&path, Location::Vorbis, key), None);
        }
        let open = again(open, &["a.flac"], custom.clone());
        assert_eq!(open.value(2, Genre), typed.unwrap_or("Ambient"));
    }

    // One that is only removed has nothing to say either if another one has all of it.
    for (helium, expected) in [
        (HELIUM.to_owned(), ""),
        (
            HELIUM.replacen("<Rating>0<", "<Rating>4<", 1),
            "List in H2_SUBTRACKS: 1. Rating: 4",
        ),
    ] {
        let dir = KINDS[0].folder(&[("CUESHEET", SHEET), ("H2_SUBTRACKS", &helium)]);
        let mut open = Open::from_library(dir, &["a.flac"]);
        open.set_custom(chosen(&[("H2_SUBTRACKS", Use::Remove)]));
        open.records().review(iter::empty());
        assert_eq!(open.records().other_count(), 1);
        assert_eq!(details(&open).concat(), expected);
    }
}

/// A rating in the player and the calculation of `ReplayGain` from the library save without
/// **Info**. So they leave each list for the next save in the editor, which names what is lost.
#[test]
fn a_save_that_nobody_sees_before_leaves_the_lists() {
    let helium = HELIUM.replacen("<Rating>0<", "<Rating>4<", 1);
    let files = ["a.flac"];
    let mut in_id3 = Custom::default();
    let mut rules = in_id3.rules().clone();
    rules.choose_foreign(Use::Take);
    in_id3.set_rules(rules);
    let in_tags = |key, usage| (Location::Vorbis, key, chosen(&[(key, usage)]));
    for (location, key, custom) in [
        in_tags("H2_SUBTRACKS", Use::Take),
        in_tags("H2_SUBTRACKS", Use::Remove),
        in_tags("CUESHEET", Use::Take),
        (Location::Vorbis, "MY_CUE", added("MY_CUE", Use::Take)),
        (
            Location::Vorbis,
            "TRACK_LIST",
            added("TRACK_LIST", Use::Remove),
        ),
        (Location::Id3, "TXXX:#Helium2 MixTag", in_id3),
    ] {
        let is_sheet = matches!(key, "CUESHEET" | "MY_CUE");
        let text = if is_sheet { SHEET } else { &helium };
        let dir = KINDS[0].folder(&[]);
        let path = dir.path().join("a.flac");
        if location == Location::Id3 {
            let value = [b"\0#Helium2 MixTag\0", text.as_bytes()].concat();
            let size = u32::try_from(value.len()).unwrap();
            let all = size + 10;
            let all = [all >> 21, all >> 14, all >> 7, all]
                .map(|part| u8::try_from(part & 0x7f).unwrap());
            let frame = [b"TXXX", &size.to_be_bytes()[..], &[0, 0], &value].concat();
            let sound = fs::read(&path).unwrap();
            fs::write(&path, [b"ID3\x03\0\0", &all[..], &frame, &sound].concat()).unwrap();
        } else {
            put(&path, location, key, text);
        }
        let mut open = Open::from_library(dir, &files);
        open.set_custom(custom.clone());
        let index = open.dir.path().join("index");
        let mut file = Store::open(&index).unwrap().entries().unwrap().remove(0);
        let mut edited = Edited {
            file: file.id,
            path: path.clone(),
            versions: vec![Version::at(&path).unwrap()],
        };
        let counts = titles(&open).len() == 2;
        let mut rate = |song: Option<usize>, rating: &str| {
            let songs = file.songs(&custom);
            let edits = Fields::from([(Rating, vec![rating.to_owned()])]);
            let entry = song.map_or(&file, |song| &songs[song]);
            let saved = save_in_file(index.clone(), entry, edited.clone(), &edits, &custom);
            (file, edited) = saved.unwrap();
            assert_eq!(stored(&path, location, key).as_deref(), Some(text), "{key}");
            assert!(!path.with_extension("cue").exists());
        };
        rate(None, "2");
        if counts {
            rate(Some(1), "3");
        }
        let data = read(&path, &Custom::default()).unwrap();
        assert_eq!(data.fields[&Rating], ["2"], "{key}");

        let mut open = again(open, &files, custom.leaving_lists());
        open.edit(0, Field::ReplayGainTrackGain, "-3.00 dB");
        if is_sheet {
            open.edit(2, Field::ReplayGainTrackGain, "-6.00 dB");
        }
        assert_eq!(open.save(), [true], "{key}");
        let now = stored(&path, location, key).unwrap();
        assert_eq!(now.contains("-6.00 dB"), is_sheet, "{now}");
        assert!(is_sheet || now == text, "{now}");

        // The next save in the editor does what was chosen, and says what goes.
        let mut open = again(open, &files, custom);
        open.records().review(iter::empty());
        assert_eq!(open.records().other_count(), 1, "{key}");
        assert_eq!(details(&open).concat().contains("1. Rating: 4"), !is_sheet);
        assert_eq!(open.save(), [true]);
        assert_eq!(stored(&path, location, key), None, "{key}");
        if counts {
            assert_eq!(titles(&open), ["Tidewater", "Slow Signal"]);
            assert_eq!(open.value(2, Rating), "3", "{key}");
        }
        if is_sheet {
            assert_eq!(open.value(2, Field::ReplayGainTrackGain), "-6.00 dB");
        }
    }
}

/// A field can have several texts, of which only the first one counts.
#[test]
fn all_lists_in_a_field_go_with_it() {
    let other = SHEET
        .replace("Tidewater", "Harbor")
        .replace("Slow Signal", "Pier");
    for (usage, expected) in [
        (
            Use::Take,
            &["0:00 Nora Vale – Harbor", "1:00 Nora Vale – Pier"][..],
        ),
        (
            Use::Remove,
            &["0:00 Nora Vale – Tidewater", "0:00 Nora Vale – Harbor"],
        ),
    ] {
        let mut open = Open::from_library(with_sheets_in_tags(&[SHEET, &other]), &["a.flac"]);
        open.set_custom(chosen(&[("CUESHEET", usage)]));
        open.records().review(iter::empty());
        let told = details(&open);
        let [told] = &told[..] else {
            panic!("{usage:?}: {told:?}");
        };
        for song in expected {
            assert!(told.contains(song), "{usage:?}: {told}");
        }
        let has_first = told.contains("Tidewater");
        assert_eq!(has_first, usage == Use::Remove);
        assert_eq!(open.save(), [true]);
        assert_eq!(sheets_in_tags(&open.files[0]), [""; 0]);
    }
}

/// The file is not done then, and the next save in the same editor does the rest.
#[test]
fn a_move_that_ends_halfway_goes_on_with_the_next_save() {
    let custom = chosen(&[("CUESHEET", Use::Take)]);
    let start = || {
        let mut open = Open::from_library(KINDS[0].folder(&[("CUESHEET", SHEET)]), &["a.flac"]);
        open.set_custom(custom.clone());
        open
    };
    // The song that is edited, and whether the file and its songs have rows.
    for (song, file, songs) in [
        (Some(1), true, true),
        (None, true, true),
        (None, true, false),
        (Some(0), false, true),
    ] {
        let about = format!("{song:?} {file} {songs}");
        let mut open = start();
        open.fill(vec![Some(Kept::default())], |rows| Opened {
            file,
            songs: if songs { rows.songs } else { Vec::new() },
            ..rows
        });
        if let Some(row) = song {
            open.edit(row, Title, "Tide");
        }
        let path = open.files[0].clone();
        let title = if song.is_some() { "Tide" } else { "Tidewater" };
        let before = fs::read(&path).unwrap();
        assert_eq!(open.save_stopped(), [true; 0], "{about}");
        assert!(!path.with_extension("cue").exists(), "{about}");
        for _ in 0..2 {
            assert_eq!(open.save_halfway(), [false], "{about}");
            assert_eq!(fs::read(&path).unwrap(), before, "{about}");
            let sheet = open.sheet();
            assert!(sheet.contains(&format!("TITLE \"{title}\"")), "{about}");
            let issues = open.issues().concat();
            let expected = "subtracks are saved, but the tags of the file could not be changed";
            assert!(issues.contains(expected), "{about}: {issues}");
            assert_eq!(open.grid.changes().count(), 0, "{about}");
            assert_eq!(open.records().other_count(), 1, "{about}");
        }
        assert_eq!(open.save(), [true], "{about}");
        let list = stored(&path, Location::Vorbis, "CUESHEET");
        assert_eq!(list, None, "{about}");
        assert_eq!(open.issues(), [""; 0], "{about}");
        assert_eq!(open.save(), [true; 0], "{about}");
    }

    // Most of what can go wrong does so before the sheet is written.
    for is_there in [false, true] {
        let mut open = start();
        let path = open.files[0].clone();
        if is_there {
            fs::write(path.with_extension("cue"), SHEET).unwrap();
            open.fill(vec![Some(Kept::default())], |rows| rows);
        }
        let writable = fs::metadata(&path).unwrap().permissions();
        crate::testing::set_read_only(&path).unwrap();
        // Root can write to it anyway.
        if fs::File::options().write(true).open(&path).is_ok() {
            continue;
        }
        for _ in 0..3 {
            assert_eq!(open.save(), [false], "{is_there}");
            assert_eq!(open.issues().len(), 1, "{is_there}");
            assert_eq!(path.with_extension("cue").exists(), is_there);
        }
        fs::set_permissions(&path, writable).unwrap();
        assert_eq!(open.save(), [true], "{is_there}");
        assert_eq!(open.save(), [true; 0], "{is_there}");
    }
}

/// With only songs open, the rest of their file is none of what the user has asked for.
#[test]
fn a_file_is_left_alone_without_the_edit_of_its_song_that_failed() {
    let mut open = Open::from_library(KINDS[0].folder(&[("CUESHEET", SHEET)]), &["a.flac"]);
    open.set_custom(chosen(&[("CUESHEET", Use::Take)]));
    open.fill(vec![Some(Kept::default())], |rows| Opened {
        file: false,
        ..rows
    });
    open.edit(0, Title, "Tide");
    // The new sheet cannot have its name.
    let sheet = open.files[0].with_extension("cue");
    fs::create_dir(&sheet).unwrap();
    assert_eq!([open.save(), open.save()], [[false]; 2]);
    fs::remove_dir(sheet).unwrap();
    assert_eq!(open.grid.undo(), 1);
    assert_eq!(open.save(), [true; 0]);
    assert_eq!(open.issues(), [""; 0]);
}

/// The drive can be away during a save. The user can go on without a file that has edits, which then
/// stays as it is.
#[test]
fn an_unavailable_file_is_still_to_be_saved_unless_its_edits_are_discarded() {
    for is_edited in [false, true] {
        let mut open = Open::from_library(KINDS[0].folder(&[("CUESHEET", SHEET)]), &["a.flac"]);
        open.set_custom(chosen(&[("CUESHEET", Use::Take)]));
        if is_edited {
            open.edit(1, Title, "Tide");
        }
        let path = open.files[0].clone();
        let away = path.with_extension("away");
        fs::rename(&path, &away).unwrap();
        assert_eq!([open.save(), open.save()], [[false]; 2], "{is_edited}");
        if is_edited {
            let cells: Vec<_> = open.grid.changes().map(|(cell, _)| cell).collect();
            open.grid.discard_edits(cells);
            assert_eq!(open.save(), [true; 0]);
            continue;
        }
        fs::rename(&away, &path).unwrap();
        assert_eq!(open.save(), [true]);
        assert_eq!(stored(&path, Location::Vorbis, "CUESHEET"), None);
        assert_eq!(open.issues(), [""; 0]);
        assert_eq!(open.save(), [true; 0]);
    }
}

/// The sheet has no place for a tempo, so only the library changes before the tags do, or nothing if the
/// list has none.
#[test]
fn a_move_into_the_library_goes_on_with_the_next_save_too() {
    let end = "</SongLength>\n</Track>\n</Tracks>";
    let tempo = HELIUM.replace(end, &format!("</SongLength>\n<BPM>90</BPM>{}", &end[13..]));
    assert!(tempo.contains("<BPM>"));
    let custom = chosen(&[("H2_SUBTRACKS", Use::Take)]);
    let start = |helium: &str| {
        let dir = KINDS[0].folder(&[("H2_SUBTRACKS", helium)]);
        fs::write(dir.path().join("a.cue"), SHEET).unwrap();
        let mut open = Open::from_library(dir, &["a.flac"]);
        open.set_custom(custom.clone());
        open
    };
    for (helium, bpm) in [(&*tempo, "90"), (HELIUM, "")] {
        let mut open = start(helium);
        let path = open.files[0].clone();
        assert_eq!(open.save_stopped(), [true; 0]);
        assert_eq!(open.issues(), [""; 0]);
        assert_eq!(open.save_halfway(), [false]);
        let issues = open.issues().concat();
        assert!(issues.contains("The subtracks are saved"), "{issues}");
        assert_eq!(open.sheet(), SHEET);
        let list = || stored(&path, Location::Vorbis, "H2_SUBTRACKS");
        assert_eq!(list().as_deref(), Some(helium));
        assert_eq!(open.value(2, Field::Bpm), bpm);
        assert_eq!(open.records().other_count(), 1);

        assert_eq!(open.save(), [true]);
        assert_eq!(list(), None);
        assert_eq!(
            (open.value(2, Field::Bpm), open.sheet()),
            (bpm.into(), SHEET.to_owned())
        );
        assert_eq!(open.issues(), [""; 0]);
        assert_eq!(open.save(), [true; 0]);
    }
}

/// The next save only gives the edit to the lists that were to have it, as they were by then.
#[test]
fn a_list_of_other_songs_stays_after_a_save_that_ends_halfway() {
    let other = HELIUM.replace("Tidewater", "Unrelated");
    for changes in [false, true] {
        let dir = KINDS[0].folder(&[("CUESHEET", SHEET), ("H2_SUBTRACKS", &other)]);
        let path = dir.path().join("a.flac");
        fs::write(path.with_extension("cue"), SHEET).unwrap();
        let mut open = Open::from_library(dir, &["a.flac"]);
        open.set_custom(chosen(&[
            ("CUESHEET", Use::Update),
            ("H2_SUBTRACKS", Use::Update),
        ]));
        open.edit(1, Title, "Tide");
        assert_eq!(open.save_halfway(), [false]);
        let edited = SHEET.replace("Tidewater", "Tide");
        let in_tags = |key| stored(&path, Location::Vorbis, key).unwrap();
        assert_eq!(
            (open.sheet(), in_tags("CUESHEET")),
            (edited.clone(), SHEET.to_owned())
        );
        if changes {
            let theirs = SHEET.replace("Tidewater", "Theirs");
            put_sheets(&path, &[&theirs]);
            assert_eq!(open.save(), [false]);
            assert_eq!(open.save(), [true; 0]);
            assert_eq!(in_tags("CUESHEET"), theirs);
        } else {
            assert_eq!(open.save(), [true]);
            assert_eq!(in_tags("CUESHEET"), edited);
        }
        assert_eq!(open.sheet(), edited);
        assert_eq!(in_tags("H2_SUBTRACKS"), other);
        assert_eq!(open.save(), [true; 0]);
    }
}

/// What comes from the list that moves is new for the other ones too.
#[test]
fn every_list_gets_what_a_move_brings_after_a_save_that_ends_halfway() {
    let other = HELIUM.replacen("</Title>", "</Title>\n<Genre>Folk</Genre>", 1);
    for failures in 0..3 {
        let dir = KINDS[0].folder(&[("CUESHEET", SHEET), ("H2_SUBTRACKS", &other)]);
        let path = dir.path().join("a.flac");
        fs::write(path.with_extension("cue"), SHEET).unwrap();
        let mut open = Open::from_library(dir, &["a.flac"]);
        open.set_custom(chosen(&[
            ("CUESHEET", Use::Update),
            ("H2_SUBTRACKS", Use::Take),
        ]));
        let in_tags = |key| stored(&path, Location::Vorbis, key);
        for _ in 0..failures {
            assert_eq!(open.save_halfway(), [false]);
            assert!(open.sheet().contains("GENRE Folk"));
            assert_eq!(in_tags("CUESHEET").as_deref(), Some(SHEET));
            assert_eq!(in_tags("H2_SUBTRACKS").as_deref(), Some(&*other));
        }
        assert_eq!(open.save(), [true], "{failures}");
        assert!(open.sheet().contains("GENRE Folk"));
        assert_eq!(in_tags("CUESHEET"), Some(open.sheet()), "{failures}");
        assert_eq!(in_tags("H2_SUBTRACKS"), None);
    }
}

/// Also the fields that the user added have the same after the next save as if none had failed.
#[test]
fn added_lists_get_what_a_save_that_ends_halfway_leaves() {
    for moved in [None, Some("MY_XML")] {
        let mut custom = added("MY_CUE", Use::Update);
        let mut fields = vec![("MY_CUE", SHEET)];
        if let Some(key) = moved {
            fields.push((key, HELIUM));
            let xml = NativeKey::new(Location::Vorbis, key).with(Use::Take);
            let keys = iter::once(&xml).chain(custom.keys(Field::Subtracks));
            let keys = keys.cloned().collect();
            custom.choose(Field::Subtracks, Some(keys));
        }
        let saved = [0, 1, 2].map(|failures| {
            let dir = KINDS[0].folder(&fields);
            let path = dir.path().join("a.flac");
            if moved.is_none() {
                fs::write(path.with_extension("cue"), SHEET).unwrap();
            }
            let mut open = Open::from_library(dir, &["a.flac"]);
            open.beside = true;
            open.set_custom(custom.clone());
            let in_tags = |key| stored(&path, Location::Vorbis, key);
            open.edit(1, Title, "Tide");
            for _ in 0..failures {
                assert_eq!(open.save_halfway(), [false], "{moved:?}");
                assert!(open.sheet().contains("Tide\""), "{moved:?}");
                assert_eq!(in_tags("MY_CUE").as_deref(), Some(SHEET), "{moved:?}");
            }
            assert_eq!(open.save(), [true], "{moved:?}");
            assert_eq!(moved.and_then(in_tags), None);
            assert_eq!(open.issues(), [""; 0], "{moved:?}");
            assert_eq!(open.save(), [true; 0], "{moved:?}");
            [open.sheet(), in_tags("MY_CUE").unwrap()]
        });
        assert!(saved[0][1].contains("Tide\""), "{}", saved[0][1]);
        assert_eq!(saved[1], saved[0], "{moved:?}");
        assert_eq!(saved[2], saved[0], "{moved:?}");
    }
}

/// The sheet comes first and the tags after it, so that one of them has the list at any time.
#[test]
fn a_move_that_ends_halfway_leaves_both_lists() {
    let files = ["a.flac"];
    let custom = chosen(&[("CUESHEET", Use::Take)]);
    let mut open = Open::from_library(KINDS[0].folder(&[("CUESHEET", SHEET)]), &files);
    open.set_custom(custom.clone());
    let path = open.files[0].clone();
    let before = fs::read(&path).unwrap();
    open.edit(1, Title, "Tide");
    assert_eq!(open.save_halfway(), [false]);
    assert_eq!(fs::read(&path).unwrap(), before);
    let moved = SHEET
        .replace("Harbor Sessions.wav", "a.flac")
        .replace("Tidewater", "Tide");
    assert!(open.sheet().ends_with(&moved), "{}", open.sheet());

    // The library has the one that comes first, and the next save takes out the other one.
    let mut open = again(open, &files, custom.clone());
    assert_eq!(titles(&open), ["Tide", "Slow Signal"]);
    open.records().review(iter::empty());
    assert_eq!(open.records().other_count(), 1);
    assert_eq!(details(&open), ["List in CUESHEET: 1. Title: Tidewater"]);
    assert_eq!(open.save(), [true]);
    assert_eq!(stored(&path, Location::Vorbis, "CUESHEET"), None);
    assert!(open.sheet().ends_with(&moved));

    // Nothing is written if the other program was faster, be it with the file or with a sheet.
    for is_sheet in [false, true] {
        let mut open = Open::from_library(KINDS[0].folder(&[("CUESHEET", SHEET)]), &files);
        open.set_custom(custom.clone());
        open.records().review(iter::empty());
        let path = open.files[0].clone();
        let sheet = path.with_extension("cue");
        if is_sheet {
            fs::write(&sheet, "REM mine").unwrap();
        } else {
            let album = Fields::from([(Album, vec!["Pier".to_owned()])]);
            crate::tags::write(&path, &album, &Custom::default()).unwrap();
        }
        let before = fs::read(&path).unwrap();
        assert_eq!(open.save(), [false]);
        assert_eq!(fs::read(&path).unwrap(), before);
        let now = fs::read_to_string(&sheet).ok();
        assert_eq!(now.as_deref(), is_sheet.then_some("REM mine"));
    }
}

/// A tag of the user has its field for itself, also if that lists subtracks.
#[test]
fn a_tag_of_the_user_keeps_its_field() {
    let files = ["a.flac"];
    let id = CustomId(7);
    let tag = Field::Custom(id);
    for usage in Use::ALL {
        let mut open = Open::from_library(KINDS[0].folder(&[("CUESHEET", SHEET)]), &files);
        let mut custom = Custom::default();
        custom.insert(CustomTag::named(id, "Sheet"));
        let key = NativeKey::new(Location::Vorbis, "CUESHEET").with(usage);
        custom.choose(tag, Some(vec![key]));
        // An older version of the app had no other tag for it.
        let custom = custom.checked(&custom).unwrap();
        assert!(
            !custom
                .keys(Field::Subtracks)
                .any(|key| key.name == "CUESHEET" && key.location == Location::Vorbis)
        );
        open.set_custom(custom.clone());
        let path = open.files[0].clone();
        let expected = if usage.reads() { SHEET } else { "" };
        assert_eq!(open.value(0, tag), expected, "{usage:?}");
        assert_eq!(
            titles(&open).len(),
            if usage.reads() { 2 } else { 0 },
            "{usage:?}"
        );

        // What it has is a text, which goes nowhere else than with any other field.
        open.edit(0, Album, "Pier");
        open.records().review(open.grid.changes());
        assert_eq!(moves(&open), [""; 0]);
        let told = open.issues();
        assert_eq!(
            told.len(),
            usize::from(usage.removes()),
            "{usage:?}: {told:?}"
        );
        assert_eq!(open.save(), [true]);
        let now = stored(&path, Location::Vorbis, "CUESHEET");
        let stays = !usage.removes();
        assert_eq!(now.as_deref(), stays.then_some(SHEET), "{usage:?}");
        assert!(!path.with_extension("cue").exists());
        if usage == Use::Write {
            open.edit(0, tag, "Mine");
            assert_eq!(open.save(), [true]);
            let now = stored(&path, Location::Vorbis, "CUESHEET");
            assert_eq!(now.as_deref(), Some("Mine"));
        }
    }
}

#[test]
fn lists_of_subtracks_are_no_unmapped_fields() {
    for kind in KINDS {
        let fields: Vec<_> = kind.fields().collect();
        let other = match kind.location {
            Location::Id3 => "TXXX:SHELF",
            Location::Mp4 => "----:com.apple.iTunes:SHELF",
            Location::Riff => "SHLF",
            _ => "SHELF",
        };
        let all = [(other, "B4")].into_iter().chain(fields.clone());
        let dir = kind.folder(&all.collect::<Vec<_>>());
        let mut open = Open::from_library(dir, &[kind.file]);
        let mut custom = Custom::default();
        let mut rules = custom.rules().clone();
        rules.remove_unmapped = true;
        custom.set_rules(rules);
        open.set_custom(custom);
        open.records().review(iter::empty());
        let details = details(&open);
        assert!(
            !details.iter().any(|detail| detail.contains("Tidewater")),
            "{details:?}"
        );
        assert_eq!(open.save(), [true], "{}", kind.file);
        let path = &open.files[0];
        assert_eq!(stored(path, kind.location, other), None, "{}", kind.file);
        for (key, text) in fields {
            let now = stored(path, kind.location, key);
            assert_eq!(now.as_deref(), Some(text), "{} {key}", kind.file);
        }
    }
}

#[test]
fn info_names_the_other_lists_updated_when_an_xml_list_moves() {
    let field = Field::Subtracks;
    let mut custom = added("MY_XML", Use::Take);
    let mut keys: Vec<_> = custom.keys(field).cloned().collect();
    keys.push(NativeKey::new(Location::Vorbis, "MY_CUE").with(Use::Update));
    custom.choose(field, Some(keys));
    for edit in [None, Some("Tide")] {
        let dir = KINDS[0].folder(&[("MY_XML", HELIUM), ("MY_CUE", SHEET)]);
        let mut open = Open::from_library(dir, &["a.flac"]);
        open.set_custom(custom.checked(&Custom::default()).unwrap());
        if let Some(title) = edit {
            open.edit(1, Title, title);
        }
        open.records().review(open.grid.changes());
        assert_eq!(moves(&open), ["list in MY_XML > list in CUESHEET"]);
        assert_eq!(other_lists(&open), ["list in MY_CUE"]);
        assert_eq!(open.save(), [true]);
        let path = &open.files[0];
        assert_eq!(stored(path, Location::Vorbis, "MY_XML"), None);
        // Even without an edit, the artist of the first song comes along.
        assert!(item(path, "MY_CUE").contains("    PERFORMER \"Nora Vale\""));
        let title = format!("TITLE \"{}\"", edit.unwrap_or("Tidewater"));
        for key in ["MY_CUE", "CUESHEET"] {
            assert!(item(path, key).contains(&title), "{key}");
        }
    }
}

const ALBUM: &str = "FILE \"a.flac\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n\
    FILE \"b.flac\" WAVE\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n";

#[test]
fn an_album_sheet_in_each_song_gives_no_library_issues() {
    let dir = KINDS[0].folder(&[("CUESHEET", ALBUM)]);
    fs::copy(dir.path().join("a.flac"), dir.path().join("b.flac")).unwrap();
    let mut store = Store::open_in_memory().unwrap();
    store.add_root(MY_LIBRARY, dir.path()).unwrap();
    run_refresh(&mut store);
    let files = store.entries().unwrap();
    assert_eq!(files.len(), 2);
    let mut songs = Songs::default();
    for file in files {
        let info = file.content.info().unwrap();
        let (_, items) = info.tags.get(Location::Vorbis).unwrap();
        assert_eq!(items.get("CUESHEET"), [ALBUM]);
        songs.learn(&file);
        assert_eq!(songs.mismatch(file.id), None, "{:?}", file.path);
        assert_eq!(file.songs(&Custom::default()), [] as [Entry; 0]);
    }

    // Read and remove still has to say that this sheet stays.
    let mut open = Open::from_library(dir, &["a.flac"]);
    open.set_custom(chosen(&[("CUESHEET", Use::Take)]));
    open.edit(0, Album, "Pier");
    open.records().review(open.grid.changes());
    assert_eq!(moves(&open), [""; 0]);
    assert!(details(&open).concat().contains("CUESHEET"));
    assert_eq!(open.save(), [true]);
    let kept = stored(&open.files[0], Location::Vorbis, "CUESHEET");
    assert_eq!(kept.as_deref(), Some(ALBUM));
}

#[test]
fn an_unreadable_field_does_not_hide_conflicting_lists_or_late_starts() {
    use crate::tags::{InFile, Items};

    let custom = added("TRACK_LIST", Use::Read);
    let other = HELIUM.replace("Tidewater", "Pier");
    let items = Items::from_iter([
        ("CUESHEET", SHEET),
        ("H2_SUBTRACKS", &other),
        ("TRACK_LIST", "Unknown"),
    ]);
    let tags = Tags::from_iter([(TagKind::Vorbis, items)]);
    let file = InFile {
        custom: &custom,
        ..InFile::plain(&tags)
    };
    for (seconds, problem) in [(120, "lists other subtracks"), (30, "after the end")] {
        let length = std::time::Duration::from_secs(seconds);
        let issue = subtracks::check(file, None, length).unwrap();
        assert!(issue.reason.contains(problem), "{issue:?}");
        assert!(issue.reason.contains("TRACK_LIST"), "{issue:?}");
        if seconds == 120 {
            assert!(issue.detail.unwrap().contains("Pier"));
        }
    }
}

#[test]
fn only_damaged_or_unknown_lists_give_library_issues() {
    use crate::tags::{InFile, Items};

    let one = "TRACK 01 AUDIO\nINDEX 01 00:00:00\n";
    let xml = "<Tracks><Track><Title>Pier</Title><SongLength>60</SongLength></Track></Tracks>";
    for (field, text, warns) in [
        ("CUESHEET", ALBUM, false),
        ("CUESHEET", one, false),
        ("H2_SUBTRACKS", xml, false),
        ("CUESHEET", "   ", false),
        ("H2_SUBTRACKS", "", false),
        ("CUESHEET", "A different format", true),
        ("H2_SUBTRACKS", "A different format", true),
        ("CUESHEET", "TRACK 01 AUDIO\n", true),
        (
            "CUESHEET",
            "TRACK 01 AUDIO\nTRACK 02 AUDIO\nINDEX 01 00:00:00",
            true,
        ),
        (
            "H2_SUBTRACKS",
            "<Track><SongLength>bad</SongLength></Track>",
            true,
        ),
    ] {
        for (key, custom) in [
            (field, Custom::default()),
            ("TRACK_LIST", added("TRACK_LIST", Use::Read)),
        ] {
            let about = format!("{key}: {text:?}");
            let items = Items::from_iter([(key, text)]);
            let tags = Tags::from_iter([(TagKind::Vorbis, items)]);
            let file = InFile {
                custom: &custom,
                ..InFile::plain(&tags)
            };
            let length = std::time::Duration::from_mins(2);
            assert!(
                subtracks::find(file, None, length).next().is_none(),
                "{about}"
            );
            let issue = subtracks::check(file, None, length);
            assert_eq!(issue.is_some(), warns, "{about}: {issue:?}");
            if let Some(issue) = issue {
                assert!(issue.reason.contains(key), "{about}: {issue:?}");
            }
        }
    }
}

#[test]
fn added_subtrack_fields_follow_the_format_of_each_file() {
    for usage in [Use::Read, Use::Update, Use::Take, Use::Ignore, Use::Remove] {
        let custom = added("TRACK_LIST", usage);
        for text in [SHEET, HELIUM, "An unknown format"] {
            let about = format!("{usage:?} {text}");
            let key = "TRACK_LIST";
            let mut open = Open::from_library(KINDS[0].folder(&[(key, text)]), &["a.flac"]);
            open.set_custom(custom.clone());
            let known = text != "An unknown format";
            let reads = usage.reads() && known;
            assert_eq!(titles(&open).len(), if reads { 2 } else { 0 }, "{about}");
            let path = open.files[0].clone();
            let data = read(&path, &custom).unwrap();
            let issue = crate::subtracks::check(data.in_file(), None, data.properties.duration());
            assert_eq!(issue.is_some(), usage.reads() && !known, "{about}");
            if let Some(issue) = issue {
                assert!(issue.reason.contains(key), "{issue:?}");
            }
            open.edit(0, Album, "Pier");
            if reads {
                open.edit(1, Title, "Tide");
            }
            open.records().review(open.grid.changes());
            let moved = moves(&open);
            assert_eq!(
                moved.len(),
                usize::from(known && usage == Use::Take),
                "{about}"
            );
            assert!(moved.iter().all(|change| change.contains(key)));
            let warned = usage == Use::Remove || usage == Use::Take && !known;
            assert_eq!(
                !open.issues().is_empty(),
                warned,
                "{about}: {:?}",
                open.issues()
            );
            if warned {
                assert!(details(&open).concat().contains(key), "{about}");
            }
            assert_eq!(open.save(), [true], "{about}: {:?}", open.issues());
            let edited = text.replace("Tidewater", "Tide");
            let expected = match usage {
                Use::Update if known => Some(&*edited),
                Use::Take if known => None,
                Use::Remove => None,
                _ => Some(text),
            };
            assert_eq!(
                stored(&path, Location::Vorbis, key).as_deref(),
                expected,
                "{about}"
            );
            assert_eq!(
                path.with_extension("cue").exists(),
                usage == Use::Take && text == SHEET
            );
            let open = again(open, &["a.flac"], custom.clone());
            if reads {
                assert_eq!(titles(&open), ["Tide", "Slow Signal"], "{about}");
            }
        }
    }
}
