//! Songs of a made-up music CD that become files.

use std::{
    collections::BTreeMap,
    io,
    sync::atomic::{AtomicU32, AtomicUsize},
};

use fastrand::Rng;

use super::*;
use crate::{
    cd::{Contents, FRAMES, Frame, Progress, Source, Track},
    rename::{self, Part, Template, Value},
};

/// A drive with a disc that has two songs, a part with files and another song.
struct Fake {
    contents: Contents,
    sound: Vec<Frame>,
    /// A sector that is another one each time.
    scratch: Option<u32>,
    /// The drive is empty after it has been read so often.
    lasts: usize,
    read: AtomicUsize,
    random: AtomicU32,
}

impl Fake {
    fn new() -> Self {
        let mut start = 0;
        let tracks = [(200, false), (301, false), (150, true), (75, false)];
        let tracks = tracks.into_iter().zip(1..).map(|((length, data), number)| {
            let track = Track {
                number,
                start,
                length,
                data,
                emphasis: false,
            };
            start += length;
            track
        });
        let contents = Contents {
            tracks: tracks.collect(),
        };
        let mut random = Rng::with_seed(3);
        let sound = (0..start * FRAMES).map(|_| random.u32(..).to_le_bytes());
        Self {
            contents,
            sound: sound.collect(),
            scratch: None,
            lasts: usize::MAX,
            read: AtomicUsize::default(),
            random: AtomicU32::default(),
        }
    }

    /// The sound of a song.
    fn song(&self, number: u8) -> Vec<u8> {
        let mut tracks = self.contents.tracks.iter();
        let track = tracks.find(|track| track.number == number).unwrap();
        let sound = track.start * FRAMES..(track.start + track.length) * FRAMES;
        let sound = sound.start as usize..sound.end as usize;
        self.sound[sound].as_flattened().to_vec()
    }

    fn insert(self) -> Arc<Disc> {
        let fake = Arc::new(self);
        let drive = move || Ok(Box::new(Arc::clone(&fake)) as Box<dyn Source>);
        Arc::new(Disc::new(drive, Path::new("")).unwrap())
    }
}

impl Source for Arc<Fake> {
    fn contents(&self) -> io::Result<Contents> {
        if self.read.load(Ordering::Relaxed) < self.lasts {
            Ok(self.contents.clone())
        } else {
            Err(io::Error::other("no disc"))
        }
    }

    fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()> {
        if self.read.fetch_add(1, Ordering::Relaxed) >= self.lasts {
            return Err(io::Error::other("no disc"));
        }
        let first = (start * FRAMES) as usize;
        sound.copy_from_slice(&self.sound[first..first + sound.len()]);
        if let Some(scratch) = self.scratch
            && let Some(place) = scratch.checked_sub(start)
            && let Some(frame) = sound.get_mut((place * FRAMES) as usize)
        {
            *frame = self.random.fetch_add(1, Ordering::Relaxed).to_le_bytes();
        }
        Ok(())
    }
}

/// The tags of a song.
fn kept(fields: &[(Field, &str)]) -> Kept {
    let fields = fields.iter().map(|(field, value)| {
        let value = KeptValue {
            values: vec![(*value).to_owned()],
            in_file: Vec::new(),
        };
        (*field, value)
    });
    fields.collect()
}

/// Rip songs of a disc into the library folder, and return what came of each.
fn rip(
    scene: &Scene,
    disc: &Arc<Disc>,
    songs: &[(u8, Kept)],
    (target, pictures): (Target, BTreeMap<u8, Arc<Edit>>),
) -> Vec<Result<Done, String>> {
    let music = scene.at("Music");
    let [_, albums] = Template::built_in();
    let naming = Naming {
        template: &albums,
        recipe: &Recipe::usual(target),
        folder: &music,
        incoming: false,
    };
    let settings = Settings {
        libraries: vec![music.clone()],
        ..Settings::default()
    };
    let selection = Selection::of_disc(disc, songs, naming, settings);
    let plan = selection.plan(Recipe::usual(target), &Place::Folder(music));
    assert_eq!((plan.count(), &plan.trouble), (songs.len(), &None));
    assert_eq!(plan.warnings, [""; 0]);
    let work = plan.rip(Ripping {
        disc: Arc::clone(disc),
        again: true,
        raw: false,
        pictures,
    });
    let mut done: Vec<_> = songs.iter().map(|_| None).collect();
    let mut last = vec![0.0; songs.len()];
    let never = AtomicBool::new(false);
    work.run(&program().unwrap(), &never, |event| match event {
        Event::Progress(row, Progress { part, .. }) => {
            assert!((last[row]..=1.0).contains(&part), "{} {part}", last[row]);
            last[row] = part;
        }
        Event::Done(row, result) => done[row] = Some(result),
    });
    done.into_iter().map(Option::unwrap).collect()
}

/// All samples of a file with 16 bits.
fn samples(path: &Path) -> Vec<u8> {
    let mut command = Command::new("ffmpeg");
    command.args(["-v", "error", "-nostdin", "-i"]).arg(path);
    let made = command.args(["-f", "s16le", "-"]).output().unwrap();
    assert!(made.status.success());
    made.stdout
}

#[test]
fn songs_of_a_disc_become_files() {
    if program().is_none() {
        return;
    }
    let fake = Fake::new();
    let sounds = [1, 4].map(|number| fake.song(number));
    let disc = fake.insert();
    let song = |title, number| {
        kept(&[
            (Field::Title, title),
            (Field::Artist, "Ada Fern"),
            (Field::AlbumArtist, "Ada Fern"),
            (Field::Album, "Paper Lanterns"),
            (Field::ReleaseDate, "2019-06"),
            (Field::TrackNumber, number),
        ])
    };
    let songs = [(1, song("Glass Harbor", "1")), (4, song("Low/Tide", "3"))];
    let png = [&b"\x89PNG\r\n\x1a\n"[..], &[7; 3000]].concat();
    let cover = Picture::with(&png).unwrap();
    let cover = cover.described(Kind::FRONT, "");
    let edit = Arc::new(Edit {
        lists: vec![List {
            location: Location::Vorbis,
            before: Vec::new(),
            after: vec![cover.clone()],
        }],
    });
    for target in Target::ALL {
        let scene = Scene::new();
        let disc = if target == Target::ALL[0] {
            Arc::clone(&disc)
        } else {
            Fake::new().insert()
        };
        let folder = disc.folder().to_owned();
        let pictures = BTreeMap::from([(4, Arc::clone(&edit))]);
        let done = rip(&scene, &disc, &songs, (target, pictures));
        let done: Vec<_> = done.into_iter().map(Result::unwrap).collect();
        let places = done.iter().map(|done| {
            let place = done.to.strip_prefix(scene.at("Music")).unwrap();
            slashes(place.with_extension(""))
        });
        let places: Vec<_> = places.collect();
        let place = "Ada Fern/Paper Lanterns (2019)";
        let expected = ["01. Ada Fern - Glass Harbor", "03. Ada Fern - Low_Tide"];
        assert_eq!(places, expected.map(|name| format!("{place}/{name}")));
        for ((done, (number, tags)), sound) in done.iter().zip(&songs).zip(&sounds) {
            assert_eq!(done.notes, [""; 0]);
            let reading = done.reading.as_ref().unwrap();
            assert_eq!((reading.readings, reading.doubtful.len()), (2, 0));
            let data = read(&done.to);
            for (field, value) in tags.iter() {
                assert_eq!(data.fields[&field], value.values, "{field:?}");
            }
            let covers: Vec<_> = pictures_of(&done.to);
            let expected: Vec<_> = (*number == 4).then(|| cover.digest()).into_iter().collect();
            assert_eq!(covers, expected);
            if target == Target::Flac {
                assert!(samples(&done.to) == *sound, "another sound");
            }
        }
        drop(disc);
        assert_eq!(folder.exists(), target == Target::ALL[0]);
    }
}

fn pictures_of(path: &Path) -> Vec<Digest> {
    let pictures = pictures(path).into_iter();
    pictures.map(|(_, _, digest)| digest).collect()
}

#[test]
fn a_song_without_a_title_has_its_number_as_its_name() {
    if program().is_none() {
        return;
    }
    let scene = Scene::new();
    let disc = Fake::new().insert();
    let songs = [
        (2, kept(&[])),
        (
            4,
            kept(&[(Field::Artist, "Ada Fern"), (Field::TrackNumber, "4")]),
        ),
    ];
    let done = rip(&scene, &disc, &songs, (Target::Flac, BTreeMap::new()));
    let names = ["Track 02", "04. Ada Fern - Track 04"];
    for (done, name) in done.iter().zip(names) {
        let to = &done.as_ref().unwrap().to;
        assert_eq!(*to, scene.at(&format!("Music/Unknown Artist/{name}.flac")));
        // It is not the title.
        assert!(!read(to).fields.contains_key(&Field::Title));
    }
    // The files that stand for the songs say how long those are.
    let lengths = disc.songs().map(|song| {
        let data = read(&disc.stand_in(song.number));
        (song.number, data.properties.duration().as_millis())
    });
    assert_eq!(
        lengths.collect::<Vec<_>>(),
        [(1, 2666), (2, 4013), (4, 1000)]
    );
}

/// They are not those of the CD if the user chose others.
#[test]
fn names_have_the_numbers_of_the_new_file() {
    let scene = Scene::new();
    let music = scene.at("Music");
    let disc = Fake::new().insert();
    let [mut template, _] = Template::built_in();
    let values = [Value::SampleRate, Value::Channels, Value::Bitrate];
    template.file = values.map(Part::value).into();
    for (position, value) in [(1, " "), (3, " ")] {
        template.file.insert(position, Part::text(value));
    }
    let name = |recipe: &Recipe| {
        let naming = Naming {
            template: &template,
            recipe,
            folder: &music,
            incoming: false,
        };
        let songs = [(1, Kept::default())];
        let selection = Selection::of_disc(&disc, &songs, naming, Settings::default());
        let plan = selection.plan(recipe.clone(), &Place::Folder(music.clone()));
        assert_eq!(plan.trouble, None);
        let to = plan.rows[0].to().unwrap().with_extension("");
        to.file_name().unwrap().to_str().unwrap().to_owned()
    };
    assert_eq!(name(&Recipe::usual(Target::Flac)), "44100 2");
    let mut recipe = Recipe::usual(Target::Mp3);
    assert_eq!(name(&recipe), "44100 2");
    let Encoding::Mp3(mp3) = &mut recipe.encoding else {
        unreachable!()
    };
    mp3.rate = Some(32_000);
    mp3.channels = Channels::Mono;
    mp3.bitrate = Bitrate::Constant(128);
    assert_eq!(name(&recipe), "32000 1 128");
}

/// The folders of the template are in the one for new files. A template without any leaves the
/// songs of an album together all the same, and its own place does not count.
#[test]
fn new_songs_wait_in_folders_for_their_albums() {
    let scene = Scene::new();
    let music = scene.at("Music");
    let disc = Fake::new().insert();
    let [loose, albums] = Template::built_in();
    let elsewhere = Template {
        place: rename::Place::Folder(scene.at("Sorted")),
        ..albums.clone()
    };
    let by_artist = Template {
        folders: vec![vec![Part::value(Value::Tag(Field::Artist))]],
        ..albums.clone()
    };
    let song = kept(&[
        (Field::Title, "Slow Tide"),
        (Field::Artist, "Ada Fern"),
        (Field::AlbumArtist, "Ada Fern & Friends"),
        (Field::Album, "Paper Lanterns"),
        (Field::ReleaseDate, "2019"),
    ]);
    let recipe = Recipe::usual(Target::Flac);
    let path = |template: &Template, song: &Kept| {
        let naming = Naming {
            template,
            recipe: &recipe,
            folder: &music,
            incoming: true,
        };
        let songs = [(1, song.clone())];
        let selection = Selection::of_disc(&disc, &songs, naming, Settings::default());
        let plan = selection.plan(recipe.clone(), &Place::Folder(music.clone()));
        assert_eq!(plan.trouble, None, "the folder does not have to be there");
        slashes(plan.rows[0].to().unwrap().strip_prefix(&music).unwrap())
    };
    let name = "Ada Fern - Slow Tide.flac";
    let album = "Ada Fern & Friends/Paper Lanterns (2019)";
    for (template, folder) in [
        (&albums, album),
        (&elsewhere, album),
        (&loose, album),
        (&by_artist, "Ada Fern"),
    ] {
        assert_eq!(path(template, &song), format!("incoming/{folder}/{name}"));
    }
    assert_eq!(
        path(&loose, &Kept::default()),
        "incoming/Unknown Artist/Track 01.flac"
    );
    fs::create_dir(music.join("Incoming")).unwrap();
    assert_eq!(path(&albums, &song), format!("Incoming/{album}/{name}"));
}

/// The songs would be somewhere else, and not in the library.
#[test]
fn new_songs_do_not_leave_the_library_through_a_link() {
    let scene = Scene::new();
    let music = scene.at("Music");
    let disc = Fake::new().insert();
    let [_, albums] = Template::built_in();
    let recipe = Recipe::usual(Target::Flac);
    let settings = Settings {
        libraries: vec![music.clone()],
        ..Settings::default()
    };
    let songs = [(
        1,
        kept(&[(Field::AlbumArtist, "Ada Fern"), (Field::Album, "Tide")]),
    )];
    let fate = |incoming| {
        let naming = Naming {
            template: &albums,
            recipe: &recipe,
            folder: &music,
            incoming,
        };
        let selection = Selection::of_disc(&disc, &songs, naming, settings.clone());
        let place = Place::Folder(music.clone());
        selection.plan(recipe.clone(), &place).rows.remove(0).fate
    };
    let elsewhere = scene.at("Elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    for (link, incoming) in [
        ("Music/incoming", true),
        ("Music/incoming/Ada Fern", true),
        ("Music/Ada Fern", false),
    ] {
        assert!(matches!(fate(incoming), Fate::Convert(_)), "{link}");
        let link = scene.at(link);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(&elsewhere, &link).unwrap();
        let Fate::LeftOut(reason) = fate(incoming) else {
            panic!("{} is a link", link.display());
        };
        assert_eq!(reason, is_a_link(&link));
        unlink(&link);
    }
}

/// The folder would be made again on another drive.
#[test]
fn a_library_folder_that_goes_after_the_plan_is_not_made_again() {
    let Some(program) = program() else {
        return;
    };
    let mut scene = Scene::new();
    let music = scene.at("Music");
    let disc = Fake::new().insert();
    let [_, albums] = Template::built_in();
    let recipe = Recipe::usual(Target::Flac);
    let naming = Naming {
        template: &albums,
        recipe: &recipe,
        folder: &music,
        incoming: true,
    };
    let songs = [1, 2].map(|number| (number, kept(&[])));
    let selection = Selection::of_disc(&disc, &songs, naming, Settings::default());
    let place = Place::Folder(music.clone());
    let ripping = selection.plan(recipe.clone(), &place).rip(Ripping {
        disc: Arc::clone(&disc),
        again: true,
        raw: false,
        pictures: BTreeMap::new(),
    });
    scene = scene.tone("Elsewhere/One.wav", "wav");
    let converting = scene.selection().plan(recipe, &place).work();
    fs::remove_dir(&music).unwrap();
    for (work, count) in [(ripping, 2), (converting, 1)] {
        let mut failed = Vec::new();
        work.run(&program, &AtomicBool::new(false), |event| {
            if let Event::Done(_, result) = event {
                failed.push(result.unwrap_err());
            }
        });
        let reason = format!("the folder {} is not there", music.display());
        assert_eq!(failed, vec![reason; count]);
        assert!(!music.exists());
    }
}

#[test]
fn a_scratch_is_told_and_a_missing_disc_ends_it() {
    if program().is_none() {
        return;
    }
    let scene = Scene::new();
    let disc = Fake {
        scratch: Some(210),
        ..Fake::new()
    };
    let songs = [1, 2].map(|number| (number, kept(&[])));
    let flac = || (Target::Flac, BTreeMap::new());
    let done = rip(&scene, &disc.insert(), &songs, flac());
    let readings = done.iter().map(|done| {
        let reading = done.as_ref().unwrap().reading.clone().unwrap();
        let places = reading.doubtful.iter().map(|place| place.start.as_millis());
        (reading.readings, places.collect::<Vec<_>>())
    });
    assert_eq!(readings.collect::<Vec<_>>(), [(2, vec![]), (5, vec![133])]);

    let scene = Scene::new();
    let disc = Fake {
        lasts: 10,
        ..Fake::new()
    };
    let disc = disc.insert();
    for done in rip(&scene, &disc, &songs, flac()) {
        assert_eq!(done.unwrap_err(), "the disc is no longer in the drive");
    }
    assert_eq!(scene.names("Music"), [""; 0]);
    // What was read of the sound is gone too.
    let left = fs::read_dir(disc.folder()).unwrap();
    assert_eq!(left.count(), 3);
}

#[test]
fn a_drive_that_is_unplugged_between_two_songs_is_told() {
    if program().is_none() {
        return;
    }
    let scene = Scene::new();
    let (fake, opened) = (Arc::new(Fake::new()), AtomicUsize::default());
    // The disc is looked at first, and then the first song is read.
    let drive = move || match opened.fetch_add(1, Ordering::Relaxed) {
        0 | 1 => Ok(Box::new(Arc::clone(&fake)) as Box<dyn Source>),
        _ => Err(io::ErrorKind::NotFound.into()),
    };
    let disc = Arc::new(Disc::new(drive, Path::new("")).unwrap());
    let songs = [1, 2].map(|number| (number, kept(&[])));
    let done = rip(&scene, &disc, &songs, (Target::Flac, BTreeMap::new()));
    assert!(done[0].is_ok());
    let reason = done[1].as_ref().unwrap_err();
    assert_eq!(reason, "the drive is no longer connected");
    assert_eq!(scene.names("Music").len(), 1);
}
