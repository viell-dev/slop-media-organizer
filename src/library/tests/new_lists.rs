//! Other lists of the songs in recordings, saved in their tags and in the sheets beside them.

use std::path::{Path, PathBuf};

use super::*;
use crate::{
    delete::Away,
    library::{SavedList, save_new_list},
    subtracks::{
        self, Beside, Draft, KeptSong, Listed, NewList, Placed, Places, Position, SongEdits,
    },
    tags::{
        CustomId, CustomTag,
        Field::{Album, Artist, Rating, Title},
        Items, KeptValue, Location, TagKind, Use, read,
    },
};

const SHEET: &str = "REM COMMENT \"ExactAudioCopy v1.6\"\r\nPERFORMER \"Nora Vale\"\r\n\
    FILE \"Harbor Sessions.wav\" WAVE\r\n  \
    TRACK 01 AUDIO\r\n    TITLE \"Tidewater\"\r\n    FLAGS DCP\r\n    INDEX 01 00:00:00\r\n  \
    TRACK 02 AUDIO\r\n    TITLE \"Slow Signal\"\r\n    INDEX 01 01:00:00\r\n";
const TAGS: Places = Places {
    tags: true,
    beside: false,
    helium: false,
};
const BESIDE: Places = Places {
    tags: false,
    beside: true,
    helium: false,
};
const BOTH: Places = Places {
    tags: true,
    beside: true,
    helium: false,
};

/// A recording of two minutes, with what the index knows of it if it is in a library.
struct Recording {
    dir: tempfile::TempDir,
    entry: Entry,
    file: Edited,
    custom: Custom,
}

impl Recording {
    fn new(tags: &[(Field, &str)], sheet: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.flac");
        super::edited_songs::recording(&path, tags);
        if let Some(sheet) = sheet {
            fs::write(path.with_extension("cue"), sheet).unwrap();
        }
        Self::open(dir, path)
    }

    /// A short file in another format.
    fn with(name: &str, bytes: &[u8]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        fs::write(&path, bytes).unwrap();
        Self::open(dir, path)
    }

    fn open(dir: tempfile::TempDir, path: PathBuf) -> Self {
        let custom = Custom::default();
        let data = read(&path, &custom).unwrap();
        let entry = Entry {
            id: FileId(0),
            root: RootId(-1),
            path: path.clone(),
            stamp: None,
            content: Content::Readable(Arc::new((&data).into())),
            kept: Kept::default(),
            presence: Presence::Found,
            within: None,
        };
        let file = Edited {
            file: entry.id,
            path,
            versions: vec![data.version],
        };
        Self {
            dir,
            entry,
            file,
            custom,
        }
    }

    fn in_library(mut self) -> Self {
        let mut store = Store::open(&self.index()).unwrap();
        store.add_root(MY_LIBRARY, self.dir.path()).unwrap();
        run_refresh(&mut store);
        self.entry = store.entries().unwrap().remove(0);
        self.file.file = self.entry.id;
        self
    }

    fn index(&self) -> PathBuf {
        self.dir.path().join("index")
    }

    fn path(&self) -> &Path {
        &self.file.path
    }

    fn songs(&self) -> Vec<Listed> {
        let data = read(self.path(), &self.custom).unwrap();
        let sheet = Beside::read(self.path()).unwrap();
        subtracks::list(&data.tags, sheet.as_ref(), data.properties.duration())
    }

    fn draft(&self) -> Draft {
        let data = read(self.path(), &self.custom).unwrap();
        let songs = self.songs();
        let starts = songs.iter().map(|song| song.part.start.as_millis());
        let starts: Vec<_> = starts
            .map(|start| Position::millis(u64::try_from(start).unwrap()))
            .collect();
        Draft::new(songs, &starts, data.properties.duration())
    }

    /// Save a draft of the songs that the recording has.
    fn save(
        &mut self,
        draft: &Draft,
        places: Places,
    ) -> std::result::Result<Option<String>, String> {
        self.save_songs(draft.placed(), draft.edits(), places)
    }

    fn save_songs(
        &mut self,
        songs: Vec<Placed>,
        edits: SongEdits,
        places: Places,
    ) -> std::result::Result<Option<String>, String> {
        let new = NewList {
            songs,
            edits,
            places,
            away: Away::Rename,
        };
        let known = self.songs();
        let (entry, file) = (self.entry.clone(), self.file.clone());
        let saved = save_new_list(self.index(), &entry, file, (&known, &new), &self.custom)?;
        let SavedList { entry, file, left } = saved;
        // What it returns is what a refresh would find.
        if entry.is_indexed() {
            let mut store = Store::open(&self.index()).unwrap();
            assert_eq!(
                store.kept(&[entry.id]).unwrap(),
                [(entry.id, entry.kept.clone())]
            );
            run_refresh(&mut store);
            assert_eq!(store.entries().unwrap(), std::slice::from_ref(&entry));
        }
        (self.entry, self.file) = (entry, file);
        Ok(left)
    }

    fn sheet(&self) -> Option<String> {
        fs::read_to_string(self.path().with_extension("cue")).ok()
    }

    /// The sheet in the tags.
    fn in_tags(&self) -> Option<String> {
        let data = read(self.path(), &self.custom).unwrap();
        let (_, items) = data.tags.get(Location::Vorbis)?;
        let mut items = items.iter();
        let (_, values) = items.find(|(key, _)| key.eq_ignore_ascii_case("CUESHEET"))?;
        Some(values.concat())
    }

    /// Where the songs start in seconds, and their titles.
    fn listed(&self) -> Vec<String> {
        let songs = self.songs().into_iter();
        let songs = songs.map(|song| {
            let title = song.own(Title).concat();
            format!("{} {title}", song.part.start.as_secs_f32())
        });
        songs.collect()
    }
}

#[test]
fn a_recording_is_divided_into_songs() {
    for (places, beside, in_tags) in [
        (TAGS, false, true),
        (BESIDE, true, false),
        (BOTH, true, true),
    ] {
        let mut recording = Recording::new(&[(Album, "Harbor"), (Artist, "Nora Välé")], None);
        let mut draft = recording.draft();
        draft.split(Position::millis(30_000)).unwrap();
        draft.split(Position::millis(75_500)).unwrap();
        draft.edit(&[], &[(0, Title, "Tidewater".into())]).unwrap();
        draft.edit(&[], &[(2, Title, "Encore".into())]).unwrap();
        assert_eq!(recording.save(&draft, places), Ok(None));
        assert_eq!(
            recording.listed(),
            ["0 Tidewater", "30 ", "75.50667 Encore"]
        );
        let sheet = recording.sheet();
        assert_eq!(sheet.is_some(), beside);
        assert_eq!(recording.in_tags().is_some(), in_tags);
        if let Some(sheet) = sheet {
            // Programs that expect another encoding see what it has by the mark at its start.
            let start = "\u{feff}PERFORMER \"Nora Välé\"\r\nTITLE \"Harbor\"\r\n\
                FILE \"a.flac\" WAVE\r\n  TRACK 01 AUDIO\r\n    TITLE \"Tidewater\"\r\n";
            assert!(sheet.starts_with(start), "{sheet}");
            let in_tags = recording.in_tags();
            assert!(in_tags.is_none_or(|text| text == sheet[3..]));
        }
        assert_eq!(
            fs::read_dir(recording.dir.path()).unwrap().count(),
            1 + usize::from(beside)
        );
    }
}

#[test]
fn a_list_moves_with_everything_in_it() {
    let mut recording = Recording::new(&[], Some(SHEET));
    let draft = recording.draft();
    assert_eq!(recording.save(&draft, TAGS), Ok(None));
    assert_eq!(recording.in_tags().as_deref(), Some(SHEET));
    assert_eq!(recording.sheet(), None);
    let old = recording.dir.path().join("a.cue.bak");
    assert_eq!(fs::read_to_string(old).unwrap(), SHEET);
    assert_eq!(recording.listed(), ["0 Tidewater", "60 Slow Signal"]);

    // Out of the tags, it is the sheet of this file.
    let mut draft = recording.draft();
    draft.set_start(1, Position::millis(61_000)).unwrap();
    assert_eq!(recording.save(&draft, BESIDE), Ok(None));
    assert_eq!(recording.in_tags(), None);
    let expected = SHEET
        .replace("Harbor Sessions.wav", "a.flac")
        .replace("01:00:00", "01:01:00");
    assert_eq!(recording.sheet().as_deref(), Some(&*expected));

    let draft = recording.draft();
    assert_eq!(recording.save(&draft, BOTH), Ok(None));
    assert_eq!(recording.in_tags().as_deref(), Some(&*expected));
    assert_eq!(recording.sheet().as_deref(), Some(&*expected));

    // One song is the recording.
    let mut draft = recording.draft();
    draft.join(1).unwrap();
    assert_eq!(recording.save(&draft, BOTH), Ok(None));
    assert_eq!((recording.in_tags(), recording.sheet()), (None, None));
    assert_eq!(recording.listed(), [""; 0]);
    let old = recording.dir.path().join("a.cue.bak2");
    assert_eq!(fs::read_to_string(old).unwrap(), expected);
}

#[test]
fn the_library_keeps_values_of_the_songs_that_stay() {
    let mut recording = Recording::new(&[], Some(SHEET)).in_library();
    let songs = recording.songs();
    let rating = |rating: &str| {
        let mut kept = Kept::default();
        let value = KeptValue {
            values: vec![rating.to_owned()],
            in_file: Vec::new(),
        };
        kept.apply([(Rating, Some(value))].into());
        kept
    };
    let kept = ["4", "2"].map(rating);
    let kept = songs.iter().zip(kept).map(|(song, kept)| KeptSong {
        part: song.part,
        title: song.own(Title).concat(),
        kept,
    });
    recording.entry.kept.set_songs(kept.collect());
    let mut store = Store::open(&recording.index()).unwrap();
    store
        .keep(&[(recording.entry.id, &recording.entry.kept)])
        .unwrap();
    drop(store);

    let mut draft = recording.draft();
    draft.split(Position::millis(30_000)).unwrap();
    draft.set_start(2, Position::millis(90_000)).unwrap();
    draft.edit(&[], &[(2, Title, "Signal".into())]).unwrap();
    // A sheet has no such mark, so the library has to keep this one.
    draft
        .edit(&[], &[(1, Title, "The \"New\" One".into())])
        .unwrap();
    assert_eq!(recording.save(&draft, TAGS), Ok(None));
    let ratings = |recording: &Recording| {
        let songs = recording.entry.kept.songs().iter();
        let songs = songs.map(|song| {
            let value = |field| song.kept.get(field).map(|value| value.values.concat());
            let start = song.part.start.as_secs();
            format!("{start} {:?} {:?}", value(Rating), value(Title))
        });
        songs.collect::<Vec<_>>()
    };
    assert_eq!(
        ratings(&recording),
        [
            r#"0 Some("4") None"#,
            r#"30 None Some("The \"New\" One")"#,
            r#"90 Some("2") None"#
        ]
    );

    let mut draft = recording.draft();
    draft.join(2).unwrap();
    assert_eq!(recording.save(&draft, BESIDE), Ok(None));
    assert_eq!(
        ratings(&recording),
        [r#"0 Some("4") None"#, r#"30 None Some("The \"New\" One")"#]
    );
    // The sheet can come back from where it was put.
    let mut draft = recording.draft();
    draft.join(1).unwrap();
    assert_eq!(recording.save(&draft, BESIDE), Ok(None));
    assert_eq!(recording.listed(), [""; 0]);
    assert_eq!(ratings(&recording).len(), 2);
}

#[test]
fn a_file_outside_the_library_has_to_take_everything() {
    let mut recording = Recording::new(&[], Some(SHEET));
    let before = fs::read(recording.path()).unwrap();
    let mut draft = recording.draft();
    draft.edit(&[], &[(1, Title, "\"Signal\"".into())]).unwrap();
    let refused = recording.save(&draft, TAGS).unwrap_err();
    assert!(refused.contains("quotation marks"), "{refused}");
    assert_eq!(fs::read(recording.path()).unwrap(), before);
    assert_eq!(recording.sheet().as_deref(), Some(SHEET));
}

/// A FLAC file with this item in its Vorbis comments.
fn with_item(key: &str, value: &str) -> Recording {
    let mut recording = Recording::new(&[], None);
    let path = recording.path().to_owned();
    let mut custom = Custom::default();
    let id = CustomId(1);
    custom.insert(CustomTag::named(id, key));
    let value = Fields::from([(Field::Custom(id), vec![value.to_owned()])]);
    crate::tags::write(&path, &value, &custom).unwrap();
    let data = read(&path, &recording.custom).unwrap();
    let expected = Items::from_iter([(key, value[&Field::Custom(id)][0].as_str())]);
    assert_eq!(
        data.tags.get(Location::Vorbis),
        Some((TagKind::Vorbis, &expected))
    );
    recording.entry.content = Content::Readable(Arc::new((&data).into()));
    recording.file.versions.push(data.version);
    recording
}

#[test]
fn the_list_of_helium_becomes_a_sheet() {
    const HELIUM: &str = "<Tracks><Track><Title>Tidewater</Title><Artist>Ada Fern</Artist>\
        <SongLength>60</SongLength></Track><Track><Title>Slow&#32;Signal</Title><BPM>90</BPM>\
        <SongLength>60</SongLength></Track></Tracks>";
    let mut recording = with_item("H2_SUBTRACKS", HELIUM);
    let draft = recording.draft();
    let refused = recording.save(&draft, TAGS).unwrap_err();
    assert!(refused.contains("BPM"), "{refused}");
    let mut recording = recording.in_library();
    let keeping = Places {
        helium: true,
        ..TAGS
    };
    assert_eq!(recording.save(&draft, keeping), Ok(None));
    assert_eq!(recording.listed(), ["0 Tidewater", "60 Slow Signal"]);
    let [first, second] = &recording.songs()[..] else {
        panic!("there are two");
    };
    assert_eq!(first.own(Artist), ["Ada Fern"]);
    assert_eq!(second.own(Artist), [""; 0]);
    let [kept] = recording.entry.kept.songs() else {
        panic!("only one has more than a sheet can have");
    };
    assert_eq!(kept.kept.get(Field::Bpm).unwrap().values, ["90"]);
    let places = |recording: &Recording| {
        let data = read(recording.path(), &recording.custom).unwrap();
        Places::of(&data, Beside::read(recording.path()).unwrap().as_ref())
    };
    assert_eq!(places(&recording), keeping);
    let draft = recording.draft();
    assert_eq!(recording.save(&draft, BESIDE), Ok(None));
    assert_eq!(places(&recording), BESIDE);
    assert_eq!(recording.entry.kept.songs().len(), 1);
}

#[test]
fn what_another_program_has_changed_is_left_alone() {
    let mut recording = Recording::new(&[], Some(SHEET));
    let known = recording.songs();
    let changed = SHEET.replace("Slow Signal", "Signal");
    fs::write(recording.path().with_extension("cue"), &changed).unwrap();
    let new = NewList {
        songs: Vec::new(),
        edits: subtracks::SongEdits::new(),
        places: TAGS,
        away: Away::Rename,
    };
    let (entry, file) = (recording.entry.clone(), recording.file.clone());
    let refused = save_new_list(
        recording.index(),
        &entry,
        file,
        (&known, &new),
        &recording.custom,
    );
    assert!(refused.unwrap_err().contains("Open this window again"));
    assert_eq!(recording.sheet(), Some(changed));

    // A sheet for several files is not for this one.
    let album = "FILE \"1.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n\
        FILE \"2.wav\" WAVE\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n";
    fs::write(recording.path().with_extension("cue"), album).unwrap();
    let mut draft = recording.draft();
    draft.divide(2).unwrap();
    let refused = recording.save(&draft, BOTH).unwrap_err();
    assert!(refused.contains("not for this file alone"), "{refused}");
    assert_eq!(recording.in_tags(), None);
    assert_eq!(recording.save(&draft, TAGS), Ok(None));
    assert_eq!(recording.listed(), ["0 ", "60 "]);
    assert_eq!(recording.sheet().as_deref(), Some(album));
}

#[test]
fn settings_can_keep_a_save_from_the_tags() {
    let mut recording = Recording::new(&[], Some(SHEET));
    let mut rules = recording.custom.rules().clone();
    let format = tags::Format::Flac;
    rules.choose(format, Location::Vorbis, Use::Read);
    recording.custom.set_rules(rules);
    let data = read(recording.path(), &recording.custom).unwrap();
    let beside = Beside::read(recording.path()).unwrap();
    let [in_tags, in_sheet] = Places::possible(&data, beside.as_ref());
    assert!(in_tags.is_err() && in_sheet.is_ok());
    let draft = recording.draft();
    assert!(recording.save(&draft, TAGS).is_err());
    assert_eq!(recording.sheet().as_deref(), Some(SHEET));
}

/// What a program finds in chapters: where they start in milliseconds, and the titles and artists.
fn chapters(recording: &Recording) -> Vec<String> {
    let data = read(recording.path(), &recording.custom).unwrap();
    let Some((_, songs)) = subtracks::chapters::lists(&data.tags).next() else {
        return Vec::new();
    };
    let songs = songs.songs.iter().map(|song| {
        let value = |field| song.values.get(&field).map(|values| values.concat());
        let start = song.start.time().as_millis();
        format!("{start} {:?} {:?}", value(Title), value(Artist))
    });
    songs.collect()
}

fn fixture(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::read(folder.join(name)).unwrap()
}

/// Two songs, of which the second one starts at this millisecond and was that one.
fn two(start: u64, was: Option<u32>) -> Vec<Placed> {
    let place = |start, was| Placed {
        start: Position::millis(start),
        was,
    };
    vec![place(0, was.is_some().then_some(1)), place(start, was)]
}

#[test]
fn formats_without_a_place_for_a_sheet_get_chapters() {
    for (name, has_artists) in [
        ("a.mp3", true),
        ("a.wav", true),
        ("a.aiff", true),
        ("a.ogg", false),
        ("a.opus", false),
        ("a.spx", false),
        ("a.m4a", false),
    ] {
        let tone = fixture(&name.replace("a.", "tone."));
        let mut recording = Recording::with(name, &tone);
        let texts = |values: &[(Field, &str)]| {
            let values = values.iter();
            values
                .map(|(field, value)| (*field, vec![(*value).to_owned()]))
                .collect()
        };
        let edits = SongEdits::from([
            (1, texts(&[(Title, "Tidewater")])),
            (2, texts(&[(Title, "Encore"), (Artist, "Ada Fern")])),
        ]);
        let refused = recording.save_songs(two(20, None), edits.clone(), TAGS);
        assert_eq!(refused.is_err(), !has_artists, "{name}: {refused:?}");
        if !has_artists {
            assert_eq!(chapters(&recording), [""; 0]);
            recording = recording.in_library();
            let saved = recording.save_songs(two(20, None), edits, TAGS);
            assert_eq!(saved, Ok(None));
            let [kept] = recording.entry.kept.songs() else {
                panic!("one song has an artist");
            };
            assert_eq!(kept.kept.get(Artist).unwrap().values, ["Ada Fern"]);
        }
        let artist = if has_artists {
            "Some(\"Ada Fern\")"
        } else {
            "None"
        };
        let encore = |start: u32| format!("{start} Some(\"Encore\") {artist}");
        let first = "0 Some(\"Tidewater\") None".to_owned();
        assert_eq!(chapters(&recording), [first.clone(), encore(20)]);
        let numbers = recording.songs().into_iter();
        let numbers = numbers.map(|song| song.own(Field::TrackNumber).concat());
        assert_eq!(numbers.collect::<Vec<_>>(), ["1", "2"]);

        // The sheet beside it has everything and is as right as the chapters.
        let nothing = SongEdits::new();
        let saved = recording.save_songs(two(30, Some(2)), nothing.clone(), BOTH);
        assert_eq!(saved, Ok(None));
        assert_eq!(chapters(&recording), [first, encore(30)]);
        let sheet = recording.sheet().unwrap();
        assert!(sheet.contains("PERFORMER \"Ada Fern\""), "{sheet}");
        assert_eq!(recording.entry.kept.songs(), []);

        assert_eq!(recording.save_songs(Vec::new(), nothing, BOTH), Ok(None));
        assert_eq!((chapters(&recording), recording.sheet()), (vec![], None));
    }
}

#[test]
fn chapters_take_what_the_sheet_had_no_place_for() {
    let mut recording = Recording::with("a.mp3", &fixture("tone.mp3"));
    let sheet = "FILE \"a.mp3\" WAVE\nTRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"Two\"\nPERFORMER \"Ada Fern\"\nINDEX 01 00:00:02\n";
    fs::write(recording.path().with_extension("cue"), sheet).unwrap();
    recording = recording.in_library();
    let title = Fields::from([(Title, vec!["\"Two\"".to_owned()])]);
    let saved = recording.save_songs(two(27, Some(2)), [(2, title)].into(), BESIDE);
    assert_eq!(saved, Ok(None));
    assert_eq!(recording.entry.kept.songs().len(), 1);

    let saved = recording.save_songs(two(27, Some(2)), SongEdits::new(), TAGS);
    assert_eq!(saved, Ok(None));
    let expected = [
        "0 Some(\"One\") None",
        "27 Some(\"\\\"Two\\\"\") Some(\"Ada Fern\")",
    ];
    assert_eq!(chapters(&recording), expected);
    assert_eq!(recording.sheet(), None);
    assert_eq!(recording.entry.kept.songs(), []);
}

#[test]
fn a_chapter_track_stays_behind_the_sheet() {
    let mut bytes = include_bytes!("../../tags/tests/chapters.m4b").to_vec();
    let list = bytes.windows(4).position(|part| part == b"chpl").unwrap();
    bytes[list..list + 4].copy_from_slice(b"free");
    let mut recording = Recording::with("a.m4b", &bytes);
    let known = chapters(&recording);
    let data = read(recording.path(), &recording.custom).unwrap();
    assert_eq!(Places::of(&data, None), TAGS);
    let [in_tags, beside] = Places::possible(&data, None);
    assert!(in_tags.unwrap_err().contains("QuickTime") && beside.is_ok());
    let mut draft = recording.draft();
    draft.edit(&[], &[(1, Title, "Encore".into())]).unwrap();
    assert!(recording.save(&draft, TAGS).is_err());
    assert_eq!(recording.save(&draft, BOTH), Ok(None));
    assert_eq!(recording.songs()[1].own(Title), ["Encore"]);
    assert_eq!(chapters(&recording), known);

    let mut draft = recording.draft();
    draft.join(1).unwrap();
    let refused = recording.save(&draft, BOTH).unwrap_err();
    assert!(refused.contains("QuickTime"), "{refused}");
    assert!(recording.sheet().is_some());
}
