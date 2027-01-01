//! Other lists of the songs in recordings, saved in their tags and in the sheets beside them.

use std::path::{Path, PathBuf};

use super::*;
use crate::{
    delete::Away,
    folder::Effects,
    library::{SavedList, Saver, save_new_list},
    subtracks::{
        self, Beside, Draft, KeptSong, Known, Listed, NewList, Placed, Places, Position, SongEdits,
        Source,
    },
    tags::{
        CustomId, CustomTag,
        Field::{Album, Artist, Rating, Title},
        Items, KeptValue, Location, TagKind, Use, read,
    },
    testing::lose_copies,
};

mod helium;
mod xml_lists;

const SHEET: &str = "REM COMMENT \"ExactAudioCopy v1.6\"\r\nPERFORMER \"Nora Vale\"\r\n\
    FILE \"Harbor Sessions.wav\" WAVE\r\n  \
    TRACK 01 AUDIO\r\n    TITLE \"Tidewater\"\r\n    FLAGS DCP\r\n    INDEX 01 00:00:00\r\n  \
    TRACK 02 AUDIO\r\n    TITLE \"Slow Signal\"\r\n    INDEX 01 01:00:00\r\n";
const TAGS: Places = Places {
    tags: true,
    beside: false,
};
const BESIDE: Places = Places {
    tags: false,
    beside: true,
};
const BOTH: Places = Places {
    tags: true,
    beside: true,
};

/// A recording of two minutes, with what the index knows of it if it is in a library.
struct Recording {
    dir: tempfile::TempDir,
    entry: Entry,
    file: Edited,
    custom: Custom,
    /// What it had once the last save was only half done.
    again: Option<Known>,
    /// Whether the user stops a save as soon as they can.
    stops: AtomicBool,
    /// What happens once the copy of the file is ready.
    once_ready: Option<fn(&Path)>,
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
            again: None,
            stops: AtomicBool::new(false),
            once_ready: None,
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

    fn known(&self) -> Known {
        let data = read(self.path(), &self.custom).unwrap();
        Known::new(&data, Beside::read(self.path()).unwrap().as_ref())
    }

    fn songs(&self) -> Vec<Listed> {
        self.known().songs
    }

    fn draft(&self) -> Draft {
        let data = read(self.path(), &self.custom).unwrap();
        let songs = self.songs();
        let starts = songs.iter().map(|song| song.part.start.as_millis());
        let starts: Vec<_> = starts
            .map(|start| Position::millis(u64::try_from(start).unwrap()))
            .collect();
        let kept = self.entry.kept.songs();
        Draft::new(songs, &starts, data.properties.duration(), kept)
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
        self.save_as(&new, &self.known())
    }

    /// What a save of these songs does to the other lists in the tags.
    fn effects(&self, songs: &[Placed], edits: &SongEdits, places: Places) -> Effects {
        let new = NewList {
            songs: songs.to_vec(),
            edits: edits.clone(),
            places,
            away: Away::Rename,
        };
        let data = read(self.path(), &self.custom).unwrap();
        let sheet = Beside::read(self.path()).unwrap();
        let name = self.path().file_name().unwrap();
        let kept = self.entry.is_indexed().then_some(&self.entry.kept);
        let lists = (&*self.songs(), &new);
        Effects::of((name, &data, sheet.as_ref()), lists, kept)
    }

    /// Save a list for what was known of the recording.
    fn save_as(
        &mut self,
        new: &NewList,
        known: &Known,
    ) -> std::result::Result<Option<String>, String> {
        let (entry, file) = (self.entry.clone(), self.file.clone());
        let (mut writer, lists) = (Saver::new(self.index()), (known, new));
        writer.once_ready = self.once_ready;
        let saved = save_new_list(writer, &entry, file, lists, &self.custom, &self.stops)?;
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
        let (reason, known) = left.map(|left| (left.reason, left.known)).unzip();
        self.again = known.flatten();
        Ok(reason)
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
    assert_eq!(draft.text(1, Title), "The \"New\" One");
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

/// Put this tag into a file, whatever its format is.
fn put_tag(path: &Path, key: &str, value: &str) {
    let mut custom = Custom::default();
    let id = CustomId(1);
    custom.insert(CustomTag::named(id, key));
    let value = Fields::from([(Field::Custom(id), vec![value.to_owned()])]);
    crate::tags::write(path, &value, &custom).unwrap();
}

/// A FLAC file with this item in its Vorbis comments.
fn with_item(key: &str, value: &str) -> Recording {
    let mut recording = Recording::new(&[], None);
    let path = recording.path().to_owned();
    put_tag(&path, key, value);
    let data = read(&path, &recording.custom).unwrap();
    let expected = Items::from_iter([(key, value)]);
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
    let mut custom = recording.custom.clone();
    let mut rules = custom.rules().clone();
    rules.choose(tags::Format::Flac, Location::Vorbis, Use::Read);
    custom.set_rules(rules);
    let data = read(recording.path(), &custom).unwrap();
    let [_, beside] = Places::possible(&data, None);
    assert!(beside.is_ok());
    let mut recording = recording.in_library();
    assert_eq!(recording.save(&draft, TAGS), Ok(None));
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
    assert_eq!(places(&recording), TAGS);
    let draft = recording.draft();
    assert_eq!(recording.save(&draft, BESIDE), Ok(None));
    assert_eq!(places(&recording), BESIDE);
    assert_eq!(recording.entry.kept.songs().len(), 1);
}

#[test]
fn what_another_program_has_changed_is_left_alone() {
    let mut recording = Recording::new(&[], Some(SHEET));
    let known = recording.known();
    let changed = SHEET.replace("Slow Signal", "Signal");
    fs::write(recording.path().with_extension("cue"), &changed).unwrap();
    let new = |songs, places| NewList {
        songs,
        edits: SongEdits::new(),
        places,
        away: Away::Rename,
    };
    let refused = recording.save_as(&new(Vec::new(), TAGS), &known);
    assert!(refused.unwrap_err().contains("Open this window again"));
    assert_eq!(recording.sheet(), Some(changed));

    // The list that does not count is as much worth.
    let mut in_tags = with_item("CUESHEET", SHEET);
    let known = in_tags.known();
    let other = SHEET.replace("DCP", "PRE");
    fs::write(in_tags.path().with_extension("cue"), &other).unwrap();
    assert_eq!(in_tags.songs(), known.songs);
    for places in [TAGS, BOTH] {
        let refused = in_tags.save_as(&new(two(61_000, Some(2)), places), &known);
        assert!(refused.unwrap_err().contains("Open this window again"));
    }
    assert_eq!(in_tags.sheet(), Some(other));
    assert_eq!(in_tags.in_tags().as_deref(), Some(SHEET));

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
fn a_sheet_that_cannot_be_read_is_not_taken_for_none() {
    let mut recording = Recording::new(&[], Some(SHEET));
    let (draft, known) = (recording.draft(), recording.known());
    let sheet = recording.path().with_extension("cue");
    let lock = Locked::new(&sheet);
    // Root can read it anyway.
    if lock.holds() {
        for places in [TAGS, BOTH] {
            let new = NewList {
                songs: draft.placed(),
                edits: draft.edits(),
                places,
                away: Away::Rename,
            };
            let refused = recording.save_as(&new, &known).unwrap_err();
            let reason = "The CUE sheet beside it could not be read: permission denied";
            assert_eq!(refused, reason);
        }
        assert_eq!(recording.in_tags(), None);
    }
    drop(lock);
    assert_eq!(recording.sheet().as_deref(), Some(SHEET));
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

    // A list in there stays, and the one beside the file comes before it.
    let mut in_tags = with_item("CUESHEET", SHEET);
    in_tags.custom = recording.custom.clone();
    let mut draft = in_tags.draft();
    draft.edit(&[], &[(1, Title, "Encore".into())]).unwrap();
    assert_eq!(in_tags.save(&draft, BOTH), Ok(None));
    assert_eq!(in_tags.listed(), ["0 Tidewater", "60 Encore"]);
    assert_eq!(in_tags.in_tags().as_deref(), Some(SHEET));
    let mut draft = in_tags.draft();
    draft.join(1).unwrap();
    assert!(in_tags.save(&draft, BOTH).is_err());
    assert!(in_tags.sheet().is_some());
}

#[test]
fn a_sheet_in_the_tags_that_cannot_be_used_stays() {
    let album = "FILE \"1.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n\
        FILE \"2.wav\" WAVE\nTRACK 02 AUDIO\nINDEX 01 00:00:00\n";
    let mut recording = with_item("CUESHEET", album);
    let mut draft = recording.draft();
    draft.divide(2).unwrap();
    let refused = recording.save(&draft, TAGS).unwrap_err();
    assert!(refused.contains("does not divide this file"), "{refused}");
    assert_eq!(recording.save(&draft, BESIDE), Ok(None));
    assert_eq!(recording.listed(), ["0 ", "60 "]);
    assert_eq!(recording.in_tags().as_deref(), Some(album));
}

/// The ratings and titles of the songs for which the library has values.
fn kept(recording: &Recording) -> Vec<String> {
    let songs = recording.entry.kept.songs().iter();
    let songs = songs.map(|song| {
        let values = song.kept.iter().map(|(_, value)| value.values.concat());
        format!("{}: {}", song.title, values.collect::<Vec<_>>().join(", "))
    });
    songs.collect()
}

#[test]
fn a_list_that_is_only_half_saved_counts_for_the_library() {
    let sheet = "FILE a.wav WAVE\nTRACK 01 AUDIO\nTITLE One\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE Intro\nINDEX 01 00:30:00\n\
        TRACK 03 AUDIO\nTITLE Intro\nINDEX 01 01:00:00\n";
    let mut recording = Recording::new(&[], Some(sheet)).in_library();
    let edits = SongEdits::from([(2, Fields::from([(Rating, vec!["4".to_owned()])]))]);
    let all = recording.draft().placed();
    assert_eq!(recording.save_songs(all, edits, BESIDE), Ok(None));
    assert_eq!(kept(&recording), ["Intro: 4"]);

    // The song before it goes on through the one with a rating, and the other one is called the same.
    let mut draft = recording.draft();
    draft.join(1).unwrap();
    recording.once_ready = Some(lose_copies);
    let left = recording.save(&draft, BOTH).unwrap();
    assert!(left.unwrap().contains("tags could not be changed"));
    assert_eq!(recording.listed(), ["0 One", "60 Intro"]);
    assert_eq!(kept(&recording), [""; 0]);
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

/// Two songs that stay where a sheet has them, of which the second one starts at the second step.
fn in_sheet() -> Vec<Placed> {
    let frames = |frames, was| Placed {
        start: Position::frames(frames),
        was: Some(was),
    };
    vec![frames(0, 1), frames(2, 2)]
}

#[test]
fn chapters_stay_where_the_sheet_beside_them_is_as_before() {
    let mut recording = Recording::with("a.mp3", &fixture("tone.mp3"));
    let texts = |fields: &[(Field, &str)]| {
        let fields = fields.iter();
        fields
            .map(|(field, text)| (*field, vec![(*text).to_owned()]))
            .collect::<Fields>()
    };
    let edits = SongEdits::from([
        (1, texts(&[(Title, "One")])),
        (2, texts(&[(Title, "Two"), (Artist, "Ada Fern")])),
    ]);
    // This is not a whole number of the steps in a sheet, which does not say either who plays.
    assert_eq!(recording.save_songs(two(29, None), edits, TAGS), Ok(None));
    let sheet = "FILE \"a.mp3\" MP3\nTRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:00:02\n";
    fs::write(recording.path().with_extension("cue"), sheet).unwrap();
    recording = recording.in_library();
    let known = recording.songs();
    assert_eq!(known[1].part.start, Position::frames(2).time());

    // Another title moves nothing, and neither does another song.
    let title = SongEdits::from([(1, texts(&[(Title, "First")]))]);
    assert_eq!(recording.save_songs(in_sheet(), title, BOTH), Ok(None));
    let encore = "Some(\"Two\") Some(\"Ada Fern\")";
    assert_eq!(
        chapters(&recording),
        ["0 Some(\"First\") None".to_owned(), format!("29 {encore}")]
    );
    let new = Placed {
        start: Position::millis(50),
        was: None,
    };
    let more = in_sheet().into_iter().chain([new]).collect();
    assert_eq!(recording.save_songs(more, SongEdits::new(), BOTH), Ok(None));
    assert_eq!(
        chapters(&recording),
        [
            "0 Some(\"First\") None".to_owned(),
            format!("29 {encore}"),
            "50 None None".to_owned(),
        ]
    );
}

#[test]
fn songs_keep_what_a_sheet_says_about_all_of_them() {
    let sheet = "REM GENRE Folk\nREM DISCID 860B640B\nPERFORMER \"Nora Vale\"\nTITLE \"Harbor\"\n\
        FILE \"a.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"Two\"\nPERFORMER \"Ada Fern\"\nINDEX 01 00:00:02\n";
    for (name, kept_too) in [
        ("tone.mp3", "Nora Vale"),
        ("tone.opus", "Folk, Harbor, Nora Vale, Nora Vale"),
    ] {
        let mut recording = Recording::with(name, &fixture(name));
        fs::write(recording.path().with_extension("cue"), sheet).unwrap();
        recording = recording.in_library();
        let all = || two(27, Some(2));
        let saved = recording.save_songs(all(), SongEdits::new(), TAGS);
        assert_eq!((saved, recording.sheet()), (Ok(None), None));
        let songs = recording.songs();
        let shown = |song: usize, field| {
            let kept = recording.entry.kept.songs().iter();
            let mut kept = kept.filter(|kept| kept.part == songs[song].part);
            let kept = kept.next().and_then(|kept| kept.kept.get(field));
            kept.map_or_else(
                || songs[song].own(field).concat(),
                |kept| kept.values.concat(),
            )
        };
        for (song, artist) in [(0, "Nora Vale"), (1, "Ada Fern")] {
            assert_eq!(shown(song, Artist), artist, "{name}");
            assert_eq!(shown(song, Album), "Harbor", "{name}");
            assert_eq!(shown(song, Field::Genre), "Folk", "{name}");
            assert_eq!(shown(song, Field::DiscId), "", "{name}");
        }
        let mut first: Vec<_> = recording.entry.kept.songs()[0].kept.iter().collect();
        first.sort_by_key(|(_, value)| value.values.concat());
        let first = first.iter().map(|(_, value)| value.values.concat());
        assert_eq!(first.collect::<Vec<_>>().join(", "), kept_too);
    }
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

/// Give a recording songs that start at these milliseconds and are called like this.
fn give_chapters(recording: &mut Recording, songs: &[(u64, &str)]) {
    let place = |&(start, _): &_| Placed {
        start: Position::millis(start),
        was: None,
    };
    let title = |&(_, title): &(_, &str)| Fields::from([(Title, vec![title.to_owned()])]);
    let edits = (1..).zip(songs.iter().map(title)).collect();
    let songs = songs.iter().map(place).collect();
    assert_eq!(recording.save_songs(songs, edits, TAGS), Ok(None));
}

fn titled(number: u32, title: &str) -> SongEdits {
    [(number, Fields::from([(Title, vec![title.to_owned()])]))].into()
}

#[test]
fn a_second_sheet_keeps_what_only_that_one_has() {
    let own = SHEET
        .replace("FLAGS DCP", "FLAGS PRE\r\n    ISRC SEAAA2600001")
        .replace("Slow Signal", "Signal")
        .replace(
            "    INDEX 01 01",
            "    INDEX 00 00:58:00\r\n    INDEX 01 01",
        );
    let mut recording = with_item("CUESHEET", &own);
    fs::write(recording.path().with_extension("cue"), SHEET).unwrap();
    let mut draft = recording.draft();
    draft.edit(&[], &[(0, Title, "Tide".into())]).unwrap();
    assert_eq!(recording.save(&draft, BOTH), Ok(None));
    // Both say the same about what the app knows.
    let expected = |text: &str| {
        let text = text.replace("Tidewater", "Tide");
        text.replace("\"Signal\"", "\"Slow Signal\"")
    };
    assert_eq!(recording.sheet(), Some(expected(SHEET)));
    assert_eq!(recording.in_tags(), Some(expected(&own)));

    let mut draft = recording.draft();
    draft.join(1).unwrap();
    draft.split(Position::millis(90_000)).unwrap();
    assert_eq!(recording.save(&draft, BOTH), Ok(None));
    let in_tags = recording.in_tags().unwrap();
    assert!(
        in_tags.contains("FLAGS PRE\r\n    ISRC SEAAA2600001"),
        "{in_tags}"
    );
    assert!(in_tags.ends_with("  TRACK 02 AUDIO\r\n    INDEX 01 01:30:00\r\n"));
    assert!(!recording.sheet().unwrap().contains("ISRC"));

    // Without any of the songs, there is nothing that belongs to these.
    let other = SHEET.replace("01:00:00", "01:10:00");
    fs::write(recording.path().with_extension("cue"), &other).unwrap();
    let draft = recording.draft();
    assert_eq!(recording.save(&draft, BOTH), Ok(None));
    assert_eq!(recording.sheet().as_ref(), Some(&other));
    assert_eq!(recording.in_tags(), Some(other));
}

/// A song is the same by its title or place, as another one can be where it goes.
#[test]
fn a_second_sheet_keeps_nothing_of_other_songs() {
    let code = |number| format!("FLAGS DCP\r\n    ISRC SEAAA260000{number}");
    let own = SHEET
        .replace("FLAGS DCP", &code(1))
        .replace("Slow Signal\"", &format!("Encore\"\r\n    {}", code(2)))
        .replace("01:00:00", "01:10:00");
    let mut recording = with_item("CUESHEET", &own);
    fs::write(recording.path().with_extension("cue"), SHEET).unwrap();
    let saved = recording.save_songs(two(70_000, Some(2)), SongEdits::new(), BOTH);
    assert_eq!(saved, Ok(None));
    let expected = SHEET
        .replace("FLAGS DCP", &code(1))
        .replace("01:00:00", "01:10:00");
    assert_eq!(recording.in_tags(), Some(expected));
}

#[test]
fn songs_at_the_same_places_are_the_same_whatever_they_are_called() {
    let sheet = |[first, second]: [&str; 2], start| {
        SHEET
            .replace("FLAGS DCP", "FLAGS DCP\r\n    ISRC SEAAA2600001")
            .replace("Tidewater", first)
            .replace(
                "Slow Signal\"",
                &format!("{second}\"\r\n    ISRC SEAAA2600002"),
            )
            .replace("01:00:00", start)
    };
    let mut recording = with_item("CUESHEET", &sheet(["Intro", "Tidewater"], "01:00:00"));
    fs::write(recording.path().with_extension("cue"), SHEET).unwrap();
    let saved = recording.save_songs(two(61_000, Some(2)), SongEdits::new(), BOTH);
    assert_eq!(saved, Ok(None));
    let expected = sheet(["Tidewater", "Slow Signal"], "01:01:00");
    assert_eq!(recording.in_tags().as_ref(), Some(&expected));

    // What the user takes away is gone in both.
    let untitled = SongEdits::from([(1, Fields::from([(Title, Vec::new())]))]);
    let saved = recording.save_songs(two(61_000, Some(2)), untitled, BOTH);
    assert_eq!(saved, Ok(None));
    let without = |text: &str| text.replace("    TITLE \"Tidewater\"\r\n", "");
    assert_eq!(recording.in_tags(), Some(without(&expected)));
    let expected = without(&SHEET.replace("01:00:00", "01:01:00"));
    assert_eq!(recording.sheet(), Some(expected));
}

#[test]
fn a_new_song_in_a_second_sheet_has_all_lines_of_the_first() {
    let own = SHEET
        .replace("FLAGS DCP", "FLAGS DCP\r\n    ISRC SEAAA2600001")
        .replace("Slow Signal", "Old Name")
        .replace("01:00:00", "01:10:00");
    let gap = "Signal\"\r\n    FLAGS PRE\r\n    INDEX 00 00:58:00";
    let seen = SHEET.replace("Signal\"", gap);
    let mut recording = with_item("CUESHEET", &own);
    fs::write(recording.path().with_extension("cue"), &seen).unwrap();
    let saved = recording.save_songs(two(60_000, Some(2)), SongEdits::new(), TAGS);
    assert_eq!(saved, Ok(None));
    let expected = seen.replace("FLAGS DCP", "FLAGS DCP\r\n    ISRC SEAAA2600001");
    assert_eq!(recording.in_tags(), Some(expected));
}

/// Outside the library, nothing else could keep it.
#[test]
fn a_sheet_that_comes_first_gets_what_the_user_has_seen() {
    let own = SHEET
        .replace("Nora Vale", "Someone Else")
        .replace(
            "FLAGS DCP",
            "ISRC SEAAA2600001\r\n    PERFORMER \"Ada Fern\"",
        )
        .replace(
            "\"Slow Signal\"",
            "\"Slow Signal\"\r\n    PERFORMER \"Nora Vale\"",
        );
    let seen = SHEET.replace("FILE", "REM GENRE Folk\r\nFILE");
    let mut recording = with_item("CUESHEET", &own);
    fs::write(recording.path().with_extension("cue"), &seen).unwrap();
    assert_eq!(
        recording.save_songs(two(60_000, Some(2)), SongEdits::new(), TAGS),
        Ok(None)
    );
    let expected = own
        .replace("Someone Else\"", "Nora Vale\"\r\nREM GENRE Folk")
        .replace("PERFORMER \"Ada Fern\"", "FLAGS DCP")
        .replace("Signal\"\r\n    PERFORMER \"Nora Vale\"", "Signal\"");
    assert_eq!(recording.in_tags(), Some(expected));
}

#[test]
fn chapters_keep_their_own_artists_behind_a_sheet() {
    let sheet = "PERFORMER \"Nora Vale\"\nFILE \"a.mp3\" MP3\nTRACK 01 AUDIO\nTITLE \"One\"\n\
        INDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:00:02\n";
    for (places, in_tags, artist) in [
        (BOTH, false, "Ada Fern"),
        (TAGS, false, "Nora Vale"),
        (TAGS, true, "Ada Fern"),
    ] {
        let mut recording = Recording::with("a.mp3", &fixture("tone.mp3"));
        give_chapters(&mut recording, &[(0, "One"), (29, "Two")]);
        let artists = [(2, Fields::from([(Artist, vec!["Ada Fern".to_owned()])]))];
        let saved = recording.save_songs(two(29, Some(2)), artists.into(), TAGS);
        assert_eq!(saved, Ok(None));
        if in_tags {
            put_tag(recording.path(), "CUESHEET", sheet);
            recording = Recording::open(recording.dir, recording.file.path);
        } else {
            fs::write(recording.path().with_extension("cue"), sheet).unwrap();
        }
        recording = recording.in_library();

        // The sheet says that all songs are by someone else. That is what the user sees, so the
        // chapters have it once they are the only list.
        let saved = recording.save_songs(in_sheet(), titled(1, "First"), places);
        assert_eq!(saved, Ok(None));
        let expected = [
            "0 Some(\"First\") Some(\"Nora Vale\")".to_owned(),
            format!("29 Some(\"Two\") Some(\"{artist}\")"),
        ];
        assert_eq!(chapters(&recording), expected);
    }
}

#[test]
fn chapters_start_where_the_sheet_has_them() {
    // The names tell which songs these are, however far they are from each other.
    let mut recording = Recording::with("a.mp3", &fixture("tone.mp3"));
    give_chapters(&mut recording, &[(0, "One"), (50, "Two")]);
    let sheet = "FILE \"a.mp3\" MP3\nTRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
        TRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:00:02\n";
    fs::write(recording.path().with_extension("cue"), sheet).unwrap();
    let saved = recording.save_songs(in_sheet(), titled(1, "First"), BOTH);
    assert_eq!(saved, Ok(None));
    let starts = chapters(&recording);
    assert_eq!(starts, ["0 Some(\"First\") None", "27 Some(\"Two\") None"]);
}

#[test]
fn chapters_after_the_end_of_the_recording_stay() {
    for (name, start) in [
        ("a.mp3", &b"ch3\0\0\0\0\x32"[..]),
        ("a.m4a", &500_000_u64.to_be_bytes()),
    ] {
        let mut recording = Recording::with(name, &fixture(&name.replace("a.", "tone.")));
        give_chapters(&mut recording, &[(0, "One"), (20, "Two"), (50, "Late")]);
        // The third one starts 65.536 seconds later, or 6.5536 in the other format.
        let mut bytes = fs::read(recording.path()).unwrap();
        let place = bytes.windows(start.len()).position(|bytes| bytes == start);
        let place = place.unwrap() + start.len() - if name == "a.mp3" { 3 } else { 4 };
        bytes[place] = if name == "a.mp3" { 1 } else { 4 };
        fs::write(recording.path(), bytes).unwrap();
        let mut recording = Recording::open(recording.dir, recording.file.path);
        let late = chapters(&recording).pop().unwrap();
        assert!(late.len() > "50 Some(\"Late\") None".len(), "{late}");
        assert_eq!(recording.songs().len(), 2, "{name}");

        let second = |start| two(start, Some(2));
        assert_eq!(
            recording.save_songs(second(20), titled(1, "First"), TAGS),
            Ok(None)
        );
        let [first, two] = ["0 Some(\"First\") None", "20 Some(\"Two\") None"].map(str::to_owned);
        assert_eq!(chapters(&recording), [first.clone(), two, late.clone()]);
        assert_eq!(
            recording.save_songs(second(30), SongEdits::new(), TAGS),
            Ok(None)
        );
        let two = "30 Some(\"Two\") None".to_owned();
        assert_eq!(chapters(&recording), [first, two, late], "{name}");
        assert_eq!(
            recording.save_songs(Vec::new(), SongEdits::new(), TAGS),
            Ok(None)
        );
        assert_eq!(chapters(&recording), [""; 0]);
    }
}

#[test]
fn a_save_that_is_only_half_done_can_be_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    // The other name of the sheet would be too long for the drive.
    let path = dir.path().join("a".repeat(250) + ".flac");
    super::edited_songs::recording(&path, &[]);
    let own = SHEET.replace("FLAGS DCP", "FLAGS PRE\r\n    ISRC SEAAA2600001");
    put_tag(&path, "CUESHEET", &own);
    fs::write(path.with_extension("cue"), SHEET).unwrap();
    let mut recording = Recording::open(dir, path).in_library();
    let known = recording.songs();
    let rated = SongEdits::from([(2, Fields::from([(Rating, vec!["4".to_owned()])]))]);
    let songs = two(61_000, Some(2));
    let left = recording.save_songs(songs.clone(), rated.clone(), TAGS);
    let left = left.unwrap().unwrap();
    assert!(
        left.starts_with("The tags have the new subtracks, but the CUE sheet"),
        "{left}"
    );
    assert_eq!(kept(&recording), [""; 0]);
    let again = recording.again.take().unwrap();
    assert_eq!((&again.songs, again.places), (&known, BOTH));

    // The user can change more before the second try.
    let new = NewList {
        songs: two(62_000, Some(2)),
        edits: rated,
        places: BOTH,
        away: Away::Rename,
    };
    assert_eq!(recording.save_as(&new, &again), Ok(None));
    assert_eq!(recording.listed(), ["0 Tidewater", "62 Slow Signal"]);
    assert_eq!(kept(&recording), ["Slow Signal: 4"]);
    let own = own.replace("01:00:00", "01:02:00");
    assert_eq!(recording.in_tags(), Some(own));

    let left = recording.save_songs(Vec::new(), SongEdits::new(), TAGS);
    let left = left.unwrap().unwrap();
    assert!(
        left.starts_with("The tags have no subtracks any more, but"),
        "{left}"
    );
}

#[test]
fn a_save_can_be_stopped_while_the_file_is_copied() {
    let mut recording = Recording::new(&[], Some(SHEET));
    recording.stops = AtomicBool::new(true);
    let before = fs::read(recording.path()).unwrap();
    let songs = two(61_000, Some(2));
    for places in [TAGS, BOTH] {
        let refused = recording.save_songs(songs.clone(), SongEdits::new(), places);
        assert_eq!(refused.unwrap_err(), "The save was stopped");
        assert_eq!(recording.sheet().as_deref(), Some(SHEET));
    }
    // The sheet that counts is there before the copy takes the place of the file.
    recording.stops = AtomicBool::new(false);
    recording.once_ready = Some(lose_copies);
    let left = recording.save_songs(songs, SongEdits::new(), BOTH);
    let left = left.unwrap().unwrap();
    let expected =
        "The CUE sheet beside the file has the new subtracks, but its tags could not be changed";
    assert!(left.starts_with(expected), "{left}");
    assert_eq!(recording.listed(), ["0 Tidewater", "61 Slow Signal"]);
    assert_eq!(fs::read(recording.path()).unwrap(), before);
}
