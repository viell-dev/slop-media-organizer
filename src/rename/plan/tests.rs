//! What templates do with files in folders of their own.

use std::{fs, sync::atomic::AtomicBool};

use tempfile::TempDir;

use super::*;

mod discs;
use crate::{
    library::{FileId, RootId},
    rename::{Condition, Control, Part, Renames, Test},
    tags::{Field, Format, Location, TagKind, Tags},
    testing::{Locked, native, slashes, symlink},
};

const LANTERNS: &[(Field, &str)] = &[
    (Field::Artist, "Ada Fern"),
    (Field::AlbumArtist, "Ada Fern"),
    (Field::Album, "Paper Lanterns"),
    (Field::ReleaseDate, "2019-05-03"),
    (Field::DiscTotal, "2"),
];
const SEASON: &[(Field, &str)] = &[
    (Field::Artist, "The Quiet Hours"),
    (Field::AlbumArtist, "The Quiet Hours"),
    (Field::Album, "Low Season"),
    (Field::ReleaseDate, "2021"),
    (Field::DiscTotal, "1"),
];

/// Files in a library folder and in another one.
struct Scene {
    dir: TempDir,
    songs: Vec<Song>,
}

impl Scene {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["Music", "Downloads"] {
            fs::create_dir(dir.path().join(folder)).unwrap();
        }
        let songs = Vec::new();
        Self { dir, songs }
    }

    fn at(&self, path: &str) -> PathBuf {
        native(&self.dir.path().join(path))
    }

    /// Add a file that is not selected.
    fn file(self, path: &str, text: &str) -> Self {
        let path = self.at(path);
        fs::create_dir_all(parent(&path)).unwrap();
        fs::write(path, text).unwrap();
        self
    }

    /// Add a selected file, given its disc, track and title.
    fn song(self, path: &str, tags: &[(Field, &str)], own: [&str; 3]) -> Self {
        let own = [Field::DiscNumber, Field::TrackNumber, Field::Title]
            .into_iter()
            .zip(own)
            .filter(|(_, value)| !value.is_empty());
        let tags: Vec<_> = tags.iter().copied().chain(own).collect();
        self.tagged(path, &tags)
    }

    fn tagged(self, path: &str, tags: &[(Field, &str)]) -> Self {
        let mut scene = self.file(path, path);
        let custom = Custom::default();
        let items = tags.iter().map(|&(field, value)| {
            let mut keys = custom.keys(field);
            let key = keys.find(|key| key.location == Location::Vorbis);
            (key.unwrap().name.clone(), value.to_owned())
        });
        let format = match Path::new(path).extension().and_then(|own| own.to_str()) {
            Some("mp3") => Format::Mp3,
            Some("m4b" | "mp4") => Format::M4a,
            _ => Format::Flac,
        };
        let info = Info {
            format,
            duration_ms: 0,
            bitrate_kbps: Some(877),
            sample_rate: Some(44_100),
            channels: Some(2),
            resolution: None,
            size: 1,
            tags: Tags::from_iter([(TagKind::Vorbis, items.collect())]),
            sheet: None,
        };
        let base = path.split('/').next().unwrap();
        let path = scene.at(path);
        scene.songs.push(Song {
            entry: Entry {
                id: FileId(1),
                root: RootId(1),
                path: path.clone(),
                stamp: Some(Stamp::of(&path).unwrap()),
                content: Known::Readable(Arc::new(info)),
                kept: Kept::default(),
                presence: Presence::Found,
                within: None,
            },
            path,
            base: scene.at(base),
            in_library: base == "Music",
        });
        scene
    }

    fn plan(&self, template: &Template) -> Plan {
        let shared = ["", "Music", "Downloads"].map(|folder| self.at(folder));
        let shared = shared.into_iter().collect();
        let library = vec![self.at("Music")];
        let mut selection = Selection::new(self.songs.clone(), Custom::default(), shared, library);
        selection.plan(template, &Replacements::default())
    }

    /// The new paths of the selected files, and those of the others.
    fn paths(&self, plan: &Plan) -> [Vec<String>; 2] {
        [&plan.songs, &plan.others].map(|rows| {
            let paths = rows.iter().map(|row| {
                let to = row.to.as_ref();
                to.map_or_else(|| "none".to_owned(), |to| self.short(to))
            });
            paths.collect()
        })
    }

    fn short(&self, path: &Path) -> String {
        slashes(path.strip_prefix(self.dir.path()).unwrap())
    }

    /// Everything that is there: files, and folders without any.
    fn all(&self) -> Vec<String> {
        let mut all = Vec::new();
        let mut pending = vec![self.dir.path().to_owned()];
        while let Some(folder) = pending.pop() {
            let items: Vec<_> = fs::read_dir(&folder)
                .unwrap()
                .map(|item| item.unwrap().path())
                .collect();
            if items.is_empty() {
                all.push(self.short(&folder) + "/");
            }
            for item in items {
                if item.is_dir() {
                    pending.push(item);
                } else {
                    all.push(self.short(&item));
                }
            }
        }
        all.sort_unstable();
        all
    }
}

/// Carry out a plan.
fn run(plan: Plan) {
    let notes = tempfile::tempdir().unwrap();
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| {},
    };
    let work = plan.work().expect("The plan is ready");
    let renames = Renames::new(notes.path());
    renames
        .close(renames.run(&work, &control).unwrap())
        .unwrap();
}

fn loose() -> Template {
    let [loose, _] = Template::built_in();
    loose
}

fn albums() -> Template {
    let [_, albums] = Template::built_in();
    albums
}

fn two_albums() -> Scene {
    let feat: Vec<_> = [
        &LANTERNS[1..],
        &[(Field::Artist, "Ada Fern feat. Tom Reed")],
    ]
    .concat();
    Scene::new()
        .song(
            "Music/New/paper lanterns/01 Glass Harbor.flac",
            LANTERNS,
            ["1", "1", "Glass Harbor"],
        )
        .song(
            "Music/New/paper lanterns/02 Slow Tide.flac",
            &feat,
            ["1", "2", "Slow Tide"],
        )
        .song(
            "Music/New/paper lanterns/03 Night Ferry.mp3",
            LANTERNS,
            ["2", "1", "Night Ferry"],
        )
        .song(
            "Music/New/quiet/track 1.mp3",
            SEASON,
            ["", "1", "Rain/Slate"],
        )
        .song(
            "Music/New/quiet/track 2.mp3",
            SEASON,
            ["", "2", "What Now?"],
        )
        .file("Music/New/paper lanterns/cover.jpg", "")
        .file("Music/New/paper lanterns/02 Slow Tide.en.lrc", "")
        .file("Music/New/quiet/notes.txt", "")
}

/// The album template only changes capitals. A network drive can still find the files by the old
/// paths, so look at the names in each folder, also after Undo.
#[test]
fn the_capitals_of_a_file_or_folder_can_change_and_change_back() {
    let album = "Music/The Quiet Hours/Low Season (2021)";
    let one = "01. The Quiet Hours - Rain.flac";
    let two = "02. The Quiet Hours - Slate.flac";
    for (old, first, whole) in [
        (album, "01. The Quiet Hours - rain.flac", false),
        ("Music/The Quiet Hours/Low season (2021)", one, false),
        ("Music/The Quiet Hours/low season (2021)", one, true),
        ("Music/The quiet hours/Low Season (2021)", one, true),
    ] {
        let mut scene = Scene::new().song(&format!("{old}/{first}"), SEASON, ["", "1", "Rain"]);
        if whole {
            scene = scene
                .song(&format!("{old}/{two}"), SEASON, ["", "2", "Slate"])
                .file(&format!("{old}/cover.jpg"), "picture");
        }
        let plan = scene.plan(&albums());
        assert_eq!(plan.errors(), 0, "{old}");
        let before = scene.all();
        let after: Vec<_> = before
            .iter()
            .map(|name| name.replace(old, album).replace(first, one))
            .collect();
        let work = plan.work().unwrap();
        let notes = tempfile::tempdir().unwrap();
        let renames = Renames::new(notes.path());
        let control = Control {
            stop: &AtomicBool::new(false),
            progress: &|_| {},
        };
        let run = |work| renames.close(renames.run(work, &control).unwrap()).unwrap();
        // The drive may remember this lookup after the song has a temporary name.
        let _ = scene.at(&format!("{album}/{one}")).symlink_metadata();
        run(&work);
        assert_eq!(scene.all(), after);
        let (undo, warnings) = renames.undo(|_| Ok(None)).unwrap();
        assert_eq!(warnings, [""; 0]);
        let _ = scene.at(&format!("{old}/{first}")).symlink_metadata();
        run(&undo);
        assert_eq!(scene.all(), before);
    }
}

/// On drives where both spellings exist, a file in the other folder stays there even if it
/// appeared after the preview.
#[cfg(not(windows))]
#[test]
fn the_same_name_in_another_folder_with_other_capitals_is_taken() {
    let old = "Music/The Quiet Hours/Low season (2021)";
    let new = "Music/The Quiet Hours/Low Season (2021)";
    let name = "01. The Quiet Hours - Rain.flac";
    let song = format!("{old}/{name}");
    let scene = Scene::new().song(&song, SEASON, ["", "1", "Rain"]);
    if scene.at(new).exists() {
        return;
    }
    fs::create_dir(scene.at(new)).unwrap();
    let work = scene.plan(&albums()).work().unwrap();
    let other = scene.at(&format!("{new}/{name}"));
    fs::write(&other, "other").unwrap();
    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| {},
    };
    assert!(renames.run(&work, &control).is_err());
    assert_eq!(fs::read_to_string(other).unwrap(), "other");
    assert_eq!(fs::read_to_string(scene.at(&song)).unwrap(), song);
}

#[test]
fn whole_albums_take_their_other_files_along() {
    let scene = two_albums().file("Music/New/quiet/Scans/Back/1.png", "");
    let plan = scene.plan(&albums());
    assert_eq!((plan.errors(), plan.warnings(), plan.changed()), (0, 0, 5));
    let lanterns = "Music/Ada Fern/Paper Lanterns (2019)";
    let season = "Music/The Quiet Hours/Low Season (2021)";
    let songs = [
        format!("{lanterns}/1.01. Ada Fern - Glass Harbor.flac"),
        format!("{lanterns}/1.02. Ada Fern feat. Tom Reed - Slow Tide.flac"),
        format!("{lanterns}/2.01. Ada Fern - Night Ferry.mp3"),
        format!("{season}/01. The Quiet Hours - Rain_Slate.mp3"),
        format!("{season}/02. The Quiet Hours - What Now_.mp3"),
    ];
    let others = [
        format!("{lanterns}/1.02. Ada Fern feat. Tom Reed - Slow Tide.en.lrc"),
        format!("{lanterns}/cover.jpg"),
        format!("{season}/Scans/Back/1.png"),
        format!("{season}/notes.txt"),
    ];
    assert_eq!(scene.paths(&plan), [songs.to_vec(), others.to_vec()]);
    // Nothing is left of the old folders, but the library folder stays.
    run(plan);
    let mut all = [&songs[..], &others[..]].concat();
    all.push("Downloads/".to_owned());
    all.sort_unstable();
    assert_eq!(scene.all(), all);

    // Without the other files, their folders stay as well.
    let scene = two_albums();
    let template = Template {
        others: false,
        ..albums()
    };
    let plan = scene.plan(&template);
    assert_eq!(
        scene.paths(&plan)[1].len(),
        1,
        "Lyrics are nothing without their song"
    );
    assert_eq!(plan.warnings(), 0);
    run(plan);
    assert!(scene.at("Music/New/paper lanterns/cover.jpg").exists());
}

/// A Synology drive has thumbnails and the like in `@eaDir`, beside the files that they are of. What
/// a drive keeps of deleted files has nothing to do with the songs.
#[test]
fn what_a_network_drive_keeps_about_files_goes_along_but_deleted_files_stay() {
    let scene = Scene::new()
        .song("Music/New/1.flac", SEASON, ["", "1", "Rain"])
        .file("Music/New/@eaDir/1.flac/SYNOAUDIO_01APIC_03.jpg", "")
        .file("Music/New/Scans/1.png", "")
        .file("Music/New/Scans/@eaDir/1.png/SYNOPHOTO_THUMB_M.jpg", "")
        .file("Music/New/#recycle/Old/cover.jpg", "");
    let plan = scene.plan(&albums());
    assert_eq!((plan.errors(), plan.warnings()), (0, 0));
    run(plan);
    let season = "Music/The Quiet Hours/Low Season (2021)";
    let expected = [
        "Downloads/".to_owned(),
        "Music/New/#recycle/Old/cover.jpg".to_owned(),
        format!("{season}/01. The Quiet Hours - Rain.flac"),
        format!("{season}/@eaDir/1.flac/SYNOAUDIO_01APIC_03.jpg"),
        format!("{season}/Scans/1.png"),
        format!("{season}/Scans/@eaDir/1.png/SYNOPHOTO_THUMB_M.jpg"),
    ];
    assert_eq!(scene.all(), expected);
}

/// New albums leave the folder for them with everything that belongs to them. The folder itself
/// stays.
#[test]
fn the_folder_for_new_files_stays_when_it_is_empty() {
    for name in ["incoming", "Incoming"] {
        let at = |file: &str| format!("Music/{name}/{file}");
        let scene = Scene::new()
            .song(&at("a/b/1.flac"), LANTERNS, ["", "1", "Slow Tide"])
            .song(&at("2.flac"), SEASON, ["", "2", "Rain"])
            .file(&at("a/b/cover.jpg"), "");
        run(scene.plan(&albums()));
        let mut expected = [
            "Downloads/".to_owned(),
            "Music/Ada Fern/Paper Lanterns (2019)/01. Ada Fern - Slow Tide.flac".to_owned(),
            "Music/Ada Fern/Paper Lanterns (2019)/cover.jpg".to_owned(),
            "Music/The Quiet Hours/Low Season (2021)/02. The Quiet Hours - Rain.flac".to_owned(),
            format!("Music/{name}/"),
        ];
        expected.sort_unstable();
        assert_eq!(scene.all(), expected);
    }
    // What is beside loose songs in there can belong to others.
    let scene = Scene::new()
        .song("Music/incoming/1.flac", LANTERNS, ["", "1", "Slow Tide"])
        .file("Music/incoming/notes.txt", "");
    let plan = scene.plan(&albums());
    assert_eq!(scene.paths(&plan)[1], [""; 0]);
    // Any other folder goes, also one with this name that is not at the top.
    let scene = Scene::new().song("Music/a/incoming/1.flac", LANTERNS, ["", "1", "Slow Tide"]);
    run(scene.plan(&albums()));
    assert!(!scene.at("Music/a").exists());
}

#[test]
fn renaming_leaves_files_in_their_folders() {
    let scene = two_albums();
    let plan = scene.plan(&loose());
    let [songs, others] = scene.paths(&plan);
    assert_eq!(
        songs[1],
        "Music/New/paper lanterns/Ada Fern feat. Tom Reed - Slow Tide.flac"
    );
    assert_eq!(
        others,
        ["Music/New/paper lanterns/Ada Fern feat. Tom Reed - Slow Tide.en.lrc"]
    );
    assert_eq!((plan.errors(), plan.warnings()), (0, 0));
    assert_eq!(plan.songs[0].folder, Path::new("New/paper lanterns"));
    run(plan);
    assert!(scene.at("Music/New/paper lanterns/cover.jpg").exists());

    // Windows finds a sheet and the lyrics beside a song whatever case their names have.
    let scene = Scene::new()
        .song("Music/x/Übung 1.flac", SEASON, ["", "1", "Rain"])
        .file("Music/x/ÜBUNG 1.Cue", "FILE \"Übung 1.flac\" WAVE\n")
        .file("Music/x/übung 1.en.lrc", "")
        .file("Music/x/übung 10.lrc", "");
    let [_, others] = scene.paths(&scene.plan(&loose()));
    let along = ["Rain.Cue", "Rain.en.lrc"].map(|name| format!("Music/x/The Quiet Hours - {name}"));
    // Elsewhere, only the name in the sheet follows the song.
    let sheet = "Music/x/ÜBUNG 1.Cue".to_owned();
    let stays = [sheet];
    let expected = if cfg!(windows) { &along[..] } else { &stays };
    assert_eq!(others, expected);

    // Files that have their names already are not counted.
    let scene = Scene::new()
        .song("Music/A - B.flac", &[(Field::Artist, "A")], ["", "", "B"])
        .song("Music/c.flac", &[(Field::Artist, "A")], ["", "", "C"]);
    let plan = scene.plan(&loose());
    assert_eq!((plan.changed(), plan.is_ready()), (1, true));
    run(plan);
    let scene = Scene::new().song("Music/A - B.flac", &[(Field::Artist, "A")], ["", "", "B"]);
    let plan = scene.plan(&loose());
    assert_eq!((plan.changed(), plan.is_ready()), (0, false));
}

#[test]
fn what_a_save_has_replaced_does_not_go_along() {
    let scene = Scene::new()
        .song("Music/New/1.flac", LANTERNS, ["1", "1", "Song"])
        .file("Music/New/1.flac~old-x7Kp2a", "")
        .file("Music/New/~media-organizer-aB12F56789abcdef.tmp", "")
        .file("Music/New/~media-organizer-aB12F56789abcdef.lock", "")
        // Linux names what is still open on a network drive like these.
        .file("Music/New/.__smbfile_silly2", "")
        .file("Music/New/.__smb10D9", "")
        .file("Music/New/.nfs000000000012c5f80000001a", "")
        .file("Music/New/.fuse_hidden0000001200000001", "")
        .file("Music/New/1.flac~old-notes.txt", "");
    for template in [loose(), albums()] {
        let plan = scene.plan(&template);
        assert_eq!((plan.errors(), plan.warnings()), (0, 0));
        let [_, others] = scene.paths(&plan);
        assert_eq!(others.len(), 1);
        assert!(others[0].ends_with("~old-notes.txt"), "{others:?}");
    }
}

#[test]
fn files_that_stay_are_named_with_the_reason() {
    let scene = Scene::new()
        .song("Music/quiet/1.mp3", SEASON, ["", "1", "Rain"])
        .song("Music/quiet/2.mp3", SEASON, ["", "2", "Last Light"])
        .song("Music/Loose/a1.mp3", LANTERNS, ["1", "4", "Northbound"])
        .song("Music/Loose/field.mp3", &[], ["", "", "Field Recording"])
        .file("Music/Loose/cover.jpg", "")
        .file("Music/quiet/cover.jpg", "")
        .file("Music/quiet/3.mp3", "");
    let plan = scene.plan(&albums());
    assert_eq!((plan.errors(), plan.warnings()), (0, 4));
    assert!(plan.is_ready());
    let unselected =
        "cover.jpg stays in quiet, as not all audio and video files of the folder are selected.";
    assert_eq!(plan.songs[1].warnings, [unselected]);
    let scattered = "cover.jpg stays in Loose, as the audio and video files of the folder go to \
                     different folders.";
    assert_eq!(plan.songs[3].warnings, [scattered]);

    // Nothing in the library folder itself belongs to a song there, but for its lyrics.
    let scene = Scene::new()
        .song("Music/a.mp3", SEASON, ["", "1", "Rain"])
        .file("Music/a.lrc", "")
        .file("Music/list.txt", "");
    let plan = scene.plan(&albums());
    assert_eq!((plan.others.len(), plan.warnings()), (1, 0));

    // Neither does another file that is there already get replaced.
    let folder = "Music/The Quiet Hours/Low Season (2021)";
    let scene = Scene::new()
        .song("Music/quiet/1.mp3", SEASON, ["", "1", "Rain"])
        .file("Music/quiet/Cover.jpg", "")
        .file(&format!("{folder}/cover.jpg"), "");
    let plan = scene.plan(&albums());
    let taken = "Cover.jpg stays in quiet, as there is a file with this name already.";
    assert_eq!(plan.songs[0].warnings, [taken]);
    // An album that stays where it is has no reason to say anything.
    let scene = Scene::new()
        .song(&format!("{folder}/1.mp3"), SEASON, ["", "1", "Rain"])
        .file(&format!("{folder}/cover.jpg"), "")
        .file(&format!("{folder}/2.mp3"), "");
    assert_eq!(scene.plan(&albums()).warnings(), 0);
}

#[test]
fn the_folders_of_discs_are_one_album() {
    let disc = |scene: Scene, disc: &str| {
        let path = format!("Music/New/Lanterns/CD{disc}/01.flac");
        let log = format!("Music/New/Lanterns/CD{disc}/rip.log");
        scene
            .song(&path, LANTERNS, [disc, "1", "Song"])
            .file(&log, "")
    };
    let scene = disc(Scene::new(), "1").file("Music/New/Lanterns/cover.jpg", "");
    let one = scene.plan(&albums());
    assert_eq!(
        scene.paths(&one)[1].len(),
        1,
        "The cover can be that of another album too"
    );
    let scene = disc(scene, "2").file("Music/New/Lanterns/Scans/a.png", "");
    let plan = scene.plan(&albums());
    let folder = "Music/Ada Fern/Paper Lanterns (2019)";
    let mut others = scene.paths(&plan)[1].clone();
    others.sort_unstable();
    let expected = ["Scans/a.png", "cover.jpg", "rip.log"].map(|name| format!("{folder}/{name}"));
    assert_eq!(others, expected);
    // Both logs have the same name.
    assert_eq!(plan.warnings(), 1);

    // A disc that is not selected keeps the cover.
    let scene = scene.file("Music/New/Lanterns/CD3/01.flac", "");
    let plan = scene.plan(&albums());
    let warning = "Scans and cover.jpg stay in New/Lanterns, as not all audio and video files of the \
                   folder are selected.";
    let warnings: Vec<_> = plan.songs[0].warnings.iter().map(slashes).collect();
    assert!(warnings.contains(&warning.to_owned()), "{warnings:?}");
}

/// The folder of an album is more than the disc in it, and discs without a name do not go either.
#[test]
fn the_files_of_a_dvd_stay_together() {
    let dvd = |scene: Scene, folder: &str| {
        scene
            .tagged(&format!("{folder}/VIDEO_TS.IFO"), &[])
            .file(&format!("{folder}/VTS_01_0.IFO"), "")
            .file(&format!("{folder}/VTS_01_1.VOB"), "")
    };
    let mut scene = Scene::new()
        .song("Music/New/Lanterns/01.flac", LANTERNS, ["", "1", "Song"])
        .file("Music/New/Lanterns/cover.jpg", "");
    for folder in ["Lanterns/VIDEO_TS", "Concert/VIDEO_TS", "Flat"] {
        scene = dvd(scene, &format!("Music/New/{folder}"));
    }
    let before = scene.all();
    for template in [albums(), loose()] {
        let mut plan = scene.plan(&template);
        let [songs, _] = scene.paths(&plan);
        assert_eq!(songs[1..], ["none", "none", "none"]);
        let warning = "The disc Lanterns stays as it is, as its folder also has other audio or \
                       video files.";
        assert_eq!(plan.songs[1].warnings, [warning]);
        let empty = &plan.songs[2].errors[0];
        assert!(empty.starts_with("The new name is empty"), "{empty}");
        assert_eq!((plan.changed(), plan.errors()), (1, 2));
        plan.action = Action::Copy;
        assert_eq!(plan.changed(), 1);
    }
    scene.songs.truncate(2);
    run(scene.plan(&albums()));
    let files = |all: Vec<String>| -> Vec<String> {
        let dvds = all.into_iter().filter(|path| path.contains('V'));
        dvds.collect()
    };
    assert_eq!(files(scene.all()), files(before));
}

#[test]
fn the_parts_of_a_disc_stay_although_songs_beside_it_go() {
    let beside = [
        "Music/New/Lanterns/BDMV/index.bdmv",
        "Music/New/Lanterns/CERTIFICATE/id.bdmv",
        "Music/New/Flat/VIDEO_TS.IFO",
        "Music/New/Flat/VTS_01_0.IFO",
        "Music/New/Flat/VTS_01_1.VOB",
    ];
    let mut scene = Scene::new()
        .song("Music/New/Lanterns/01.flac", LANTERNS, ["", "1", "Song"])
        .song("Music/New/Flat/1.flac", SEASON, ["", "1", "Rain"])
        // This is a list of the files in the disc's own folder.
        .tagged("Music/New/Lanterns/BDMV/STREAM/00001.m2ts", LANTERNS)
        .tagged("Music/New/Camera/BDMV/STREAM/00001.m2ts", SEASON)
        .file("Music/New/Lanterns/01.lrc", "")
        .file("Music/New/Lanterns/cover.jpg", "")
        .file("Music/New/Flat/cover.jpg", "");
    for path in beside {
        scene = scene.file(path, "");
    }
    let plan = scene.plan(&albums());
    let [songs, mut others] = scene.paths(&plan);
    assert_eq!(songs[2], "none");
    // The recordings of a camera have no index.
    assert_ne!(songs[3], "none");
    let warning = "It is a part of the disc Lanterns, which only moves as a whole.";
    assert_eq!(plan.songs[2].warnings, [warning]);
    others.sort_unstable();
    let expected = [
        "Music/Ada Fern/Paper Lanterns (2019)/01. Ada Fern - Song.lrc",
        "Music/Ada Fern/Paper Lanterns (2019)/cover.jpg",
        "Music/The Quiet Hours/Low Season (2021)/cover.jpg",
    ];
    assert_eq!(others, expected);
    assert_eq!((plan.errors(), plan.warnings()), (0, 1));
    run(plan);
    let all = scene.all();
    for path in beside {
        assert!(all.iter().any(|own| own == path), "{path}: {all:?}");
    }
}

#[test]
fn errors_say_what_is_in_the_way() {
    let folder = "Music/New/paper lanterns";
    let scene = Scene::new()
        .song(
            &format!("{folder}/01.flac"),
            LANTERNS,
            ["1", "1", "Glass Harbor"],
        )
        .song(
            &format!("{folder}/02.flac"),
            LANTERNS,
            ["1", "2", "Slow Tide"],
        )
        .song(
            &format!("{folder}/02 (1).flac"),
            LANTERNS,
            ["1", "2", "slow tide"],
        )
        .song(
            &format!("{folder}/03.flac"),
            LANTERNS,
            ["2", "1", "Night Ferry"],
        )
        .song(&format!("{folder}/04.flac"), LANTERNS, ["2", "2", ""])
        .song("Music/New/unknown.mp3", &[], ["", "", ""])
        .file(
            "Music/Ada Fern/Paper Lanterns (2019)/2.01. ada fern - Night Ferry.flac",
            "",
        );
    let plan = scene.plan(&albums());
    assert_eq!((plan.errors(), plan.is_ready()), (4, false));
    let errors = plan.songs.iter().map(|row| slashes(row.errors.concat()));
    let errors: Vec<_> = errors.collect();
    let empty = "The new name is empty, as the file has no Track, Artist or Title.";
    assert_eq!(
        errors,
        [
            "",
            "New/paper lanterns/02 (1).flac would get the same name.",
            "New/paper lanterns/02.flac would get the same name.",
            "There is a file with this name already.",
            "",
            empty,
        ]
    );
    let nameless = "unknown.mp3 gets no name, as the tags for it are missing";
    assert_eq!(plan.songs[5].name, nameless);
    assert!(
        plan.songs[4].name.ends_with("Ada Fern -.flac"),
        "{}",
        plan.songs[4].name
    );

    // The name of a file that gets another one is free.
    let scene = Scene::new()
        .song("Music/A - 1.flac", &[(Field::Artist, "A")], ["", "", "2"])
        .song("Music/A - 2.flac", &[(Field::Artist, "A")], ["", "", "1"])
        .song("Music/a - x.flac", &[(Field::Artist, "A")], ["", "", "X"]);
    let plan = scene.plan(&loose());
    assert_eq!((plan.errors(), plan.changed()), (0, 3));
    run(plan);
    let text = |path| fs::read_to_string(scene.at(path)).unwrap();
    assert_eq!(text("Music/A - 1.flac"), "Music/A - 2.flac");
    assert_eq!(text("Music/A - X.flac"), "Music/a - x.flac");
}

#[test]
fn a_file_without_a_name_only_lacks_the_tags_that_would_give_it_one() {
    let scene = Scene::new().song("Music/One.mp3", &[], ["", "", "One"]);
    let resolution = Part::value(Value::Resolution);
    // Its file name would not have an artist either way.
    let mut artist = Part::value(Value::Tag(Field::Artist));
    artist.when.conditions.push(Condition {
        value: Value::Tag(Field::DiscTotal),
        test: Test::MoreThan("1".to_owned()),
    });
    for (part, error) in [
        (
            resolution,
            "The new name is empty, as the file has no Resolution.",
        ),
        (artist, "The new name is empty."),
    ] {
        let template = Template {
            file: vec![part],
            ..loose()
        };
        let row = &scene.plan(&template).songs[0];
        assert_eq!(row.name, "One.mp3 gets no name");
        assert_eq!(row.errors, [error]);
    }
}

#[test]
fn files_outside_the_library_need_a_place_to_go() {
    let scene = Scene::new()
        .song("Downloads/a1.mp3", LANTERNS, ["1", "4", "Northbound"])
        .song(
            "Downloads/small.mp3",
            &[(Field::Artist, "June Hale")],
            ["", "", "Small Hours"],
        )
        .file("Downloads/invoice.pdf", "");
    let plan = scene.plan(&loose());
    let names = ["Ada Fern - Northbound.mp3", "June Hale - Small Hours.mp3"];
    assert_eq!(
        scene.paths(&plan)[0],
        names.map(|name| format!("Downloads/{name}"))
    );
    assert_eq!(scene.plan(&albums()).errors(), 2);
    let into = |folder| Template {
        place: Place::Folder(scene.at(folder)),
        ..albums()
    };
    let plan = scene.plan(&into("Music"));
    assert_eq!(
        (plan.errors(), plan.warnings(), plan.others.len()),
        (0, 0, 0)
    );
    run(plan);
    let there = scene.all();
    assert!(there.contains(&"Downloads/invoice.pdf".to_owned()));
    let small = "Music/Unknown Artist/June Hale - Small Hours.mp3";
    assert!(there.contains(&small.to_owned()), "{there:?}");

    let plan = scene.plan(&into("Player"));
    let trouble = plan.trouble.as_deref().unwrap();
    assert!(trouble.ends_with("Player is not there. Its drive may not be connected."));
    assert!(!plan.is_ready());
}

#[test]
fn copies_can_have_the_names_of_the_originals_elsewhere() {
    let scene = Scene::new()
        .song("Music/A - B.flac", &[(Field::Artist, "A")], ["", "", "B"])
        .file("Music/list.txt", "");
    let copy = |place| Template {
        action: Action::Copy,
        place,
        ..loose()
    };
    let plan = scene.plan(&copy(Place::Folder(scene.at("Downloads"))));
    assert_eq!((plan.errors(), plan.changed()), (0, 1));
    run(plan);
    assert_eq!(
        scene.all(),
        ["Downloads/A - B.flac", "Music/A - B.flac", "Music/list.txt"]
    );
    // They cannot take the place of the originals.
    let plan = scene.plan(&copy(Place::Own));
    assert_eq!(
        plan.songs[0].errors,
        ["There is a file with this name already."]
    );
}

#[test]
fn extensions_are_corrected_only_if_wanted() {
    let scene = Scene::new()
        .song("Music/a.MP3", &[], ["", "", "A"])
        .song("Music/b.mp3", &[], ["", "", "B"])
        .song("Music/c.m4b", &[], ["", "", "C"])
        .song("Music/d.mp4", &[], ["", "", "D"]);
    let names = |extensions| {
        let template = Template {
            extensions,
            ..loose()
        };
        let plan = scene.plan(&template);
        let names: Vec<_> = plan.songs.into_iter().map(|row| row.name).collect();
        names.join(" ")
    };
    assert_eq!(names(false), "A.MP3 B.mp3 C.m4b D.mp4");
    // The first one has the content of a FLAC file here.
    assert_eq!(names(true), "A.flac B.mp3 C.m4b D.m4a");
}

#[test]
fn an_album_playlist_gets_the_new_names_of_the_songs_beside_it() {
    let playlist = "\u{feff}#EXTM3U\r\n#EXTINF:42,01.flac\n01.flac\r\n02.flac\n01.mp3";
    let scene = Scene::new()
        .song("Music/x/01.flac", SEASON, ["", "1", "Rain"])
        .file("Music/x/02.flac", "")
        .file("Music/x/album.M3U8", playlist)
        .file("Music/x/list.pls", "File1=01.flac")
        .file("Music/all.m3u", "x/01.flac");
    let plan = scene.plan(&loose());
    assert_eq!(plan.warnings(), 0);
    run(plan);
    let read = |path: &str| fs::read_to_string(scene.at(path)).unwrap();
    assert!(scene.at("Music/x/The Quiet Hours - Rain.flac").is_file());
    assert_eq!(
        read("Music/x/album.M3U8"),
        "\u{feff}#EXTM3U\r\n#EXTINF:42,01.flac\nThe Quiet Hours - Rain.flac\r\n02.flac\n01.mp3"
    );
    assert_eq!(read("Music/x/list.pls"), "File1=01.flac");
    assert_eq!(read("Music/all.m3u"), "x/01.flac");
}

#[test]
fn a_playlist_around_the_discs_of_one_album_follows_both() {
    let before = "CD1/01.flac\nCD2/01.flac\n";
    let album = |second: &[(Field, &str)]| {
        Scene::new()
            .song("Music/Old/CD1/01.flac", LANTERNS, ["1", "1", "Harbor"])
            .song("Music/Old/CD2/01.flac", second, ["2", "1", "Ferry"])
            .file("Music/Old/album.m3u", before)
    };
    let folder = "Ada Fern/Paper Lanterns (2019)";
    for others in [true, false] {
        let scene = album(LANTERNS);
        run(scene.plan(&Template { others, ..albums() }));
        let path = if others { folder } else { "Old" };
        let path = scene.at(&format!("Music/{path}/album.m3u"));
        let up = if others {
            String::new()
        } else {
            format!("../{folder}/")
        };
        let expected =
            format!("{up}1.01. Ada Fern - Harbor.flac\n{up}2.01. Ada Fern - Ferry.flac\n");
        assert_eq!(fs::read_to_string(path).unwrap(), expected);
    }

    let scene = album(SEASON);
    run(scene.plan(&loose()));
    assert_eq!(
        fs::read_to_string(scene.at("Music/Old/album.m3u")).unwrap(),
        before
    );
}

#[test]
fn a_playlist_with_an_unknown_encoding_warns_only_for_missing_local_names() {
    let scene = Scene::new()
        .song("Music/x/01.flac", &[], ["", "", "Rain"])
        .file("Music/x/Été.flac", "");
    // The Shift JIS bytes for 日 do not give that name in Windows-1252.
    let missing = scene.at("Music/x/missing.m3u");
    fs::write(&missing, b"\x93\xfa.flac\n01.flac\n").unwrap();
    let other = scene.at("Music/x/other.m3u");
    let bytes = b"# \xe9\n\xc9t\xe9.flac\nCD1/\x93\xfa.flac\nCD2\\\x93\xfa.flac\nmissing.flac\n";
    fs::write(&other, bytes).unwrap();
    let plan = scene.plan(&loose());
    assert_eq!(plan.warnings(), 1);
    assert_eq!(plan.others[0].from, missing);
    assert_eq!(
        plan.others[0].warnings,
        ["missing.m3u may keep old names in it, as its encoding is not known."]
    );
    run(plan);
    assert_eq!(fs::read(missing).unwrap(), b"\x93\xfa.flac\nRain.flac\n");
    assert_eq!(fs::read(other).unwrap(), bytes);
}

#[test]
fn only_small_regular_lists_get_new_names() {
    let scene = Scene::new()
        .song("Music/x/01.flac", &[], ["", "", "Rain"])
        .file("Music/other.m3u", "01.flac\n")
        .file("Music/x/large.m3u", "01.flac\n")
        .file("Music/x/limit.m3u", "01.flac\n");
    symlink("../other.m3u", scene.at("Music/x/link.m3u")).unwrap();
    for (name, extra) in [("limit.m3u", 0), ("large.m3u", 1)] {
        let path = scene.at("Music/x").join(name);
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_len(crate::subtracks::LARGEST + extra).unwrap();
    }
    let plan = scene.plan(&loose());
    assert_eq!(scene.paths(&plan)[1], ["Music/x/limit.m3u"]);
    assert!(plan.others[0].follows());
}

#[test]
fn a_playlist_can_move_stay_or_be_copied_with_the_album() {
    for (action, along) in [
        (Action::Move, true),
        (Action::Move, false),
        (Action::Copy, true),
        (Action::Copy, false),
    ] {
        let scene = Scene::new()
            .song("Music/x/old 1.flac", SEASON, ["", "1", "Rain"])
            .song("Music/x/2.flac", SEASON, ["", "2", "Last Light"])
            .file("Music/x/Scans/other.m3u", "../2.flac");
        let playlist = "Music/x/order.m3u";
        let target = "Music/The Quiet Hours/Low Season (2021)";
        let one = "01. The Quiet Hours - Rain.flac";
        let two = "02. The Quiet Hours - Last Light.flac";
        let address = |path: &str| gtk::glib::filename_to_uri(scene.at(path), None).unwrap();
        let before = format!(
            "2.flac\n{} \r\n.\\old 1.flac\n{}\n../x/2.flac\n",
            address("Music/x/old 1.flac"),
            scene.at("Music/x/2.flac").display()
        );
        assert!(before.contains("old%201.flac"));
        fs::write(scene.at(playlist), &before).unwrap();
        let plan = scene.plan(&Template {
            action,
            others: along,
            ..albums()
        });
        let copies = action == Action::Copy;
        assert_eq!(plan.warnings(), 0);
        let notes = tempfile::tempdir().unwrap();
        let renames = Renames::new(notes.path());
        let control = Control {
            stop: &AtomicBool::new(false),
            progress: &|_| {},
        };
        let work = plan.work().unwrap();
        renames
            .close(renames.run(&work, &control).unwrap())
            .unwrap();
        let read = |path: &str| fs::read_to_string(scene.at(path)).unwrap();
        if copies {
            assert_eq!(read(playlist), before);
        }
        let new = format!("{target}/order.m3u");
        if along || !copies {
            let up = if along {
                ""
            } else {
                "../The Quiet Hours/Low Season (2021)/"
            };
            let expected = format!(
                "{up}{two}\n{} \r\n{}{one}\n{}\n{up}{two}\n",
                address(&format!("{target}/{one}")),
                up.replace('/', "\\"),
                scene.at(&format!("{target}/{two}")).display()
            );
            assert_eq!(read(if along { &new } else { playlist }), expected);
        } else {
            assert!(!scene.at(&new).exists());
        }
        let folder = if along { target } else { "Music/x" };
        assert_eq!(read(&format!("{folder}/Scans/other.m3u")), "../2.flac");
        let renames = Renames::new(notes.path());
        let (undo, warnings) = renames.undo(|_| Ok(None)).unwrap();
        assert_eq!(warnings, [""; 0]);
        renames
            .close(renames.run(&undo, &control).unwrap())
            .unwrap();
        assert_eq!(read(playlist), before);
        assert!(!scene.at(&new).exists());
    }
}

#[test]
fn an_unwritable_entry_stays_and_the_playlist_has_the_warning() {
    let scene = Scene::new()
        .song("Music/x/01.flac", &[], ["", "", "雨"])
        .song("Music/x/02.flac", &[], ["", "", "Été"]);
    let latin = b"# Caf\xe9\r\n01.flac\r\n02.flac";
    let paths = ["Music/x/all.m3u", "Music/x/bad.m3u8"].map(|file| scene.at(file));
    for path in &paths {
        fs::write(path, latin).unwrap();
    }
    let plan = scene.plan(&loose());
    assert_eq!((plan.errors(), plan.warnings()), (0, 2));
    assert!(plan.others[0].warnings[0].contains("雨.flac"));
    assert!(plan.others[0].follows());
    assert!(plan.others[1].warnings[0].contains("UTF-8"));
    assert!(!plan.others[1].follows());
    run(plan);
    assert_eq!(
        fs::read(&paths[0]).unwrap(),
        b"# Caf\xe9\r\n01.flac\r\n\xc9t\xe9.flac"
    );
    assert_eq!(fs::read(&paths[1]).unwrap(), latin);
}

#[test]
fn a_playlist_changed_after_the_preview_stops_the_rename() {
    let scene = Scene::new()
        .song("Music/x/01.flac", &[], ["", "", "Rain"])
        .file("Music/x/all.m3u", "01.flac\n");
    let work = scene.plan(&loose()).work().unwrap();
    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| {},
    };
    let list = scene.at("Music/x/all.m3u");
    fs::write(&list, "02.flac\n").unwrap();
    let error = renames.run(&work, &control).unwrap_err();
    assert!(matches!(error, crate::rename::Failure::Failed { path, .. } if path == list));
    assert_eq!(fs::read_to_string(list).unwrap(), "02.flac\n");
    assert!(scene.at("Music/x/01.flac").is_file());
    assert!(!scene.at("Music/x/Rain.flac").exists());
}

#[test]
fn undo_keeps_later_edits_to_the_playlist() {
    let scene = Scene::new()
        .song("Music/x/01.flac", &[], ["", "", "Rain"])
        .file("Music/x/01.m3u", "01.flac\n");
    let work = scene.plan(&loose()).work().unwrap();
    let notes = tempfile::tempdir().unwrap();
    let renames = Renames::new(notes.path());
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| {},
    };
    renames
        .close(renames.run(&work, &control).unwrap())
        .unwrap();
    let path = scene.at("Music/x/Rain.m3u");
    assert_eq!(fs::read_to_string(&path).unwrap(), "Rain.flac\n");
    fs::write(&path, "# Rain.flac\nRain.flac\nRain.wav\n").unwrap();
    let (undo, _) = renames.undo(|_| Ok(None)).unwrap();
    renames
        .close(renames.run(&undo, &control).unwrap())
        .unwrap();
    assert_eq!(
        fs::read_to_string(scene.at("Music/x/01.m3u")).unwrap(),
        "# Rain.flac\n01.flac\nRain.wav\n"
    );
}

#[test]
fn sheets_name_the_files_as_they_are_called_now() {
    let sheet = "\u{feff}REM Å\r\nFILE \"01.flac\" WAVE\r\n  TRACK 01 AUDIO\r\nFILE \"02.wav\" WAVE\r\n\
                 FILE \"03.flac\" WAVE\r\n";
    let scene = Scene::new()
        .song("Music/New/x/01.flac", SEASON, ["", "1", "Rain"])
        .song("Music/New/x/02.flac", SEASON, ["", "2", "Last Light"])
        .file("Music/New/x/album.cue", sheet);
    let folder = "Music/The Quiet Hours/Low Season (2021)";
    let read = |scene: &Scene, path: &str| fs::read_to_string(scene.at(path)).unwrap();
    let expected = |one: &str, two: &str| {
        let sheet = sheet.replace("01.flac", &format!("{one}01. The Quiet Hours - Rain.flac"));
        sheet.replace(
            "02.wav",
            &format!("{two}02. The Quiet Hours - Last Light.wav"),
        )
    };
    let plan = scene.plan(&albums());
    assert_eq!(plan.warnings(), 0);
    run(plan);
    assert_eq!(
        read(&scene, &format!("{folder}/album.cue")),
        expected("", "")
    );

    // One of the files gets another name, and the sheet stays where it is.
    let scene = Scene::new()
        .song("Music/x/01.flac", SEASON, ["", "1", "Rain"])
        .file("Music/x/02.flac", "")
        .file("Music/x/album.cue", sheet);
    let plan = scene.plan(&loose());
    assert_eq!((plan.changed(), plan.others.len()), (1, 1));
    run(plan);
    let named = sheet.replace("01.flac", "The Quiet Hours - Rain.flac");
    assert_eq!(read(&scene, "Music/x/album.cue"), named);

    // Another sheet has the name in the new folder, so this one stays and finds the files there.
    let scene = Scene::new()
        .song("Music/x/01.flac", SEASON, ["", "1", "Rain"])
        .song("Music/x/02.flac", SEASON, ["", "2", "Last Light"])
        .file("Music/x/album.cue", sheet)
        .file(&format!("{folder}/album.cue"), "FILE \"other.flac\" WAVE\n");
    let plan = scene.plan(&albums());
    assert_eq!(plan.warnings(), 2);
    run(plan);
    let up = "../The Quiet Hours/Low Season (2021)/";
    assert_eq!(read(&scene, "Music/x/album.cue"), expected(up, up));
    let other = read(&scene, &format!("{folder}/album.cue"));
    assert_eq!(other, "FILE \"other.flac\" WAVE\n");

    // Windows finds the files whatever case the sheet has for them.
    #[cfg(windows)]
    {
        let scene = Scene::new()
            .song("Music/x/CD/01.flac", SEASON, ["", "1", "Rain"])
            .file("Music/x/album.cue", "FILE \"cd/01.FLAC\" WAVE\n");
        let plan = scene.plan(&loose());
        assert_eq!((plan.warnings(), plan.others.len()), (0, 1));
        run(plan);
        let named = "FILE \"CD/The Quiet Hours - Rain.flac\" WAVE\n";
        assert_eq!(read(&scene, "Music/x/album.cue"), named);
    }

    // The new name has a character that the sheet cannot have.
    let latin = b"TITLE \"\xe9t\xe9\"\nFILE \"01.flac\" WAVE\n";
    let scene = Scene::new().song("Music/x/01.flac", &[], ["", "", "雨"]);
    fs::write(scene.at("Music/x/01.cue"), latin).unwrap();
    let plan = scene.plan(&loose());
    let warning = "01.cue keeps an old name in it, as its encoding does not have all characters of \
                   雨.flac.";
    assert_eq!(plan.songs[0].warnings, [warning]);
    run(plan);
    assert_eq!(fs::read(scene.at("Music/x/雨.cue")).unwrap(), latin);

    // The song shows that too if the sheet is in the folder around it.
    let latin = b"TITLE \"\xe9t\xe9\"\nFILE \"CD/01.flac\" WAVE\n";
    let scene = Scene::new()
        .song("Music/x/CD/01.flac", &[], ["", "", "雨"])
        .song("Music/x/CD/02.flac", &[], ["", "", "Rain"]);
    fs::write(scene.at("Music/x/all.cue"), latin).unwrap();
    let plan = scene.plan(&loose());
    let warning = "all.cue keeps an old name in it, as its encoding does not have all characters \
                   of CD/雨.flac.";
    assert_eq!(plan.songs[0].warnings, [warning]);
    assert_eq!(plan.songs[1].warnings, [""; 0]);
}

#[test]
fn lyrics_stay_if_their_name_would_be_too_long() {
    let scene = Scene::new()
        .song("Music/x/1.flac", &[], ["", "", &"a".repeat(280)])
        .file("Music/x/1.lrc", "")
        .file("Music/x/1.en.lrc", "");
    let plan = scene.plan(&loose());
    let warning = "1.en.lrc stays in x, as its new name would be too long.";
    assert_eq!(plan.songs[0].warnings, [warning]);
    run(plan);
    let name = "a".repeat(250);
    let [song, lyrics] = ["flac", "lrc"].map(|end| format!("Music/x/{name}.{end}"));
    let all = ["Downloads/", "Music/x/1.en.lrc", &song, &lyrics];
    assert_eq!(scene.all(), all);
}

#[test]
fn songs_do_not_leave_the_library_through_a_link() {
    let scene = Scene::new().song("Music/x/1.flac", SEASON, ["", "1", "Rain"]);
    let link = scene.at("Music/The Quiet Hours");
    symlink(scene.at("Downloads"), &link).unwrap();
    let error = format!(
        "The folder {} is a link, and the library does not follow links.",
        link.display()
    );
    assert_eq!(scene.plan(&albums()).songs[0].errors, [error]);
    // Files that stay in their folders only get other names.
    assert!(scene.plan(&loose()).is_ready());
    // Elsewhere, a link leads to where the user wants the files.
    let link = scene.at("Downloads/The Quiet Hours");
    symlink(scene.at("Music"), &link).unwrap();
    let elsewhere = Template {
        place: Place::Folder(scene.at("Downloads")),
        ..albums()
    };
    assert!(scene.plan(&elsewhere).is_ready());
}

#[test]
fn what_cannot_be_moved_is_an_error() {
    let scene = Scene::new()
        .song("Music/x/gone.flac", SEASON, ["", "1", "Rain"])
        .song("Music/x/link.flac", SEASON, ["", "2", "Link"])
        .file("Music/x/real.flac", "");
    fs::remove_file(scene.at("Music/x/gone.flac")).unwrap();
    fs::remove_file(scene.at("Music/x/link.flac")).unwrap();
    symlink("real.flac", scene.at("Music/x/link.flac")).unwrap();
    // The library knew another file by this name, so its tags are read again.
    let tone = "tests/fixtures/tone.flac";
    fs::copy(tone, scene.at("Music/x/real.flac")).unwrap();
    let title = |title: &str| Template {
        file: vec![Part::text(title), Part::value(Value::Format)],
        ..albums()
    };
    let plan = scene.plan(&title("Tone "));
    assert_eq!(plan.songs[1].name, "Tone FLAC.flac");
    assert_eq!(plan.songs[0].errors, ["It is not in its folder any more."]);
    let link = "It is a link to another file, which it would not find from the new folder.";
    assert_eq!(plan.songs[1].errors, [link]);
    fs::write(scene.at("Music/x/real.flac"), "no audio").unwrap();
    let plan = scene.plan(&albums());
    let unread = "Its tags could not be read: Not a recognized audio file";
    assert_eq!(plan.songs[1].errors, [unread]);

    let scene = Scene::new()
        .song("Music/x/1.flac", SEASON, ["", "1", "Rain"])
        .file("Music/The Quiet Hours/y.txt", "");
    let folders = ["Music/x", "Music/The Quiet Hours"].map(|folder| scene.at(folder));
    let locked = folders.each_ref().map(|folder| Locked::unchanged(folder));
    let for_all = fs::write(scene.at("Music/x/2.flac"), "").is_ok();
    let plan = scene.plan(&albums());
    drop(locked);
    if for_all {
        // The tests run as root.
        return;
    }
    let folder = scene.at("Music/The Quiet Hours");
    let other = format!(
        "You are not allowed to change the folder {}.",
        folder.display()
    );
    let own = "You are not allowed to change its folder.".to_owned();
    assert_eq!(plan.songs[0].errors, [own, other]);
}

/// A template that moves files copies those that cannot be moved, with what belongs to them.
#[test]
fn files_in_a_read_only_place_are_copied() {
    let scene = Scene::new()
        .song("Downloads/x/1.flac", SEASON, ["", "1", "Rain"])
        .file("Downloads/x/1.lrc", "words")
        .file("Downloads/x/cover.jpg", "picture")
        .song("Music/y/2.flac", SEASON, ["", "2", "Slate"]);
    let locked = scene.at("Downloads/x");
    let locked = Locked::unchanged(&locked);
    if fs::write(scene.at("Downloads/x/2.flac"), "").is_ok() {
        // The tests run as root.
        return;
    }
    let into = |place: &str| Template {
        place: Place::Folder(scene.at(place)),
        ..albums()
    };
    let only = |song: usize| Scene {
        dir: tempfile::tempdir().unwrap(),
        songs: vec![scene.songs[song].clone()],
    };
    let denied = "You are not allowed to change its folder.";

    let plan = only(0).plan(&into("Music"));
    assert_eq!((plan.action(), plan.errors()), (Action::Copy, 0));
    let album = "Music/The Quiet Hours/Low Season (2021)";
    let expected = [
        vec![format!("{album}/01. The Quiet Hours - Rain.flac")],
        vec![
            format!("{album}/01. The Quiet Hours - Rain.lrc"),
            format!("{album}/cover.jpg"),
        ],
    ];
    assert_eq!(scene.paths(&plan), expected);
    assert!(plan.emptied.is_empty(), "its folder stays");
    assert_eq!(plan.changed(), 1);
    assert!(plan.work().unwrap().copies);

    // Another copy in the same folder would be of no use, and nothing can be renamed there.
    let plan = only(0).plan(&into("Downloads"));
    assert_eq!(plan.action(), Action::Move);
    assert_eq!(plan.songs[0].errors, [denied]);

    // Together with one that can be moved, it is left to the user.
    let plan = scene.plan(&into("Music"));
    assert_eq!(plan.action(), Action::Move);
    assert_eq!(plan.songs[0].errors, [denied, SEPARATELY]);
    assert_eq!(plan.errors(), 1);
    let plan = only(1).plan(&into("Music"));
    assert_eq!((plan.action(), plan.errors()), (Action::Move, 0));
    drop(locked);
}

#[test]
fn songs_on_a_cd_can_only_be_copied() {
    let mut scene = Scene::new().song("Downloads/Track 1.wav", SEASON, ["", "1", "Rain"]);
    let Some(info) = scene.songs[0].entry.content.info_mut() else {
        panic!("the song was read")
    };
    info.format = Format::Cd;
    let mut template = Template {
        place: Place::Folder(scene.at("Music")),
        ..albums()
    };
    let only = "The songs on a CD can only be copied.";
    let none = "Windows has no files for the songs on a CD. Rip Songs can make them.";
    for (action, does, errors) in [
        (Action::Rename, Action::Rename, vec![only]),
        (Action::Move, Action::Copy, vec![]),
        (Action::Copy, Action::Copy, vec![]),
    ] {
        let errors = if cfg!(windows) { vec![none] } else { errors };
        template.action = action;
        let plan = scene.plan(&template);
        assert_eq!(plan.action(), does);
        assert_eq!(plan.songs[0].errors, errors, "{action:?}");
        // The copy is a WAV file.
        assert!(
            plan.songs[0].name.ends_with("Rain.wav"),
            "{}",
            plan.songs[0].name
        );
    }
}

/// Windows can give the letter of a drive to another one. The library then forgets the old file, with
/// what only it has for that, if the new one goes elsewhere.
#[cfg(windows)]
#[test]
fn a_file_on_another_drive_is_not_the_one_of_the_library() {
    let own = ["1", "1", "Glass Harbor"];
    let mut scene =
        Scene::new()
            .song("Music/1.flac", LANTERNS, own)
            .song("Downloads/1.flac", LANTERNS, own);
    let error = "It is on another drive than the file that the library has here. Refresh the library \
                 first.";
    let mut refuses = |change: fn(&mut Stamp)| {
        for song in &mut scene.songs {
            song.entry.stamp = Some(Stamp::of(&song.path).unwrap());
            change(song.entry.stamp.as_mut().unwrap());
        }
        let plan = scene.plan(&loose());
        [0, 1].map(|index: usize| plan.songs[index].errors.iter().any(|other| other == error))
    };
    assert_eq!(refuses(|known| known.size += 1), [false, false]);
    // This is a copy of the old one.
    assert_eq!(refuses(|known| known.device ^= 1), [false, false]);
    let another = refuses(|known| {
        known.device ^= 1;
        known.size += 1;
    });
    assert_eq!(another, [true, false]);
}
