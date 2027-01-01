//! Conversions of made-up sounds. Those that need FFmpeg do nothing where there is none.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

use tempfile::TempDir;

mod disc;
mod recipes;
mod songs;

use super::*;
use crate::{
    library::{Content, Entry, FileId, Info, Presence, RootId, Stamp},
    rename::Song,
    subtracks::{self, Beside, KeptSong},
    tags::{
        self, Custom, CustomId, CustomTag, Field, Fields, Kept, KeptValue, Location, NativeKey,
        Rules, Use,
        pictures::{Digest, Edit, Kind, List, Picture},
        save::Change,
    },
    testing::{slashes, symlink},
};

/// Files in a library folder, and others outside of it.
struct Scene {
    dir: TempDir,
    songs: Vec<Song>,
    custom: Custom,
}

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("Music")).unwrap();
        Self {
            dir,
            songs: Vec::new(),
            custom: Custom::default(),
        }
    }

    fn at(&self, path: &str) -> PathBuf {
        path.split('/')
            .fold(self.dir.path().to_owned(), |all, part| all.join(part))
    }

    /// Add a file that is not selected.
    fn copy(&self, path: &str, from: &Path) -> PathBuf {
        let path = self.at(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(from, &path).unwrap();
        path
    }

    fn select(&mut self, path: &str) {
        let path = self.at(path);
        let music = self.at("Music");
        let in_library = path.starts_with(&music);
        let base = if in_library {
            music
        } else {
            path.parent().unwrap().to_owned()
        };
        let content = match tags::summary(&path) {
            Ok(summary) => Content::Readable(Arc::new(Info::from(summary))),
            Err(_) => Content::Unread,
        };
        let entry = Entry {
            id: FileId(1),
            root: RootId(1),
            path: path.strip_prefix(&base).unwrap().to_owned(),
            stamp: Stamp::of(&path).ok(),
            content,
            kept: Kept::default(),
            presence: Presence::Found,
            within: None,
        };
        self.songs.push(Song {
            path,
            base,
            in_library,
            entry,
        });
    }

    /// Add a copy of a fixture to the selection.
    fn tone(mut self, path: &str, extension: &str) -> Self {
        let from = PathBuf::from(format!("tests/fixtures/tone.{extension}"));
        self.copy(path, &from);
        self.select(path);
        self
    }

    /// Make a file with these arguments for FFmpeg, and add it to the selection.
    fn made(mut self, path: &str, arguments: &[&str]) -> Self {
        let to = self.at(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        let mut command = Command::new("ffmpeg");
        command.args(["-v", "error", "-nostdin"]).args(arguments);
        let made = command.arg(&to).status().unwrap();
        assert!(made.success());
        self.select(path);
        self
    }

    fn selection(&self) -> Selection {
        let libraries = vec![self.at("Music")];
        let never = AtomicBool::new(false);
        let settings = Settings {
            custom: self.custom.clone(),
            libraries,
            replacements: Replacements::default(),
        };
        Selection::new(self.songs.clone(), settings, &never).unwrap()
    }

    /// Where each new file goes from the folder of the scene, or why there is none.
    fn fates(&self, target: Target, place: &Place) -> Vec<String> {
        self.fates_with(Recipe::usual(target), place)
    }

    fn fates_with(&self, recipe: Recipe, place: &Place) -> Vec<String> {
        let plan = self.selection().plan(recipe, place);
        let rows = plan.rows.iter().map(|row| match &row.fate {
            Fate::Convert(to) => slashes(to.strip_prefix(self.dir.path()).unwrap()),
            Fate::LeftOut(reason) => format!("({reason})"),
        });
        rows.collect()
    }

    /// Convert the files, and return what came of each.
    fn convert(&self, target: Target, place: &Place) -> Vec<Result<Done, String>> {
        self.make(again(target), place)
    }

    fn make(&self, recipe: Recipe, place: &Place) -> Vec<Result<Done, String>> {
        let program = program().unwrap();
        let plan = self.selection().plan(recipe, place);
        assert_eq!(plan.trouble, None);
        let mut done: Vec<_> = plan.rows.iter().map(|_| None).collect();
        let never = AtomicBool::new(false);
        plan.work().run(&program, &never, |event| {
            if let Event::Done(row, result) = event {
                done[row] = Some(result);
            }
        });
        done.into_iter().map(Option::unwrap).collect()
    }

    /// The names of all files in a folder.
    fn names(&self, folder: &str) -> Vec<String> {
        let items = fs::read_dir(self.at(folder)).unwrap();
        let names = items.map(|item| item.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    }
}

/// The usual settings, but also for files that have the format already.
fn again(target: Target) -> Recipe {
    Recipe {
        again: true,
        ..Recipe::usual(target)
    }
}

/// FFmpeg on this computer, if it has one that can make all formats.
fn program() -> Option<Program> {
    static SEARCH: LazyLock<Search> = LazyLock::new(|| Search::new(None, Path::new("nowhere")));
    let found = SEARCH.program.clone();
    let found = found.filter(|program| program.targets == Target::ALL);
    if found.is_none() {
        eprintln!("There is no FFmpeg for this test: {:?}", *SEARCH);
    }
    found
}

fn read(path: &Path) -> tags::Metadata {
    tags::read(path, &Custom::default()).unwrap()
}

fn tag(path: &Path, fields: &[(Field, &[&str])]) {
    let fields = fields.iter().map(|(field, values)| {
        let values = values.iter().map(|&value| value.to_owned());
        (*field, values.collect())
    });
    let fields: Fields = fields.collect();
    tags::write(path, &fields, &Custom::default()).unwrap();
}

const SINE: [&str; 4] = ["-f", "lavfi", "-i", "sine=frequency=440:duration=2"];

#[test]
fn every_format_becomes_both() {
    if program().is_none() {
        return;
    }
    let fixtures = fs::read_dir("tests/fixtures").unwrap();
    let fixtures = fixtures.map(|item| item.unwrap().path());
    let mut endings: Vec<_> = fixtures
        .filter(|path| path.file_stem().unwrap() == "tone")
        .map(|path| path.extension().unwrap().to_str().unwrap().to_owned())
        .collect();
    endings.sort();
    assert!(endings.len() > 15);
    for target in Target::ALL {
        let mut scene = Scene::new();
        for ending in &endings {
            scene = scene.tone(&format!("Music/{ending}/tone.{ending}"), ending);
        }
        fs::create_dir(scene.at("New")).unwrap();
        let done = scene.convert(target, &Place::Folder(scene.at("New")));
        for (ending, done) in endings.iter().zip(done) {
            let done = match done {
                // FFmpeg 6 takes such a file for one whose channels change.
                Err(reason) if ending == "tak" && reason.contains("Channel layout") => continue,
                done => done.unwrap_or_else(|reason| panic!("{ending}: {reason}")),
            };
            assert_eq!(done.notes, [""; 0], "{ending}");
            let new = tags::summary(&done.to).unwrap();
            assert_eq!(new.format, target.format());
            assert_eq!(new.size, done.size);
            if target == Target::Flac {
                // The smallest and the largest block.
                let start = fs::read(&done.to).unwrap();
                assert_eq!(start[8..12], [0x10, 0, 0x10, 0], "{ending}");
            }
            let old = tags::summary(&done.from).unwrap();
            let difference = new
                .properties
                .duration()
                .abs_diff(old.properties.duration());
            // The app counts the silence that an encoder adds to fill the last frames of an MP3 file.
            assert!(difference.as_millis() < 150, "{ending}: {difference:?}");
        }
    }
}

#[test]
fn a_file_that_was_replaced_is_left_alone() {
    let Some(program) = program() else {
        return;
    };
    let scene = Scene::new()
        .made("Music/One.wav", &SINE)
        .made("Music/Two.wav", &SINE);
    let precise = [&SINE[..], &["-c:a", "pcm_s24le"]].concat();
    let other = Scene::new().made("Music/One.wav", &precise);
    let plan = scene
        .selection()
        .plan(Recipe::usual(Target::Flac), &Place::Beside);
    fs::copy(other.at("Music/One.wav"), scene.at("Music/One.wav")).unwrap();
    // Other tags do not matter. The new file gets those that are there now.
    tag(&scene.at("Music/Two.wav"), &[(Field::Title, &["Low Tide"])]);
    let mut done = Vec::new();
    plan.work().run(&program, &AtomicBool::new(false), |event| {
        if let Event::Done(row, result) = event {
            done.push((row, result.map(|done| done.to)));
        }
    });
    done.sort();
    let new = scene.at("Music/Two.flac");
    let reason = "the file has changed since the app read it".to_owned();
    assert_eq!(done, [(0, Err(reason)), (1, Ok(new.clone()))]);
    assert_eq!(read(&new).fields[&Field::Title], ["Low Tide"]);
}

/// A file with tags that both formats store in different ways, and with others that belong to none.
fn tagged() -> Scene {
    let scene = Scene::new().made("Music/Song.flac", &SINE);
    let path = scene.at("Music/Song.flac");
    tag(
        &path,
        &[
            (Field::Title, &["Harbor Lights"]),
            (Field::Artist, &["Ada Fern feat. Tom Reed"]),
            (Field::Composer, &["Nora Vale", "Ada Fern"]),
            (Field::ReleaseDate, &["2019-05-03"]),
            (Field::TrackNumber, &["3"]),
            (Field::TrackTotal, &["12"]),
            (Field::Rating, &["4.5"]),
            (Field::Lyrics, &["One line\nand another"]),
            (Field::ReplayGainTrackGain, &["-7.03 dB"]),
            (Field::Encoder, &["Some encoder 1.2"]),
        ],
    );
    scene
}

fn assert_carried(old: &Path, new: &Path) {
    let [old, new] = [old, new].map(|path| read(path).fields);
    for (field, values) in old.iter().filter(|(field, _)| **field != Field::Encoder) {
        assert_eq!(new.get(field), Some(values), "{field:?}");
    }
    assert!(!new.contains_key(&Field::Encoder));
}

#[test]
fn tags_are_the_same_in_the_new_file() {
    if program().is_none() {
        return;
    }
    let mut scene = tagged();
    let old = scene.at("Music/Song.flac");
    let done = scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    assert_eq!(done.notes, [""; 0]);
    let new = scene.at("Music/Song.mp3");
    assert_eq!(done.to, new);
    assert_carried(&old, &new);
    // And back.
    scene.songs.clear();
    scene.select("Music/Song.mp3");
    fs::create_dir(scene.at("Back")).unwrap();
    let done = scene.convert(Target::Flac, &Place::Folder(scene.at("Back")));
    assert_eq!(done[0].as_ref().unwrap().notes, [""; 0]);
    assert_carried(&old, &scene.at("Back/Song.flac"));
    assert_eq!(scene.names("Music"), ["Song.flac", "Song.mp3"]);
}

const SHELF: CustomId = CustomId(1);

/// Settings with a tag that is stored under a key.
fn shelf(key: NativeKey) -> Custom {
    let mut custom = Custom::default();
    let mut own = CustomTag::named(SHELF, "Shelf");
    own.keys = vec![key];
    custom.insert(own);
    custom
}

/// Give a file texts under a key of its format.
fn put(path: &Path, key: NativeKey, values: &[&str]) {
    let values = values.iter().map(|&value| value.to_owned()).collect();
    let edits = Fields::from([(Field::Custom(SHELF), values)]);
    tags::write(path, &edits, &shelf(key)).unwrap();
}

#[test]
fn splits_and_names_come_along() {
    if program().is_none() {
        return;
    }
    let scene = tagged();
    let old = scene.at("Music/Song.flac");
    let names = ["Ada Fern", "Tom Reed"];
    put(&old, NativeKey::new(Location::Vorbis, "ARTISTS"), &names);
    tag(
        &old,
        &[(Field::ArtistSplit, &["␟Ada Fern␟ feat. ␟Tom Reed␟"])],
    );
    let before = read(&old).fields;
    assert_eq!(before[&Field::ArtistNames], names);
    assert!(before.contains_key(&Field::ArtistSplit), "{before:?}");
    let done = scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    assert_eq!(done.notes, [""; 0]);
    assert_carried(&old, &done.to);
}

#[test]
fn the_library_keeps_what_a_file_has_no_place_for() {
    if program().is_none() {
        return;
    }
    // The first value is only in the library. The other one is only for FLAC files.
    let mut scene = tagged();
    let old = scene.at("Music/Song.flac");
    let key = NativeKey::new(Location::Vorbis, "SHELF");
    put(&old, key.clone(), &["Blue"]);
    scene.custom = shelf(key);
    scene.songs[0].entry.kept = Kept::from_iter([(
        Field::Genre,
        KeptValue {
            values: vec!["Folk".to_owned()],
            in_file: Vec::new(),
        },
    )]);
    let done = scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    assert_eq!(read(&done.to).fields[&Field::Genre], ["Folk"]);
    assert_eq!(done.notes, [""; 0]);
    let kept: Vec<_> = done.kept.iter().collect();
    let [(Field::Custom(SHELF), value)] = kept[..] else {
        panic!("{kept:?}");
    };
    assert_eq!(value.values, ["Blue"]);
    // There is no library for a file elsewhere.
    fs::create_dir(scene.at("New")).unwrap();
    let done = scene.convert(Target::Mp3, &Place::Folder(scene.at("New")));
    let done = done[0].as_ref().unwrap();
    assert!(done.kept.is_empty());
    assert_eq!(done.notes.len(), 1, "{:?}", done.notes);
    assert!(done.notes[0].starts_with("Shelf: "), "{:?}", done.notes);
}

#[test]
fn texts_that_belong_to_no_tag_come_along() {
    if program().is_none() {
        return;
    }
    let mut scene = Scene::new().made("Music/Song.flac", &SINE);
    let path = scene.at("Music/Song.flac");
    for (key, value) in [
        ("SHELF", "Blue"),
        ("LENGTH", "1000"),
        ("ENCODER_OPTIONS", "-8"),
    ] {
        put(&path, NativeKey::new(Location::Vorbis, key), &[value]);
    }
    scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    let new = read(&scene.at("Music/Song.mp3"));
    let (_, items) = new.tags.get(Location::Id3).unwrap();
    let items: Vec<_> = items.iter().collect();
    assert_eq!(items, [("TXXX:SHELF", vec!["Blue"])]);
    // The settings can say that such texts are to go, one of them or all.
    let key = NativeKey::new(Location::Id3, "TXXX:SHELF").with(Use::Remove);
    scene.custom = shelf(key);
    fs::remove_file(scene.at("Music/Song.mp3")).unwrap();
    scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    assert!(read(&scene.at("Music/Song.mp3")).tags.is_empty());
    scene.custom = Custom::default();
    let mut rules = Rules::default();
    rules.remove_unmapped = true;
    scene.custom.set_rules(rules);
    fs::remove_file(scene.at("Music/Song.mp3")).unwrap();
    scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    assert!(read(&scene.at("Music/Song.mp3")).tags.is_empty());
}

#[test]
fn converting_keeps_added_fields_that_are_not_the_list_being_converted() {
    if program().is_none() {
        return;
    }
    let other = SHEET.replace("Low Tide", "Pier");
    for (usage, text, built_in, keep) in [
        (Use::Read, "Just words", false, true),
        (Use::Update, "Just words", false, true),
        (Use::Take, "Just words", false, true),
        (Use::Ignore, "Just words", false, true),
        (Use::Remove, "Just words", false, false),
        (Use::Read, other.as_str(), true, true),
        (Use::Read, SHEET, false, false),
    ] {
        let mut scene = Scene::new().made("Music/Set.flac", &SINE);
        let path = scene.at("Music/Set.flac");
        let key = NativeKey::new(Location::Vorbis, "MY_CUE");
        put(&path, key.clone(), &[text]);
        if built_in {
            put(
                &path,
                NativeKey::new(Location::Vorbis, "CUESHEET"),
                &[SHEET],
            );
        }
        let field = Field::Subtracks;
        let mut keys: Vec<_> = scene.custom.keys(field).cloned().collect();
        keys.push(key.with(usage));
        scene.custom.choose(field, Some(keys));
        let done = scene
            .convert(Target::Flac, &Place::Incoming)
            .remove(0)
            .unwrap();
        assert_eq!(done.notes, [""; 0]);
        let new = read(&done.to);
        let get = |key| {
            let tag = new.tags.get(Location::Vorbis);
            tag.map_or_else(Vec::new, |(_, items)| items.get(key))
        };
        let expected = if keep { vec![text] } else { Vec::new() };
        assert_eq!(get("MY_CUE"), expected, "{usage:?} {text}");
        assert_eq!(!get("CUESHEET").is_empty(), built_in || text == SHEET);
    }
}

#[test]
fn conversion_names_an_added_field_the_new_format_cannot_store() {
    if program().is_none() {
        return;
    }
    // Vorbis comments cannot have an equals sign in the name.
    let mut scene = Scene::new().made("Music/Set.mp3", &SINE);
    let key = NativeKey::new(Location::Id3, "TXXX:MY=LIST");
    put(&scene.at("Music/Set.mp3"), key.clone(), &["Just words"]);
    scene.custom.add_key(Field::Subtracks, &key).unwrap();
    let done = scene
        .convert(Target::Flac, &Place::Beside)
        .remove(0)
        .unwrap();
    assert_eq!(done.notes, ["There is no place for TXXX:MY=LIST."]);
}

/// Give a file two pictures.
fn add_pictures(path: &Path) {
    let png = [&b"\x89PNG\r\n\x1a\n"[..], &[7; 3000]].concat();
    let jpeg = [&[0xff, 0xd8, 0xff][..], &[8; 5000]].concat();
    let data = read(path);
    let pictures = [(png, Kind::FRONT, ""), (jpeg, Kind::OTHER, "The tray")];
    let pictures =
        pictures.map(|(bytes, kind, text)| Picture::with(&bytes).unwrap().described(kind, text));
    let edit = Edit {
        lists: vec![List {
            location: Location::Vorbis,
            before: Vec::new(),
            after: pictures.to_vec(),
        }],
    };
    let others = tags::Others {
        pictures: Some(&edit),
        ..tags::Others::default()
    };
    let plan = tags::plan_with(&data, &Fields::new(), None, &others).unwrap();
    Change::new(&data, plan).save(path).unwrap();
}

/// What tells the pictures of a file apart.
fn pictures(path: &Path) -> Vec<(Kind, String, Digest)> {
    let mut all = Vec::new();
    tags::each_picture(path, |_, picture, _| {
        let text = picture.own_description().to_owned();
        all.push((picture.kind, text, picture.digest()));
    })
    .unwrap();
    all
}

#[test]
fn pictures_come_along() {
    if program().is_none() {
        return;
    }
    let mut scene = tagged();
    let old = scene.at("Music/Song.flac");
    add_pictures(&old);
    let mut expected = pictures(&old);
    assert_eq!(expected.len(), 2);
    scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    let song = scene.at("Music/Song.mp3");
    assert_eq!(pictures(&song), expected);
    // Windows moves a description to the start of the picture. This one gets shorter, so that the
    // frame keeps its size.
    let mut bytes = fs::read(&song).unwrap();
    let whole = b"\0The tray\0\xff\xd8";
    let place = bytes.windows(whole.len()).position(|part| part == whole);
    bytes[place.unwrap()..][..whole.len()].copy_from_slice(b"\0\0The tra\0\xff\xd8");
    fs::write(&song, bytes).unwrap();
    expected[1].1 = "The tra".to_owned();
    scene.songs.clear();
    scene.select("Music/Song.mp3");
    fs::remove_file(&old).unwrap();
    scene
        .convert(Target::Flac, &Place::Beside)
        .remove(0)
        .unwrap();
    assert_eq!(pictures(&old), expected);
}

const SHEET: &str = "PERFORMER \"The Quiet Hours\"\nFILE \"Set.flac\" WAVE\n  TRACK 01 AUDIO\n    \
                     TITLE \"Harbor Lights\"\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    TITLE \
                     \"Low Tide\"\n    PERFORMER \"Ada Fern\"\n    INDEX 01 00:01:00\n";

#[test]
fn subtracks_come_along() {
    if program().is_none() {
        return;
    }
    let songs = |path: &Path| {
        let data = read(path);
        let beside = Beside::read(path).unwrap();
        let songs = subtracks::list(data.in_file(), beside.as_ref(), data.properties.duration());
        let titles = songs.iter().map(|song| {
            let start = song.part.start.as_millis();
            (
                start,
                song.own(Field::Title).join(""),
                song.own(Field::Artist).join(""),
            )
        });
        titles.collect::<Vec<_>>()
    };
    let expected = [
        (0, "Harbor Lights".to_owned(), String::new()),
        (1000, "Low Tide".to_owned(), "Ada Fern".to_owned()),
    ];
    // In a sheet beside the file, which gets another folder.
    let mut scene = Scene::new().made("Music/Set.flac", &SINE);
    let old = scene.at("Music/Set.flac");
    fs::write(old.with_extension("cue"), SHEET).unwrap();
    let done = scene
        .convert(Target::Mp3, &Place::Incoming)
        .remove(0)
        .unwrap();
    assert_eq!(done.notes, [""; 0]);
    assert_eq!(scene.names("Music/incoming"), ["Set.cue", "Set.mp3"]);
    let new = scene.at("Music/incoming/Set.mp3");
    assert_eq!(songs(&new), expected);
    let sheet = fs::read_to_string(new.with_extension("cue")).unwrap();
    assert!(sheet.contains("FILE \"Set.mp3\""), "{sheet}");
    // In the tags, as each format has them.
    fs::remove_file(old.with_extension("cue")).unwrap();
    put(&old, NativeKey::new(Location::Vorbis, "CUESHEET"), &[SHEET]);
    assert_eq!(songs(&old), expected);
    let done = scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    assert_eq!(done.notes, [""; 0]);
    let new = scene.at("Music/Set.mp3");
    let titles = |songs: Vec<(u128, String, String)>| {
        let titles = songs.into_iter().map(|(start, title, _)| (start, title));
        titles.collect::<Vec<_>>()
    };
    assert_eq!(titles(songs(&new)), titles(expected.to_vec()));
    scene.songs.clear();
    scene.select("Music/Set.mp3");
    fs::create_dir(scene.at("Back")).unwrap();
    let done = scene.convert(Target::Flac, &Place::Folder(scene.at("Back")));
    assert_eq!(done[0].as_ref().unwrap().notes, [""; 0]);
    let back = songs(&scene.at("Back/Set.flac"));
    assert_eq!(titles(back), titles(expected.to_vec()));
}

#[test]
fn the_library_keeps_what_a_list_of_subtracks_has_no_place_for() {
    if program().is_none() {
        return;
    }
    // Chapters of an MP3 file have no place for the writer of a song and the artist of them all.
    let scene = Scene::new().made("Music/Set.flac", &SINE);
    let old = scene.at("Music/Set.flac");
    let sheet = SHEET.replace(
        "    PERFORMER",
        "    SONGWRITER \"Tom Reed\"\n    PERFORMER",
    );
    put(
        &old,
        NativeKey::new(Location::Vorbis, "CUESHEET"),
        &[&sheet],
    );
    // This one beside the file is for a longer recording, so it does not count.
    let other = SHEET.replace("INDEX 01 00:01:00", "INDEX 01 09:00:00");
    fs::write(old.with_extension("cue"), other).unwrap();
    let done = scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    assert_eq!(done.notes, [""; 0]);
    let songs = done.kept.songs().iter().map(|song| {
        let kept = song
            .kept
            .iter()
            .map(|(field, value)| (field, &*value.values[0]));
        (&*song.title, kept.collect::<Vec<_>>())
    });
    let artist = (Field::AlbumArtist, "The Quiet Hours");
    assert_eq!(
        songs.collect::<Vec<_>>(),
        [
            ("Harbor Lights", vec![artist]),
            ("Low Tide", vec![artist, (Field::Writer, "Tom Reed")]),
        ]
    );
    // There is no library for a file elsewhere, and a sheet in the tags has a place for it.
    fs::create_dir(scene.at("New")).unwrap();
    let there = Place::Folder(scene.at("New"));
    let done = scene.convert(Target::Mp3, &there).remove(0).unwrap();
    let note = "There is no place for values of its subtracks: Album artist, Writer.";
    assert_eq!(done.notes, [note]);
    assert!(done.kept.is_empty());
    let done = scene.convert(Target::Flac, &there).remove(0).unwrap();
    assert_eq!(done.notes, [""; 0]);
}

#[test]
fn damaged_files_are_told_from_whole_ones() {
    if program().is_none() {
        return;
    }
    let noise = [
        "-f",
        "lavfi",
        "-i",
        "anoisesrc=duration=3:amplitude=0.3:seed=5",
    ];
    let mut scene = Scene::new()
        .made("Music/Flipped.flac", &noise)
        .made("Music/Short.flac", &noise)
        .made("Music/Short.mp3", &noise)
        .made("Music/Ended.flac", &noise)
        .made("Music/Sent.flac", &noise)
        .made("Music/Tail.flac", &noise)
        .made("Music/Whole.flac", &noise);
    let change = |name: &str, change: &dyn Fn(&mut Vec<u8>)| {
        let path = scene.at(&format!("Music/{name}"));
        let mut bytes = fs::read(&path).unwrap();
        change(&mut bytes);
        fs::write(path, bytes).unwrap();
    };
    change("Flipped.flac", &|bytes| {
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0x10;
    });
    change("Short.flac", &|bytes| bytes.truncate(bytes.len() / 2));
    change("Short.mp3", &|bytes| bytes.truncate(bytes.len() / 2));
    // The number of samples is in the last bits of these. One file is to have a few more than were
    // written, as if it ended between two frames. The other one does not say it, like those that are
    // written while they are sent.
    change("Ended.flac", &|bytes| bytes[24] += 0x40);
    change("Sent.flac", &|bytes| {
        bytes[21] &= 0xf0;
        bytes[22..26].fill(0);
        bytes.truncate(bytes.len() / 2);
    });
    // An old tag behind the sound does no harm.
    change("Tail.flac", &|bytes| {
        bytes.extend(b"TAG");
        bytes.extend([0; 125]);
    });
    scene.songs.clear();
    let failing = [
        (
            "Flipped.flac",
            "the file is damaged, and less than 0.1 s of it",
        ),
        // Where the middle of the file is depends on the version of FFmpeg.
        ("Short.flac", "the file is damaged, and 1."),
        ("Ended.flac", "the file is damaged, and 0.3 s of it"),
        ("Sent.flac", "the file is damaged: "),
    ];
    let names = failing.map(|(name, _)| name);
    for name in names
        .iter()
        .chain(&["Short.mp3", "Tail.flac", "Whole.flac"])
    {
        scene.select(&format!("Music/{name}"));
    }
    fs::create_dir(scene.at("New")).unwrap();
    // Two of them have the same name.
    fs::rename(scene.at("Music/Short.mp3"), scene.at("Music/Cut.mp3")).unwrap();
    scene.songs[4].path = scene.at("Music/Cut.mp3");
    let done = scene.convert(Target::Flac, &Place::Folder(scene.at("New")));
    for ((name, reason), done) in failing.iter().zip(&done) {
        let failed = done.as_ref().unwrap_err();
        assert!(failed.starts_with(reason), "{name}: {failed}");
    }
    let notes = done[4].as_ref().unwrap().notes.join(" ");
    assert!(notes.contains(" is 1."), "{notes}");
    assert!(notes.contains("damaged"), "{notes}");
    for done in &done[5..] {
        assert_eq!(done.as_ref().unwrap().notes, [""; 0]);
    }
    // Nothing is left of what has failed.
    assert_eq!(scene.names("New"), ["Cut.flac", "Tail.flac", "Whole.flac"]);
}

#[test]
fn surround_sound_is_mixed_for_mp3() {
    if program().is_none() {
        return;
    }
    let sound = "aevalsrc=0.1*sin(2000*t)|0.1*sin(3000*t)|0|0|0.1*sin(4000*t)|0:c=5.1:d=1:s=96000";
    let scene = Scene::new().made("Music/Song.flac", &["-f", "lavfi", "-i", sound]);
    let path = scene.at("Music/Song.flac");
    tag(
        &path,
        &[
            (Field::Title, &["Harbor Lights"]),
            (Field::ReplayGainTrackGain, &["-7.03 dB"]),
        ],
    );
    let plan = scene
        .selection()
        .plan(Recipe::usual(Target::Mp3), &Place::Beside);
    assert!(plan.warnings[0].starts_with("The file is in surround sound."));
    scene
        .convert(Target::Mp3, &Place::Beside)
        .remove(0)
        .unwrap();
    let new = read(&scene.at("Music/Song.mp3"));
    assert_eq!(new.properties.channels(), Some(2));
    assert_eq!(new.properties.sample_rate(), Some(48_000));
    assert_eq!(new.fields.keys().collect::<Vec<_>>(), [&Field::Title]);
}

/// A Matroska file only says how long everything in it is together.
#[test]
fn a_song_can_be_shorter_than_its_file() {
    if program().is_none() {
        return;
    }
    let late = |offset| {
        let more = ["-c:a", "flac", "-output_ts_offset", offset];
        [&SINE[..], &more].concat()
    };
    let scene = Scene::new()
        .made("Music/One.mka", &late("0.125"))
        .made("Music/Two.mka", &late("0.75"));
    let done = scene.convert(Target::Flac, &Place::Beside);
    let notes: Vec<_> = done
        .iter()
        .map(|done| done.as_ref().unwrap().notes.join(" "))
        .collect();
    assert_eq!(notes[0], "");
    assert!(
        notes[1].contains("shorter than this one seems to be"),
        "{notes:?}"
    );
}

#[test]
fn sound_that_is_too_precise_for_flac_is_told() {
    if program().is_none() {
        return;
    }
    // The player does not say how many bits the samples of such a file have.
    let precise = [&SINE[..], &["-c:a", "pcm_s32le"]].concat();
    let usual = [&SINE[..], &["-c:a", "pcm_s24le"]].concat();
    let scene = Scene::new()
        .made("Music/One.mka", &precise)
        .made("Music/Two.mka", &usual);
    let plan = scene
        .selection()
        .plan(Recipe::usual(Target::Flac), &Place::Beside);
    let [warning] = &plan.warnings[..] else {
        panic!("{:?}", plan.warnings);
    };
    assert!(warning.starts_with("1 file is more precise"), "{warning}");
}

#[test]
fn a_conversion_can_be_stopped() {
    let Some(program) = program() else {
        return;
    };
    let long = [
        "-f",
        "lavfi",
        "-i",
        "anoisesrc=duration=600:sample_rate=8000",
    ];
    let mut scene = Scene::new().made("Music/Long.wav", &long);
    for number in 0..40 {
        scene = scene.tone(&format!("Music/{number}.wav"), "wav");
    }
    let plan = scene
        .selection()
        .plan(Recipe::usual(Target::Mp3), &Place::Incoming);
    let stop = AtomicBool::new(false);
    let mut done = 0;
    plan.work().run(&program, &stop, |event| match event {
        Event::Progress(0, progress) if progress.part > 0.0 => stop.store(true, Ordering::Relaxed),
        Event::Progress(..) => {}
        Event::Done(row, result) => {
            assert_ne!(row, 0);
            result.unwrap();
            done += 1;
        }
    });
    assert!(stop.into_inner());
    // Whole files stay, and nothing else does.
    if done == 0 {
        assert!(!scene.at("Music/incoming").exists());
    } else {
        assert_eq!(scene.names("Music/incoming").len(), done);
    }
}

/// Why no new file goes through this link.
fn is_a_link(link: &Path) -> String {
    let link = link.display();
    format!("The folder {link} is a link, and the library does not follow links")
}

/// Remove a link to a folder, which is a folder itself on Windows.
fn unlink(link: &Path) {
    let removed = if cfg!(windows) {
        fs::remove_dir(link)
    } else {
        fs::remove_file(link)
    };
    removed.unwrap();
}

#[test]
fn new_files_do_not_leave_the_library_through_a_link() {
    let scene = Scene::new().tone("Music/Harbor/One.flac", "flac");
    fs::create_dir(scene.at("Elsewhere")).unwrap();
    for link in ["Music/incoming", "Music/incoming/Harbor"].map(|link| scene.at(link)) {
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(scene.at("Elsewhere"), &link).unwrap();
        let reason = format!("({})", is_a_link(&link));
        assert_eq!(scene.fates(Target::Mp3, &Place::Incoming), [reason]);
        unlink(&link);
    }
    // Elsewhere, a link leads to where the user wants the files.
    let link = scene.at("Link");
    symlink(scene.at("Elsewhere"), &link).unwrap();
    assert_eq!(
        scene.fates(Target::Mp3, &Place::Folder(link)),
        ["Link/One.mp3"]
    );
    // A new file beside one that was chosen in such a folder is where the user looks.
    let mut scene = scene;
    scene.songs.clear();
    symlink(scene.at("Elsewhere"), scene.at("Music/Away")).unwrap();
    let scene = scene.tone("Music/Away/Two.flac", "flac");
    let beside = scene.fates(Target::Mp3, &Place::Beside);
    assert_eq!(beside, ["Music/Away/Two.mp3"]);
}

#[test]
fn new_files_go_where_they_are_wanted() {
    let mut scene = Scene::new()
        .tone("Music/Harbor/One.flac", "flac")
        .tone("Music/Harbor/Disc 2/Two.wav", "wav")
        .tone("Music/incoming/Low Tide/Three.wv", "wv")
        .tone("Elsewhere/Four.flac", "flac")
        .tone("Music/converted/Old/Five.wv", "wv");
    let own = scene.fates(Target::Mp3, &Place::Beside);
    assert_eq!(
        own,
        [
            "Music/Harbor/One.mp3",
            "Music/Harbor/Disc 2/Two.mp3",
            "Music/incoming/Low Tide/Three.mp3",
            "Elsewhere/Four.mp3",
            "Music/converted/Old/Five.mp3",
        ]
    );
    assert!(!scene.selection().is_in_libraries());
    // Neither the folder itself nor the one of earlier versions is in it again.
    let incoming = scene.fates(Target::Mp3, &Place::Incoming);
    assert_eq!(
        incoming,
        [
            "Music/incoming/Harbor/One.mp3",
            "Music/incoming/Harbor/Disc 2/Two.mp3",
            "Music/incoming/Low Tide/Three.mp3",
            "(It is in no library folder)",
            "Music/incoming/Old/Five.mp3",
        ]
    );
    // One that is there can have other capitals.
    fs::rename(scene.at("Music/incoming"), scene.at("Music/Incoming")).unwrap();
    let harbor = "Music/Incoming/Harbor/One.mp3";
    assert_eq!(scene.fates(Target::Mp3, &Place::Incoming)[0], harbor);
    scene.songs.truncate(2);
    let place = Place::Folder(scene.at("Music"));
    assert_eq!(
        scene.fates(Target::Mp3, &place),
        ["Music/One.mp3", "Music/Disc 2/Two.mp3"]
    );
    let gone = Place::Folder(scene.at("Gone"));
    let plan = scene.selection().plan(Recipe::usual(Target::Mp3), &gone);
    assert!(plan.trouble.unwrap().ends_with("Gone is not there."));

    // Before the folder is chosen, the names can be seen already.
    let none = Place::Folder(PathBuf::new());
    let plan = scene.selection().plan(Recipe::usual(Target::Mp3), &none);
    let names: Vec<_> = plan.rows.iter().map(Row::to).collect();
    let [one, two] = ["One.mp3", "Disc 2/Two.mp3"].map(Path::new);
    assert_eq!(names, [Some(one), Some(two)]);
    assert_eq!(
        plan.trouble.as_deref(),
        Some("Choose the folder for the new files.")
    );
    assert!(!plan.is_ready());
}

#[test]
fn nothing_is_replaced() {
    let scene = Scene::new()
        .tone("Music/One.flac", "flac")
        .tone("Music/Two.ogg", "ogg")
        .tone("Music/Two.wav", "wav")
        .tone("Music/Three.mp3", "mp3")
        .tone("Music/Four.mka", "mka");
    fs::write(scene.at("Music/ONE.MP3"), "Another file").unwrap();
    fs::write(scene.at("Music/Broken.wav"), "No sound").unwrap();
    let mut scene = scene;
    scene.select("Music/Broken.wav");
    let fates = scene.fates(Target::Mp3, &Place::Beside);
    assert_eq!(
        fates[..5],
        [
            "(There is a file “One.mp3” already)",
            "(“Two.wav” gets the same name)",
            "Music/Two.mp3",
            "(It is MP3 already)",
            "Music/Four.mp3",
        ]
    );
    assert!(fates[5].starts_with('('), "{}", fates[5]);
    let fates = scene.fates(Target::Flac, &Place::Beside);
    assert_eq!(fates[0], "(It is FLAC already)");
    let long = "ä".repeat(126);
    let scene = Scene::new().tone(&format!("{long}.wv"), "wv");
    let [fate] = &scene.fates(Target::Flac, &Place::Beside)[..] else {
        panic!();
    };
    assert!(fate.contains("too long"), "{fate}");
}

#[test]
fn formats_that_lose_or_gain_nothing_are_not_offered() {
    let suited = |scene: Scene| {
        let selection = scene.selection();
        assert!(!selection.is_mixed(Target::Mp3));
        Target::ALL.map(|target| selection.suits(target))
    };
    let lossless = || Scene::new().tone("Music/One.wav", "wav");
    assert_eq!(suited(lossless()), [true, true]);
    assert_eq!(
        suited(lossless().tone("Music/Two.ogg", "ogg")),
        [false, true]
    );
    assert_eq!(
        suited(Scene::new().tone("Music/One.flac", "flac")),
        [false, true]
    );
    assert_eq!(
        suited(Scene::new().tone("Music/One.mp3", "mp3")),
        [false, false]
    );
    let both = lossless().tone("Music/Two.flac", "flac");
    assert!(both.selection().is_mixed(Target::Flac));
    assert_eq!(suited(both), [true, true]);

    let mixed = lossless().tone("Music/Two.ogg", "ogg");
    let warnings = |target| {
        mixed
            .selection()
            .plan(Recipe::usual(target), &Place::Beside)
            .warnings
    };
    assert!(warnings(Target::Mp3)[0].starts_with("1 file is lossy already."));
    assert!(warnings(Target::Flac)[0].starts_with("1 file is lossy. FLAC does not"));
}
