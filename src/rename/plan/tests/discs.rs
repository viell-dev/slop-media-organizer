//! Discs that are folders: the folder is renamed like a file, with all that is in it.

use super::*;
use crate::{
    library::RenamedFiles,
    rename::{
        Last, Recovered, Refused,
        work::tests::{Tree, crash_after, other_drive, tree},
    },
    tags::KeptValue,
};

const LIVE: &[(Field, &str)] = &[
    (Field::Artist, "Ada Fern"),
    (Field::AlbumArtist, "Ada Fern"),
    (Field::Album, "Paper Lanterns"),
    (Field::ReleaseDate, "2019-05-03"),
    (Field::Title, "Live in Lisbon"),
];

/// What the built-in templates call the disc with these tags.
const NAME: &str = "Ada Fern - Live in Lisbon";

/// Add a DVD in a folder, with a cover, a folder of extras and an empty folder.
fn dvd(scene: Scene, folder: &str, tags: &[(Field, &str)]) -> Scene {
    let scene = scene
        .tagged(&format!("{folder}/VIDEO_TS/VIDEO_TS.IFO"), tags)
        .file(&format!("{folder}/VIDEO_TS/VTS_01_1.VOB"), "video")
        .file(&format!("{folder}/cover.jpg"), "cover")
        .file(&format!("{folder}/Extras/notes.txt"), "notes");
    fs::create_dir(scene.at(&format!("{folder}/AUDIO_TS"))).unwrap();
    scene
}

/// A tree in which a folder has another path.
fn moved(tree: &Tree, from: &str, to: &str) -> Tree {
    let within = format!("{from}/");
    let paths = tree.iter().map(|(path, text)| {
        let path = match path.strip_prefix(&within) {
            Some(rest) => format!("{to}/{rest}"),
            None if path == from => to.to_owned(),
            None => path.clone(),
        };
        (path, text.clone())
    });
    paths.collect()
}

/// Only what is in one folder of a tree, by paths in that.
fn only(tree: &Tree, folder: &str) -> Tree {
    let within = format!("{folder}/");
    let paths = tree.iter().filter_map(|(path, text)| {
        let path = path.strip_prefix(&within)?;
        Some((path.to_owned(), text.clone()))
    });
    paths.collect()
}

fn carry_out(renames: &Renames, work: &Work) -> RenamedFiles {
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| {},
    };
    let done = renames.run(work, &control).unwrap();
    let followed = done.renames();
    renames.close(done).unwrap();
    followed
}

fn undo(renames: &Renames) {
    let (work, notes) = renames.undo(|_| Ok(None)).unwrap();
    assert_eq!(notes, [""; 0]);
    carry_out(renames, &work);
}

fn warnings(plan: &Plan, song: usize) -> Vec<String> {
    plan.songs[song].warnings.iter().map(slashes).collect()
}

#[test]
fn a_disc_in_a_folder_is_renamed_like_a_file_with_all_that_is_in_it() {
    let scene = dvd(Scene::new(), "Music/New/live", LIVE).file("Music/New/live.nfo", "beside");
    let before = tree(scene.dir.path());
    // It has no extension to correct.
    let template = Template {
        extensions: true,
        ..loose()
    };
    let plan = scene.plan(&template);
    let new = format!("Music/New/{NAME}");
    assert_eq!(scene.paths(&plan), [vec![new.clone()], vec![]]);
    assert_eq!(plan.songs[0].name, NAME);
    assert_eq!(plan.songs[0].from, scene.at("Music/New/live"));
    assert_eq!((plan.changed(), plan.errors(), plan.warnings()), (1, 0, 0));

    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    let followed = carry_out(&renames, &plan.work().unwrap());
    // The library has the disc by its index, and nothing else of it.
    let index = |folder: &str| scene.at(&format!("{folder}/VIDEO_TS/VIDEO_TS.IFO"));
    let files = followed.files.iter();
    let files: Vec<_> = files
        .map(|file| (file.from.clone(), file.to.clone()))
        .collect();
    assert_eq!(files, [(index("Music/New/live"), index(&new))]);
    let last = Last {
        copies: false,
        songs: 1,
    };
    assert_eq!(renames.last(), Some(last));
    // Every file is as it was, the folder without files is there, and what was beside it stays.
    assert_eq!(
        tree(scene.dir.path()),
        moved(&before, "Music/New/live", &new)
    );

    undo(&renames);
    assert_eq!(tree(scene.dir.path()), before);
}

#[test]
fn a_disc_goes_to_another_drive_and_back_or_is_copied_there() {
    for action in [Action::Move, Action::Copy] {
        let scene = dvd(Scene::new(), "Music/New/live", LIVE);
        let there = other_drive();
        let before = tree(scene.dir.path());
        let template = Template {
            action,
            place: Place::Folder(there.path().to_owned()),
            ..albums()
        };
        let plan = scene.plan(&template);
        assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
        let notes = tempfile::tempdir().unwrap();
        let renames = Renames::new(notes.path());
        let followed = carry_out(&renames, &plan.work().unwrap());
        assert_eq!(
            (followed.files.len(), followed.copies),
            (1, action == Action::Copy)
        );
        let disc = only(&before, "Music/New/live");
        let new = format!("Ada Fern/Paper Lanterns (2019)/{NAME}");
        assert_eq!(only(&tree(there.path()), &new), disc);
        let here = tree(scene.dir.path());
        if action == Action::Copy {
            assert_eq!(here, before);
        } else {
            // The folders that it leaves are removed, up to the library folder.
            let left: Vec<_> = here.keys().collect();
            assert_eq!(left, ["Downloads", "Music"]);
        }
        undo(&renames);
        assert_eq!(tree(scene.dir.path()), before);
        assert_eq!(tree(there.path()), Tree::new());
    }
}

/// What is renamed while the app crashes.
#[derive(Clone, Copy, Debug)]
enum Crash {
    /// A disc gets another name in its folder.
    Here,
    /// It goes to another drive.
    There,
    Copy,
    UndoHere,
    UndoThere,
}

struct Crashing {
    scene: Scene,
    there: TempDir,
    notes: TempDir,
    work: Work,
    before: [Tree; 2],
}

impl Crashing {
    fn new(kind: Crash) -> Self {
        let scene = dvd(Scene::new(), "Music/New/live", LIVE);
        let there = other_drive();
        let notes = tempfile::tempdir().unwrap();
        let template = match kind {
            Crash::Here | Crash::UndoHere => loose(),
            Crash::There | Crash::UndoThere | Crash::Copy => Template {
                action: if matches!(kind, Crash::Copy) {
                    Action::Copy
                } else {
                    Action::Move
                },
                place: Place::Folder(there.path().to_owned()),
                ..albums()
            },
        };
        let mut work = scene.plan(&template).work().unwrap();
        if matches!(kind, Crash::UndoHere | Crash::UndoThere) {
            let renames = Renames::new(notes.path());
            carry_out(&renames, &work);
            work = renames.undo(|_| Ok(None)).unwrap().0;
        }
        let before = [tree(scene.dir.path()), tree(there.path())];
        Self {
            scene,
            there,
            notes,
            work,
            before,
        }
    }

    fn now(&self) -> [Tree; 2] {
        [tree(self.scene.dir.path()), tree(self.there.path())]
    }

    fn run(&self) {
        carry_out(&Renames::new(self.notes.path()), &self.work);
    }

    fn recover(&self) {
        let renames = Renames::new(self.notes.path());
        match renames.recover().unwrap() {
            Recovered::Nothing => {}
            Recovered::PutBack(lost) => assert_eq!(lost, [""; 0].map(PathBuf::from)),
            Recovered::Finished(done) => renames.close(*done).unwrap(),
        }
    }
}

#[test]
fn a_crash_at_any_point_leaves_the_whole_disc_in_one_place() {
    let crash_twice = |kind| {
        // What there is once it has happened.
        let done = Crashing::new(kind);
        done.run();
        let after = done.now();
        assert_ne!(after, done.before, "{kind:?}");
        for first in 0.. {
            for second in 0.. {
                let scene = Crashing::new(kind);
                let whole = |scene: &Crashing| {
                    let now = scene.now();
                    assert!(
                        now == scene.before || now == after,
                        "{kind:?} {first} {second}"
                    );
                    let pending = scene.notes.path().join("rename-pending.txt");
                    assert!(!pending.exists(), "{kind:?} {first} {second}");
                };
                if crash_after(first, || scene.run()).is_some() {
                    whole(&scene);
                    assert!(first > 10, "{kind:?}");
                    return;
                }
                // The app can crash again while it recovers.
                let recovered = crash_after(second, || scene.recover());
                scene.recover();
                whole(&scene);
                if recovered.is_some() {
                    break;
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for kind in [
            Crash::Here,
            Crash::There,
            Crash::Copy,
            Crash::UndoHere,
            Crash::UndoThere,
        ] {
            scope.spawn(move || crash_twice(kind));
        }
    });
}

#[test]
fn the_name_of_a_disc_follows_the_rules_for_folders() {
    let tags = |title| [(Field::Title, title)];
    // A folder cannot end with a period on Windows, but a file name has its extension there.
    let scene = dvd(Scene::new(), "Music/New/live", &tags("Live at M.I.T."))
        .tagged("Music/New/song.flac", &tags("Live at M.I.T."));
    let plan = scene.plan(&loose());
    let names: Vec<_> = plan.songs.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(names, ["Live at M.I.T_", "Live at M.I.T..flac"]);
    assert_eq!(plan.errors(), 0, "{:?}", plan.songs);

    // The name of its file is that of its folder, all of it.
    let by_folder = Template {
        file: vec![Part::text("The "), Part::value(Value::FileName)],
        ..loose()
    };
    let scene = dvd(Scene::new(), "Music/New/vol. 2", &[]);
    let plan = scene.plan(&by_folder);
    assert_eq!(plan.songs[0].name, "The vol. 2");
    // Without a name, it is in the way like any file.
    let plan = scene.plan(&loose());
    let empty = "The new name is empty, as the file has no Artist or Title.";
    assert_eq!(plan.songs[0].errors, [empty]);
    // The library has the path of a disc from its library folder, which can be the disc.
    let mut scene = dvd(Scene::new(), "Music", &[]);
    scene.songs[0].entry.path = PathBuf::from("VIDEO_TS/VIDEO_TS.IFO");
    let copied = Template {
        place: Place::Folder(scene.at("Downloads")),
        action: Action::Copy,
        ..by_folder.clone()
    };
    assert_eq!(scene.plan(&copied).songs[0].name, "The Music");

    // Only other capitals.
    let scene = dvd(Scene::new(), "Music/New/live", &tags("Live"));
    let before = tree(scene.dir.path());
    let plan = scene.plan(&loose());
    assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
    run(plan);
    let after = moved(&before, "Music/New/live", "Music/New/Live");
    assert_eq!(tree(scene.dir.path()), after);
}

#[cfg(not(windows))]
#[test]
fn the_longest_path_in_a_disc_counts() {
    let scene = dvd(Scene::new(), "Music/New/live", LIVE);
    // Nearly as long as a path can be.
    let room = LONGEST_PATH - scene.at("Music/New/live").as_os_str().len() - 50;
    let deep = vec!["d".repeat(199); room / 200].join("/");
    let scene = scene.file(&format!("Music/New/live/{deep}/notes.txt"), "");
    let name = |length: usize| Template {
        file: vec![Part::text("n".repeat(length))],
        ..loose()
    };
    let plan = scene.plan(&name(4));
    assert_eq!(
        (plan.changed(), plan.errors()),
        (1, 0),
        "{:?}",
        plan.songs[0].errors
    );
    let plan = scene.plan(&name(250));
    assert_eq!(plan.songs[0].errors, ["Its new path would be too long."]);
}

#[test]
fn a_disc_needs_a_name_that_nothing_else_has() {
    let titled = |title| [(Field::Title, title)];
    let scene = dvd(Scene::new(), "Music/New/one", &titled("Taken"));
    let scene = dvd(scene, "Music/New/two", &titled("Same"));
    let scene = dvd(scene, "Music/New/three", &titled("Same"));
    let scene = dvd(scene, "Music/New/four", &titled("File"))
        .file("Music/New/Taken/notes.txt", "")
        .file("Music/New/file", "");
    let plan = scene.plan(&loose());
    let errors: Vec<_> = plan.songs.iter().map(|row| row.errors.join(" ")).collect();
    let expected = [
        "There is a folder with this name already.",
        "New/three would get the same name.",
        "New/two would get the same name.",
        "There is a file with this name already.",
    ];
    assert_eq!(errors.iter().map(slashes).collect::<Vec<_>>(), expected);

    // A file leaves its name to a file, but not to a disc, whose folder would be made before then.
    let scene = dvd(Scene::new(), "Music/New/one", &titled("song.flac"))
        .tagged("Music/New/song.flac", &titled("Other"))
        .tagged("Music/New/track.flac", &titled("one"));
    let plan = scene.plan(&loose());
    let errors: Vec<_> = plan.songs.iter().map(|row| row.errors.join(" ")).collect();
    let file = "There is a file with this name already.";
    assert_eq!(errors, [file, "", ""]);
    let named = Template {
        file: vec![Part::value(Value::Tag(Field::Title)), Part::text("x")],
        ..loose()
    };
    // The folder that a disc leaves is no name for a file either, as it goes at the very end.
    let scene = dvd(Scene::new(), "Music/New/onex.flac", &titled("two"))
        .tagged("Music/New/track.flac", &titled("one"));
    let plan = scene.plan(&named);
    let errors: Vec<_> = plan.songs.iter().map(|row| row.errors.join(" ")).collect();
    assert_eq!(errors, ["", "There is a folder with this name already."]);
}

#[test]
fn discs_take_the_names_of_each_other() {
    let titled = |title| [(Field::Title, title)];
    let scene = dvd(Scene::new(), "Music/New/one", &titled("two"));
    let scene = dvd(scene, "Music/New/two", &titled("one")).file("Music/New/two/more.txt", "more");
    // The folder without files of one is where the other has a folder in it.
    fs::create_dir(scene.at("Music/New/one/AUDIO_TS/sub")).unwrap();
    let before = tree(scene.dir.path());
    let plan = scene.plan(&loose());
    assert_eq!((plan.changed(), plan.errors()), (2, 0), "{:?}", plan.songs);
    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    carry_out(&renames, &plan.work().unwrap());
    let after = moved(&before, "Music/New/one", "Music/New/2");
    let after = moved(&after, "Music/New/two", "Music/New/one");
    assert_eq!(
        tree(scene.dir.path()),
        moved(&after, "Music/New/2", "Music/New/two")
    );
    undo(&renames);
    assert_eq!(tree(scene.dir.path()), before);
}

/// The folders of **Albums** can be the path that the disc has now.
#[test]
fn a_disc_goes_into_a_folder_in_its_own_old_one() {
    let old = "Music/Ada Fern/Paper Lanterns (2019)";
    let scene = dvd(Scene::new(), old, LIVE);
    let before = tree(scene.dir.path());
    let plan = scene.plan(&albums());
    let new = format!("{old}/{NAME}");
    assert_eq!(scene.paths(&plan), [vec![new.clone()], vec![]]);
    assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    carry_out(&renames, &plan.work().unwrap());
    // Its old folder is the one of the album now, and has nothing but the disc.
    let mut after = moved(&before, old, &new);
    after.insert(old.to_owned(), None);
    assert_eq!(tree(scene.dir.path()), after);

    // It has its name then, and the template leaves it there.
    let mut scene = scene;
    let index = scene.at(&format!("{new}/VIDEO_TS/VIDEO_TS.IFO"));
    scene.songs[0].entry.stamp = Some(Stamp::of(&index).unwrap());
    scene.songs[0].entry.path.clone_from(&index);
    scene.songs[0].path = index;
    let plan = scene.plan(&albums());
    assert_eq!((plan.changed(), plan.errors()), (0, 0), "{:?}", plan.songs);
    undo(&renames);
    assert_eq!(tree(scene.dir.path()), before);
}

#[test]
fn nothing_goes_into_a_disc_that_moves() {
    let levels = Template {
        folders: [Field::AlbumArtist, Field::Album]
            .map(|field| vec![Part::value(Value::Tag(field))])
            .into(),
        file: vec![Part::value(Value::Tag(Field::Title))],
        ..albums()
    };
    let artist = (Field::AlbumArtist, "Ada Fern");
    let scene = dvd(
        Scene::new(),
        "Music/New/live",
        &[artist, (Field::Title, "Live")],
    )
    .tagged(
        "Music/New/song.flac",
        &[artist, (Field::Album, "Live"), (Field::Title, "Song")],
    );
    let plan = scene.plan(&levels);
    let [songs, _] = scene.paths(&plan);
    assert_eq!(
        songs,
        ["Music/Ada Fern/Live", "Music/Ada Fern/Live/Song.flac"]
    );
    let inside = "It would be in the folder of the disc Live, which moves as a whole.";
    assert_eq!(plan.songs[1].errors, [inside]);
    assert_eq!(plan.errors(), 1);
}

#[test]
fn a_folder_with_more_than_a_disc_stays() {
    let stays = |more: &dyn Fn(Scene) -> Scene, why: &str| {
        for template in [loose(), albums()] {
            let scene = more(dvd(Scene::new(), "Music/New/live", LIVE));
            let before = scene.all();
            let plan = scene.plan(&template);
            let [songs, _] = scene.paths(&plan);
            assert_eq!(songs[0], "none");
            let warning = format!("The disc live stays as it is, as {why}.");
            assert_eq!(warnings(&plan, 0), [warning]);
            assert_eq!(plan.errors(), 0, "{:?}", plan.songs);
            if let Ok(work) = plan.work() {
                carry_out(&Renames::new(tempfile::tempdir().unwrap().path()), &work);
            }
            let discs = |all: Vec<String>| -> Vec<String> {
                let of_disc = all.into_iter().filter(|path| path.contains("_TS"));
                of_disc.collect()
            };
            assert_eq!(discs(scene.all()), discs(before));
        }
    };
    let media = "its folder also has other audio or video files";
    stays(
        &|scene| scene.file("Music/New/live/Extras/Interview.mkv", ""),
        media,
    );
    // The library lists a song in any folder but the one with the videos.
    stays(
        &|scene| scene.file("Music/New/live/AUDIO_TS/bonus.flac", ""),
        media,
    );
    stays(
        &|scene| scene.file("Music/New/live/VTS_02_1.VOB", ""),
        media,
    );
    // The song goes, and the disc beside it stays.
    let song = |scene: Scene| scene.song("Music/New/live/01.flac", LANTERNS, ["", "1", "Song"]);
    stays(&song, media);
    let disc = "its folder has another disc in it";
    stays(
        &|scene| scene.file("Music/New/live/Extras/BDMV/index.bdmv", ""),
        disc,
    );
    stays(&|scene| scene.file("Music/New/live/VIDEO_TS.IFO", ""), disc);
    let linked = |scene: Scene| {
        symlink("notes.txt", scene.at("Music/New/live/Extras/link.txt")).unwrap();
        scene
    };
    stays(&linked, "it has a link in it");
    for extension in ["tmp", "lock"] {
        let name = format!("~media-organizer-aB12F56789abcdef.{extension}");
        let path = Path::new("Extras").join(&name);
        stays(
            &|scene| scene.file(&format!("Music/New/live/Extras/{name}"), ""),
            &format!(
                "its folder contains {} from an unfinished copy",
                path.display()
            ),
        );
    }
}

#[test]
fn a_dvd_without_a_folder_for_its_files_goes_by_the_folder_that_has_them() {
    let scene = Scene::new()
        .tagged("Music/New/flat/VIDEO_TS.IFO", LIVE)
        .file("Music/New/flat/VTS_01_1.VOB", "video")
        .file("Music/New/flat/cover.jpg", "cover")
        // A part of it that is selected by itself never leaves it.
        .tagged("Music/New/flat/VTS_01_2.VOB", LIVE);
    let before = tree(scene.dir.path());
    let plan = scene.plan(&loose());
    let [songs, _] = scene.paths(&plan);
    assert_eq!(songs, [format!("Music/New/{NAME}"), "none".to_owned()]);
    let part = "It is a part of the disc flat, which only moves as a whole.";
    assert_eq!(warnings(&plan, 1), [part]);
    run(plan);
    let after = moved(&before, "Music/New/flat", &format!("Music/New/{NAME}"));
    assert_eq!(tree(scene.dir.path()), after);
}

#[test]
fn a_disc_that_cannot_leave_its_folder_is_copied() {
    // The library folder itself is the disc.
    let scene = dvd(Scene::new(), "Music", LIVE);
    let before = tree(scene.dir.path());
    let stays = "Its folder stays where it is, as a library folder or the folder in view does. So \
                 it can only be copied.";
    for template in [loose(), albums()] {
        let plan = scene.plan(&template);
        assert_eq!(plan.songs[0].errors, [stays]);
    }
    let into = |scene: &Scene| Template {
        place: Place::Folder(scene.at("Downloads")),
        ..albums()
    };
    let plan = scene.plan(&into(&scene));
    let errors = &plan.songs[0].errors;
    assert_eq!(
        (plan.action(), plan.errors()),
        (Action::Copy, 0),
        "{errors:?}"
    );
    assert!(plan.emptied.is_empty(), "the disc stays where it is");
    run(plan);
    let now = tree(scene.dir.path());
    let copy = format!("Downloads/Ada Fern/Paper Lanterns (2019)/{NAME}");
    assert_eq!(only(&now, &copy), only(&before, "Music"));
    assert_eq!(only(&now, "Music"), only(&before, "Music"));

    // A folder in it that cannot be changed keeps its files.
    let scene = dvd(Scene::new(), "Music/New/live", LIVE);
    let folder = scene.at("Music/New/live/VIDEO_TS");
    let locked = Locked::unchanged(&folder);
    let for_all = fs::write(folder.join("new"), "").is_ok();
    let plans = [loose(), into(&scene)].map(|template| scene.plan(&template));
    drop(locked);
    if for_all {
        // The tests run as root.
        return;
    }
    let denied = "You are not allowed to change the folder VIDEO_TS in it.";
    assert_eq!(plans[0].songs[0].errors, [denied]);
    assert_eq!((plans[1].action(), plans[1].errors()), (Action::Copy, 0));
}

#[test]
fn a_playlist_beside_a_disc_gets_its_new_path() {
    let list = "live/VIDEO_TS/VIDEO_TS.IFO\nother.flac\n";
    let scene = dvd(Scene::new(), "Music/New/live", LIVE).file("Music/New/all.m3u", list);
    let plan = scene.plan(&loose());
    assert_eq!(scene.paths(&plan)[1], ["Music/New/all.m3u"]);
    assert!(plan.others[0].follows());
    run(plan);
    let now = fs::read_to_string(scene.at("Music/New/all.m3u")).unwrap();
    assert_eq!(now, format!("{NAME}/VIDEO_TS/VIDEO_TS.IFO\nother.flac\n"));
}

/// Undo of a copy deletes the copy of a disc as a whole, or leaves all of it.
#[test]
fn the_copy_of_a_disc_stays_as_a_whole_if_a_part_of_it_has_to() {
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum Since {
        Nothing,
        Retitled,
        Changed,
        Gone,
        Original,
    }
    for since in [
        Since::Nothing,
        Since::Retitled,
        Since::Changed,
        Since::Gone,
        Since::Original,
    ] {
        let scene = dvd(Scene::new(), "Downloads/live", LIVE);
        let start = tree(scene.dir.path());
        let template = Template {
            action: Action::Copy,
            place: Place::Folder(scene.at("Music")),
            ..albums()
        };
        let plan = scene.plan(&template);
        assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
        let notes = tempfile::tempdir().unwrap();
        let renames = Renames::new(notes.path());
        carry_out(&renames, &plan.work().unwrap());
        let copy = format!("Music/Ada Fern/Paper Lanterns (2019)/{NAME}");
        let index = scene.at(&format!("{copy}/VIDEO_TS/VIDEO_TS.IFO"));
        let video = "VIDEO_TS/VTS_01_1.VOB";
        let (other, gone) = ("another video", format!("{copy}/cover.jpg"));
        match since {
            Since::Nothing | Since::Retitled => {}
            Since::Changed => fs::write(scene.at(&format!("{copy}/{video}")), other).unwrap(),
            Since::Gone => fs::remove_file(scene.at(&gone)).unwrap(),
            Since::Original => {
                fs::write(scene.at(&format!("Downloads/live/{video}")), other).unwrap();
            }
        }
        let now = tree(scene.dir.path());
        // The library has another title for the copy by now.
        let title = KeptValue {
            values: vec!["Lisbon".to_owned()],
            in_file: Vec::new(),
        };
        let retitled = Kept::from_iter([(Field::Title, title)]);
        let kept = |path: &Path| {
            let own = since == Since::Retitled && path == index;
            Ok(Some(if own {
                retitled.clone()
            } else {
                Kept::default()
            }))
        };
        let (work, notes) = renames.undo(kept).unwrap();
        carry_out(&renames, &work);
        let after = tree(scene.dir.path());
        if since == Since::Nothing {
            assert_eq!((after, notes), (start, Vec::new()));
            continue;
        }
        // One reason for the disc, and nothing of the copy is deleted.
        let why = match since {
            Since::Original => "is not the same as it was when it was copied.",
            _ => "has changed since it was made, so all of it stays.",
        };
        assert_eq!(notes.len(), 1, "{since:?} {notes:?}");
        let note = &notes[0];
        assert!(
            note.starts_with("The copy of the disc at ") && note.ends_with(why),
            "{since:?} {note}"
        );
        assert_eq!(after, now, "{since:?}");
    }
}

/// The files of a disc are listed for the preview. One that comes later would stay behind.
#[test]
fn a_disc_that_changed_since_the_preview_is_not_renamed() {
    let scene = dvd(Scene::new(), "Music/New/live", LIVE);
    let plan = scene.plan(&loose());
    assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
    fs::write(scene.at("Music/New/live/VIDEO_TS/VTS_01_2.VOB"), "more").unwrap();
    let before = tree(scene.dir.path());
    let changed = "The disc live or its new place is not as it was when this preview was made. \
                   Nothing was renamed.";
    let refused = Refused::Outdated(changed.to_owned());
    assert_eq!(plan.work().unwrap_err(), refused);
    assert_eq!(tree(scene.dir.path()), before);

    // Nor if something has taken its new place since.
    let plan = scene.plan(&loose());
    assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
    fs::create_dir(scene.at(&format!("Music/New/{NAME}"))).unwrap();
    assert_eq!(plan.work().unwrap_err(), refused);
    let taken = "There is a folder with this name already.";
    assert_eq!(scene.plan(&loose()).songs[0].errors, [taken]);

    // A plan that was not ready has nothing to say.
    assert_eq!(scene.plan(&loose()).work().unwrap_err(), Refused::NotReady);
}

/// The preview is of one folder. Another one that has its path by now is another disc, also with
/// the same names in it.
#[test]
fn another_disc_in_the_place_of_the_previewed_one_is_not_renamed() {
    for linked in [false, true] {
        let scene = dvd(Scene::new(), "Music/New/live", LIVE);
        let plan = scene.plan(&loose());
        assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
        let (live, away) = (scene.at("Music/New/live"), scene.at("Elsewhere"));
        fs::rename(&live, &away).unwrap();
        if linked {
            // The same folder, but it is not at this place any more. Windows does not let everyone
            // make a link.
            if symlink(&away, &live).is_err() {
                continue;
            }
        } else {
            for (path, text) in only(&tree(scene.dir.path()), "Elsewhere") {
                let path = live.join(path);
                match text {
                    Some(_) => fs::write(path, "of another disc").unwrap(),
                    None => fs::create_dir_all(path).unwrap(),
                }
            }
        }
        let before = tree(scene.dir.path());
        let changed = "The disc live or its new place is not as it was when this preview was \
                       made. Nothing was renamed.";
        let refused = Refused::Outdated(changed.to_owned());
        assert_eq!(plan.work().unwrap_err(), refused, "{linked}");
        assert_eq!(tree(scene.dir.path()), before);
    }
}

/// A disc never goes into a folder that is there, or it would be one with what that has.
#[test]
fn a_disc_does_not_become_one_with_a_folder_that_is_there() {
    let titled = |title| [(Field::Title, title)];
    // Where capitals tell names apart, `Live` is another folder than `live`.
    let scene = dvd(Scene::new(), "Music/New/live", &titled("Live"));
    let apart = fs::create_dir(scene.at("Music/New/Live")).is_ok();
    let plan = scene.plan(&loose());
    let taken = "There is a folder with this name already.";
    if apart {
        assert_eq!(plan.songs[0].errors, [taken]);
    } else {
        assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
    }

    // It does not go back to where another disc is by now.
    let scene = dvd(Scene::new(), "Music/New/live", LIVE);
    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    carry_out(&renames, &scene.plan(&loose()).work().unwrap());
    let scene = scene.file("Music/New/live/BDMV/index.bdmv", "another disc");
    let before = tree(scene.dir.path());
    let reasons = renames.undo(|_| Ok(None)).unwrap_err();
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    let reason = &reasons[0];
    assert!(
        reason.starts_with("There is something else at ") && reason.ends_with("live by now."),
        "{reason}"
    );
    assert_eq!(tree(scene.dir.path()), before);
}

/// What counts for the way back is what the old folder has once the files of the rename have left
/// it.
#[test]
fn a_disc_goes_back_unless_something_else_is_in_its_old_folder() {
    let levels = Template {
        folders: [Field::AlbumArtist, Field::Album]
            .map(|field| vec![Part::value(Value::Tag(field))])
            .into(),
        file: vec![Part::value(Value::Tag(Field::Title))],
        ..albums()
    };
    let artist = (Field::AlbumArtist, "Ada Fern");
    let tags = |album, title| [artist, (Field::Album, album), (Field::Title, title)];
    let carried = |scene: &Scene, template: &Template| {
        let plan = scene.plan(template);
        assert_eq!(plan.errors(), 0, "{:?}", plan.songs);
        let notes = tempfile::tempdir().unwrap();
        let renames = Renames::new(notes.path());
        carry_out(&renames, &plan.work().unwrap());
        (renames, notes)
    };

    // A song of the same rename is in the old folder of the disc now.
    let old = "Music/Ada Fern/Songs";
    let scene = dvd(Scene::new(), old, &tags("Live", "Lisbon"))
        .tagged("Music/New/song.flac", &tags("Songs", "Song"));
    let before = tree(scene.dir.path());
    let (renames, _notes) = carried(&scene, &levels);
    assert!(scene.at("Music/Ada Fern/Songs/Song.flac").exists());
    assert!(scene.at("Music/Ada Fern/Live/Lisbon/cover.jpg").exists());
    undo(&renames);
    assert_eq!(tree(scene.dir.path()), before);

    // The old folder is there, as it could not be removed, and has only folders without files.
    let scene = dvd(Scene::new(), old, &tags("Live", "Lisbon"));
    let before = tree(scene.dir.path());
    let (renames, _notes) = carried(&scene, &levels);
    fs::create_dir_all(scene.at(old).join("AUDIO_TS/empty")).unwrap();
    undo(&renames);
    let mut after = before;
    after.insert(format!("{old}/AUDIO_TS/empty"), None);
    assert_eq!(tree(scene.dir.path()), after);

    // The disc went into a folder in its old one, which has another disc as well by now.
    let old = "Music/Ada Fern/Paper Lanterns (2019)";
    let scene = dvd(Scene::new(), old, LIVE);
    let (renames, _notes) = carried(&scene, &albums());
    let scene = scene.file(&format!("{old}/BDMV/index.bdmv"), "another disc");
    let before = tree(scene.dir.path());
    let reasons = renames.undo(|_| Ok(None)).unwrap_err();
    assert_eq!(reasons.len(), 1, "{reasons:?}");
    let reason = &reasons[0];
    assert!(
        reason.starts_with("There is something else at ") && reason.ends_with("(2019) by now."),
        "{reason}"
    );
    assert_eq!(tree(scene.dir.path()), before);
}

/// The notes of a rename say which folders are discs. The paths cannot: a DVD without a folder for
/// its files can be in a folder with the name of that folder.
#[test]
fn the_copy_of_a_dvd_in_a_folder_called_video_ts_stays_whole() {
    let scene = Scene::new()
        .tagged("Downloads/flat/VIDEO_TS.IFO", LIVE)
        .file("Downloads/flat/VTS_01_1.VOB", "video")
        .file("Downloads/flat/cover.jpg", "cover");
    let template = Template {
        action: Action::Copy,
        place: Place::Folder(scene.at("Music")),
        folders: Vec::new(),
        file: vec![Part::text("VIDEO_TS")],
        ..albums()
    };
    let plan = scene.plan(&template);
    assert_eq!(scene.paths(&plan)[0], ["Music/VIDEO_TS"]);
    assert_eq!((plan.changed(), plan.errors()), (1, 0), "{:?}", plan.songs);
    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    carry_out(&renames, &plan.work().unwrap());
    let now = tree(scene.dir.path());
    assert_eq!(only(&now, "Music/VIDEO_TS"), only(&now, "Downloads/flat"));

    // The library has another title for the copy by now.
    let title = KeptValue {
        values: vec!["Lisbon".to_owned()],
        in_file: Vec::new(),
    };
    let retitled = Kept::from_iter([(Field::Title, title)]);
    let index = scene.at("Music/VIDEO_TS/VIDEO_TS.IFO");
    let kept = |path: &Path| {
        Ok(Some(if path == index {
            retitled.clone()
        } else {
            Kept::default()
        }))
    };
    let (work, notes) = renames.undo(kept).unwrap();
    carry_out(&renames, &work);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].ends_with("has changed since it was made, so all of it stays."));
    assert_eq!(tree(scene.dir.path()), now);
}

/// An original can be gone when the app goes on with the undo of a copy after a crash. The copy of
/// the disc stays whole then, unless a file of it was deleted before the crash.
#[test]
fn the_copy_of_a_disc_stays_whole_if_an_original_is_gone_after_a_crash() {
    // How many files the copy has, also under the names that they have before they are deleted.
    let files = |scene: &Scene| {
        let all = tree(scene.dir.path());
        only(&all, "Music").values().flatten().count()
    };
    let mut kept_whole = 0;
    for first in 0.. {
        let scene = dvd(Scene::new(), "Downloads/live", LIVE);
        let template = Template {
            action: Action::Copy,
            place: Place::Folder(scene.at("Music")),
            ..albums()
        };
        let notes = tempfile::tempdir().unwrap();
        let renames = Renames::new(notes.path());
        carry_out(&renames, &scene.plan(&template).work().unwrap());
        let copy = tree(&scene.at("Music"));
        let (work, said) = renames.undo(|_| Ok(Some(Kept::default()))).unwrap();
        assert_eq!(said, [""; 0]);
        if crash_after(first, || carry_out(&renames, &work)).is_some() {
            assert!(kept_whole > 0, "No crash was after the point of no return");
            assert_eq!(tree(&scene.at("Music")), Tree::new());
            break;
        }
        let deleted = files(&scene) < 4;
        fs::remove_file(scene.at("Downloads/live/Extras/notes.txt")).unwrap();
        match Renames::new(notes.path()).recover().unwrap() {
            Recovered::Nothing => {}
            Recovered::PutBack(lost) => assert_eq!(lost, [""; 0].map(PathBuf::from)),
            Recovered::Finished(done) => {
                renames.close(*done).unwrap();
                kept_whole += usize::from(!deleted);
            }
        }
        if !deleted {
            assert_eq!(tree(&scene.at("Music")), copy, "{first}");
        }
    }
}

/// A library folder can be given through a link to the folder of a disc, which then has to stay.
#[test]
fn a_disc_that_a_library_folder_leads_to_stays() {
    let scene = dvd(Scene::new(), "Downloads/live", LIVE);
    let link = scene.at("Music/linked");
    symlink(scene.at("Downloads/live"), &link).unwrap();
    let shared = [link.clone()].into_iter().collect();
    let mut selection = Selection::new(scene.songs.clone(), Custom::default(), shared, vec![link]);
    let plan = selection.plan(&loose(), &Replacements::default());
    let stays = "Its folder stays where it is, as a library folder or the folder in view does. So \
                 it can only be copied.";
    assert_eq!(plan.songs[0].errors, [stays]);
}

/// The other files of an album do not go into the folder that a disc gets.
#[test]
fn other_files_stay_out_of_the_folder_of_a_disc() {
    let by_title = Template {
        file: vec![Part::value(Value::Tag(Field::Title))],
        ..albums()
    };
    let scans = [&LIVE[..4], &[(Field::Title, "Scans")]].concat();
    let scene = dvd(Scene::new(), "Music/New/live", &scans)
        .tagged(
            "Music/New/x/01.flac",
            &[&scans[..4], &[(Field::Title, "Song")]].concat(),
        )
        .file("Music/New/x/Scans/other.jpg", "scan");
    let plan = scene.plan(&by_title);
    let album = "Music/Ada Fern/Paper Lanterns (2019)";
    let [songs, others] = scene.paths(&plan);
    assert_eq!(
        songs,
        [format!("{album}/Scans"), format!("{album}/Song.flac")]
    );
    assert_eq!(others, [""; 0]);
    let left = "other.jpg stays in New/x/Scans, as it would be in the folder of a disc, which \
                moves as a whole.";
    assert_eq!(warnings(&plan, 1), [left]);
    assert_eq!(plan.errors(), 0, "{:?}", plan.songs);
}

/// A DVD in a drive is a drive itself, so it can only be copied, with all that is on it.
///
/// `DISC` is the folder where it is mounted. `tools/dev/drives/discs.py` puts `tests/discs/dvd.iso`
/// into the drive of a virtual machine, where `udisksctl mount -b /dev/sr0` mounts it.
#[test]
#[ignore = "it needs a DVD in a drive"]
fn a_disc_in_a_drive_is_copied_whole() {
    let disc = PathBuf::from(std::env::var_os("DISC").expect("the folder of the disc"));
    let index = disc.join("VIDEO_TS/VIDEO_TS.IFO");
    let mut scene = Scene::new().tagged("Downloads/x.flac", LIVE);
    let song = &mut scene.songs[0];
    song.entry.stamp = Some(Stamp::of(&index).unwrap());
    song.entry.path.clone_from(&index);
    (song.path, song.base) = (index, disc.clone());
    let plan = |template: &Template| {
        // The folder in view is the disc.
        let shared = [scene.at("Music"), disc.clone()].into_iter().collect();
        let library = vec![scene.at("Music")];
        let mut selection = Selection::new(scene.songs.clone(), Custom::default(), shared, library);
        selection.plan(template, &Replacements::default())
    };
    let drive = "Its folder is a drive, so it can only be copied.";
    assert_eq!(plan(&loose()).songs[0].errors[0], drive);
    let into = Template {
        place: Place::Folder(scene.at("Music")),
        ..albums()
    };
    let plan = plan(&into);
    let errors = &plan.songs[0].errors;
    assert_eq!(
        (plan.action(), plan.errors()),
        (Action::Copy, 0),
        "{errors:?}"
    );
    run(plan);
    let copy = scene.at(&format!("Music/Ada Fern/Paper Lanterns (2019)/{NAME}"));
    let mut files = 0;
    let mut pending = vec![PathBuf::new()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(disc.join(&folder)).unwrap() {
            let path = folder.join(entry.unwrap().file_name());
            if disc.join(&path).is_dir() {
                assert!(copy.join(&path).is_dir(), "{}", path.display());
                pending.push(path);
            } else {
                let read = |folder: &Path| fs::read(folder.join(&path)).unwrap();
                assert!(read(&disc) == read(&copy), "{}", path.display());
                files += 1;
            }
        }
    }
    assert!(files > 3, "{files}");
}
