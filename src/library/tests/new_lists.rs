//! Other lists of the songs in recordings, saved in their tags and in the sheets beside them.

use std::path::{Path, PathBuf};

use super::*;
use crate::{
    delete::Away,
    library::{SavedList, save_new_list},
    subtracks::{self, Beside, Draft, KeptSong, Listed, NewList, Places, Position},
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
        let songs = self.songs();
        let starts = songs.iter().map(|song| song.part.start.as_millis());
        let starts: Vec<_> = starts
            .map(|start| Position::millis(u64::try_from(start).unwrap()))
            .collect();
        Draft::new(songs, &starts, Duration::from_mins(2))
    }

    /// Save a draft of the songs that the recording has.
    fn save(
        &mut self,
        draft: &Draft,
        places: Places,
    ) -> std::result::Result<Option<String>, String> {
        let new = NewList {
            songs: draft.placed(),
            edits: draft.edits(),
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
