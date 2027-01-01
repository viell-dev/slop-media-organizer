use std::slice;
#[cfg(target_os = "linux")]
use std::{env, process::Command};

use super::*;
#[cfg(windows)]
use crate::testing::set_read_only;
use crate::testing::{Locked, symlink};

fn write(path: &Path, size: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7; size]).unwrap();
}

fn find(what: What, guard: &Guard) -> Result<Deletion, Refusal> {
    Deletion::find(what, guard, &AtomicBool::new(false))
}

/// These files, of which the library has not read any.
fn files(paths: &[PathBuf]) -> What {
    What::Files {
        files: paths
            .iter()
            .map(|path| (path.clone(), Vec::new()))
            .collect(),
        unavailable: 0,
    }
}

fn delete(deletion: Deletion) -> Deleted {
    deletion.run(Way::Forever, &AtomicBool::new(false), |_| {})
}

/// What was not deleted, with a word for the reason.
fn reasons(deleted: &Deleted) -> Vec<(&Path, &'static str)> {
    let reasons = deleted.left.iter().map(|(path, reason)| {
        let reason = match reason {
            Reason::Changed => "changed",
            Reason::NotEmpty => "not empty",
            Reason::NoTrash(_) => "no trash",
            Reason::Refused(error) if error.kind() == ErrorKind::NotFound => "gone",
            Reason::Refused(_) => "refused",
        };
        (path.as_path(), reason)
    });
    reasons.collect()
}

/// The files and folders in a folder, with a slash after the latter.
fn left(root: &Path) -> Vec<String> {
    let mut left = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.file_type().unwrap().is_dir() {
            left.push(format!("{name}/"));
            let within = self::left(&entry.path()).into_iter();
            left.extend(within.map(|path| format!("{name}/{path}")));
        } else {
            left.push(name);
        }
    }
    left.sort();
    left
}

#[test]
fn a_folder_goes_with_everything_that_was_found_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let [album, other] = ["Album", "Other"].map(|name| dir.path().join(name));
    write(&album.join("1.flac"), 10);
    write(&album.join("CD 2/2.mp3"), 20);
    write(&album.join("CD 2/cover.jpg"), 5);
    write(&other.join("3.flac"), 7);
    symlink(&other, album.join("Link")).unwrap();
    symlink(other.join("3.flac"), album.join("3.flac")).unwrap();
    let folder = What::Folder(album.clone());

    let deletion = find(folder.clone(), &Guard::default()).unwrap();
    let found = deletion.found();
    assert_eq!((found.media, found.others), (3, 2));
    assert!(found.size >= 35, "{}", found.size);
    assert!((found.unavailable, found.link) == (0, false) && found.unread.is_empty());
    assert_eq!(deletion.steps(Way::Trash), 1);
    assert_eq!(deletion.steps(Way::Forever), 7);
    let places = deletion.places();
    assert!(places.have(&album) && places.have(&album.join("CD 2/2.mp3")));
    assert!(!places.have(&other) && !places.have(dir.path()));

    // Something else comes into the folder before the user has decided.
    write(&album.join("CD 2/new.flac"), 1);
    let deleted = delete(deletion);
    let kept = ["Album/", "Album/CD 2/", "Album/CD 2/new.flac"];
    assert_eq!(
        left(dir.path()),
        [&kept[..], &["Other/", "Other/3.flac"]].concat()
    );
    let within = album.join("CD 2");
    assert_eq!(reasons(&deleted), [(within.as_path(), "not empty")]);
    assert!(deleted.gone.have(&album.join("1.flac")) && !deleted.gone.have(&album));

    let deleted = delete(find(folder, &Guard::default()).unwrap());
    assert!(deleted.left.is_empty() && deleted.gone.have(&album.join("CD 2/new.flac")));
    assert_eq!(left(dir.path()), ["Other/", "Other/3.flac"]);
}

/// Explorer does this to a folder that gets an icon of its own, and Windows deletes none like that.
#[cfg(windows)]
#[test]
fn a_read_only_folder_goes_unless_something_is_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let share = crate::testing::shared(dir.path());
    for dir in [Some(dir.path().to_owned()), share].into_iter().flatten() {
        let [album, other] = ["Album", "Other"].map(|name| dir.join(name));
        let [first, second, link] = ["CD 1", "CD 2", "Link"].map(|name| album.join(name));
        write(&album.join("desktop.ini"), 1);
        write(&first.join("1.flac"), 1);
        write(&second.join("2.flac"), 1);
        write(&other.join("3.flac"), 1);
        symlink(&other, &link).unwrap();
        for folder in [&album, &first, &second, &link] {
            set_read_only(folder).unwrap();
        }
        let folder = What::Folder(album.clone());
        let deletion = find(folder.clone(), &Guard::default()).unwrap();
        // Something else comes into one of them.
        write(&second.join("new.flac"), 1);
        let deleted = delete(deletion);
        assert_eq!(reasons(&deleted), [(second.as_path(), "not empty")]);
        let kept = ["Album/", "Album/CD 2/", "Album/CD 2/new.flac"];
        assert_eq!(
            left(&dir),
            [&kept[..], &["Other/", "Other/3.flac"]].concat()
        );
        for folder in [&album, &second] {
            let permissions = fs::metadata(folder).unwrap().permissions();
            assert!(permissions.readonly(), "it is as it was");
        }

        let deleted = delete(find(folder, &Guard::default()).unwrap());
        assert!(deleted.left.is_empty() && deleted.gone.have(&album));
        assert_eq!(left(&dir), ["Other/", "Other/3.flac"]);
    }
}

/// Windows does so on its own drives, and refuses it on a network drive.
#[cfg(windows)]
#[test]
fn a_read_only_file_goes_unless_something_else_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let share = crate::testing::shared(dir.path());
    for dir in [Some(dir.path().to_owned()), share].into_iter().flatten() {
        let [album, other] = ["Album", "Other.flac"].map(|name| dir.join(name));
        let [first, second, link] =
            ["1.flac", "CD 2/2.flac", "3.flac"].map(|name| album.join(name));
        for file in [&other, &first, &second] {
            write(file, 1);
        }
        symlink(&other, &link).unwrap();
        for file in [&first, &second, &link] {
            set_read_only(file).unwrap();
        }
        let find = || find(What::Folder(album.clone()), &Guard::default()).unwrap();
        let locked = Locked::kept(second.parent().unwrap());
        let deleted = delete(find());
        drop(locked);
        assert_eq!(reasons(&deleted), [(second.as_path(), "refused")]);
        let kept = ["Album/", "Album/CD 2/", "Album/CD 2/2.flac", "Other.flac"];
        assert_eq!(left(&dir), kept);
        let is_read_only = |file| fs::metadata(file).unwrap().permissions().readonly();
        assert!(is_read_only(&second), "it is as it was");

        let deleted = delete(find());
        assert!(deleted.left.is_empty() && deleted.gone.have(&album));
        assert_eq!(left(&dir), ["Other.flac"]);
        assert!(!is_read_only(&other), "only the link was");
        fs::remove_file(other).unwrap();
    }
}

#[test]
fn of_a_link_only_the_link_goes() {
    let dir = tempfile::tempdir().unwrap();
    let [music, link] = ["Music", "Link"].map(|name| dir.path().join(name));
    write(&music.join("1.flac"), 1);
    symlink(&music, &link).unwrap();
    let deletion = find(What::Folder(link.clone()), &Guard::default()).unwrap();
    assert!(deletion.found().link && deletion.steps(Way::Forever) == 1);
    let deleted = delete(deletion);
    assert!(deleted.gone.have(&link) && !deleted.gone.have(&link.join("1.flac")));
    assert_eq!(left(dir.path()), ["Music/", "Music/1.flac"]);
}

#[test]
fn files_go_without_what_is_beside_them() {
    let dir = tempfile::tempdir().unwrap();
    let songs = ["1.flac", "2.flac", "gone.flac", "folder.flac"];
    let songs = songs.map(|name| dir.path().join(name));
    write(&songs[0], 3);
    write(&songs[1], 4);
    write(&dir.path().join("1.lrc"), 1);
    // The library knew a file with this name.
    write(&songs[3].join("new.flac"), 1);
    // A playlist has one of them twice.
    let mut what = files(&[&songs[..], &songs[..1]].concat());
    if let What::Files { unavailable, .. } = &mut what {
        *unavailable = 5;
    }
    let deletion = find(what, &Guard::default()).unwrap();
    let found = deletion.found();
    assert_eq!((found.media, found.others, found.size), (2, 0, 7));
    assert_eq!(found.unavailable, 7);
    // Another program is faster.
    fs::remove_file(&songs[1]).unwrap();
    let deleted = delete(deletion);
    assert!(deleted.gone.have(&songs[0]));
    assert!(!deleted.gone.have(&songs[1]), "the app has not deleted it");
    assert_eq!(reasons(&deleted), [(songs[1].as_path(), "gone")]);
    let kept = ["1.lrc", "folder.flac/", "folder.flac/new.flac"];
    assert_eq!(left(dir.path()), kept);
}

#[test]
fn a_file_that_nobody_may_delete_stays() {
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("Album/1.flac");
    write(&song, 1);
    let locked = Locked::kept(song.parent().unwrap());
    if fs::write(dir.path().join("Album/new"), "").is_ok() {
        // The tests run as root.
        return;
    }
    let deleted = delete(find(files(slice::from_ref(&song)), &Guard::default()).unwrap());
    drop(locked);
    assert!(deleted.gone.is_empty());
    assert_eq!(reasons(&deleted), [(song.as_path(), "refused")]);
    assert!(song.exists());
}

#[test]
fn what_takes_the_place_of_a_file_stays() {
    let dir = tempfile::tempdir().unwrap();
    let [song, new, folder] = ["1.flac", "new.flac", "2.flac"].map(|name| dir.path().join(name));
    write(&song, 4);
    write(&folder, 3);
    let deletion = find(files(&[song.clone(), folder.clone()]), &Guard::default()).unwrap();
    // As a program does that saves a file.
    write(&new, 3);
    fs::rename(&new, &song).unwrap();
    fs::remove_file(&folder).unwrap();
    write(&folder.join("3.flac"), 1);
    let deleted = delete(deletion);
    assert!(deleted.gone.is_empty());
    assert_eq!(
        reasons(&deleted),
        [(song.as_path(), "changed"), (folder.as_path(), "changed")]
    );
    assert_eq!(left(dir.path()), ["1.flac", "2.flac/", "2.flac/3.flac"]);
}

#[test]
fn a_link_that_takes_the_place_of_a_folder_leads_nowhere() {
    let dir = tempfile::tempdir().unwrap();
    let [album, other, aside] = ["Album", "Other", "Aside"].map(|name| dir.path().join(name));
    // It is even the same file.
    write(&album.join("CD 1/1.flac"), 1);
    let deletion = find(What::Folder(album.clone()), &Guard::default()).unwrap();
    fs::rename(album.join("CD 1"), &other).unwrap();
    symlink(&other, album.join("CD 1")).unwrap();
    let deleted = delete(deletion);
    assert!(deleted.gone.is_empty());
    assert_eq!(
        reasons(&deleted)[0],
        (&*album.join("CD 1/1.flac"), "changed")
    );
    assert_eq!(
        left(dir.path()),
        ["Album/", "Album/CD 1", "Other/", "Other/1.flac"]
    );

    // The same for the folder of files by themselves.
    let song = other.join("1.flac");
    let deletion = find(files(slice::from_ref(&song)), &Guard::default()).unwrap();
    fs::rename(&other, &aside).unwrap();
    symlink(&aside, &other).unwrap();
    assert_eq!(reasons(&delete(deletion)), [(song.as_path(), "changed")]);
    // If there was a link already, the user has seen the file through it.
    let deleted = delete(find(files(&[song]), &Guard::default()).unwrap());
    assert!(deleted.left.is_empty());
    assert_eq!(left(&aside), [""; 0]);
}

#[test]
fn a_file_that_the_app_does_not_know_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("1.flac");
    let known = |versions: &[Version]| {
        let what = What::Files {
            files: vec![(song.clone(), versions.to_vec())],
            unavailable: 0,
        };
        let deletion = find(what, &Guard::default()).unwrap();
        (deletion.found().media, deletion.found().replaced)
    };
    write(&song, 1);
    let first = Version::at(&song).unwrap();
    assert_eq!(known(&[first]), (1, 0));
    // The app has saved something in it, or another program has.
    let new = dir.path().join("new.flac");
    write(&new, 2);
    fs::rename(&new, &song).unwrap();
    let second = Version::at(&song).unwrap();
    assert_eq!(known(&[first, second]), (1, 0));
    assert_eq!(known(&[first]), (0, 1));
    assert_eq!(known(&[]), (1, 0), "it has not been read yet");
}

#[test]
fn a_disc_goes_as_a_whole_without_what_is_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for path in [
        "Alone/VIDEO_TS/VIDEO_TS.IFO",
        "Alone/VIDEO_TS/VTS_01_1.VOB",
        "Alone/AUDIO_TS/x",
        "Cover/BDMV/index.bdmv",
        "Cover/CERTIFICATE/id.bdmv",
        "Cover/cover.jpg",
        "Flat/VIDEO_TS.IFO",
        "Flat/VTS_01_1.VOB",
        "Flat/Movie.mkv",
        "Shared/VIDEO_TS.IFO",
    ] {
        write(&root.join(path), 2);
    }
    let discs = [
        "Alone/VIDEO_TS/VIDEO_TS.IFO",
        "Cover/BDMV/index.bdmv",
        "Flat/VIDEO_TS.IFO",
        "Shared/VIDEO_TS.IFO",
    ];
    let guard = Guard {
        shared: HashSet::from([root.join("Shared")]),
        ..Guard::default()
    };
    let what = files(&discs.map(|path| root.join(path)));
    let deletion = find(what, &guard).unwrap();
    let found = deletion.found();
    assert_eq!((found.media, found.others, found.size), (4, 0, 16));
    let deleted = delete(deletion);
    assert!(deleted.left.is_empty(), "{:?}", deleted.left);
    assert!(discs.iter().all(|path| deleted.gone.have(&root.join(path))));
    let kept = [
        "Cover/",
        "Cover/cover.jpg",
        "Flat/",
        "Flat/Movie.mkv",
        "Shared/",
    ];
    assert_eq!(left(root), kept);
}

#[test]
fn a_disc_does_not_take_what_only_a_link_leads_to() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for path in [
        "Movie/VIDEO_TS/VIDEO_TS.IFO",
        "Discs/BDMV/index.bdmv",
        "Songs/1.flac",
    ] {
        write(&root.join(path), 1);
    }
    symlink(root.join("Songs"), root.join("Movie/AUDIO_TS")).unwrap();
    symlink(root.join("Discs"), root.join("Link")).unwrap();
    let discs = ["Movie/VIDEO_TS/VIDEO_TS.IFO", "Link/BDMV/index.bdmv"];
    let deletion = find(files(&discs.map(|path| root.join(path))), &Guard::default()).unwrap();
    assert_eq!((deletion.found().media, deletion.found().link), (2, false));
    let deleted = delete(deletion);
    assert!(deleted.left.is_empty(), "{:?}", deleted.left);
    let kept = [
        "Discs/",
        "Discs/BDMV/",
        "Discs/BDMV/index.bdmv",
        "Songs/",
        "Songs/1.flac",
    ];
    assert_eq!(left(root), kept);

    // If the user has opened the link, the list has what is in the folder. That goes then, as a song
    // would.
    let link = root.join("Link");
    symlink(root.join("Discs"), &link).unwrap();
    let guard = Guard {
        shared: HashSet::from([link.clone()]),
        ..Guard::default()
    };
    let deleted = delete(find(files(&[link.join("BDMV/index.bdmv")]), &guard).unwrap());
    assert!(deleted.left.is_empty(), "{:?}", deleted.left);
    assert_eq!(left(root), ["Discs/", "Link", "Songs/", "Songs/1.flac"]);
}

#[test]
fn the_videos_of_a_dvd_without_its_index_count_as_files() {
    let dir = tempfile::tempdir().unwrap();
    for path in ["VIDEO_TS/VTS_01_1.VOB", "VIDEO_TS/VTS_01_0.IFO"] {
        write(&dir.path().join(path), 1);
    }
    for (index, expected) in [(None, (1, 1)), (Some("VIDEO_TS/VIDEO_TS.IFO"), (1, 0))] {
        if let Some(index) = index {
            write(&dir.path().join(index), 1);
        }
        let folder = What::Folder(dir.path().join("VIDEO_TS"));
        let deletion = find(folder, &Guard::default()).unwrap();
        let found = deletion.found();
        assert_eq!((found.media, found.others), expected, "{index:?}");
    }
}

#[test]
fn of_two_discs_side_by_side_the_other_stays() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Movie");
    let parts = [
        "VIDEO_TS/VIDEO_TS.IFO",
        "AUDIO_TS/x",
        "BDMV/index.bdmv",
        "BDMV/STREAM/00001.m2ts",
        "CERTIFICATE/id.bdmv",
    ];
    for path in parts {
        write(&root.join(path), 1);
    }
    let found = find(What::Folder(root.clone()), &Guard::default()).unwrap();
    let found = found.found();
    assert_eq!((found.media, found.others), (2, 0), "{:?}", found.other);
    let dvd = files(&[root.join(parts[0])]);
    let deleted = delete(find(dvd, &Guard::default()).unwrap());
    assert!(deleted.left.is_empty(), "{:?}", deleted.left);
    let kept = [
        "BDMV/",
        "BDMV/STREAM/",
        "BDMV/STREAM/00001.m2ts",
        "BDMV/index.bdmv",
        "CERTIFICATE/",
        "CERTIFICATE/id.bdmv",
    ];
    assert_eq!(left(&root), kept);
}

#[test]
fn a_folder_that_has_to_stay_is_known_by_any_path() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("Homes/me");
    write(&home.join("Music/1.flac"), 1);
    // As with another path of the same drive, the names alone do not tell.
    let link = dir.path().join("Link");
    symlink(dir.path().join("Homes"), &link).unwrap();
    let guard = Guard {
        vital: vec![(link.join("me"), Vital::Home)],
        ..Guard::default()
    };
    let refused = |folder: &Path| find(What::Folder(folder.to_owned()), &guard).unwrap_err();
    let because = |reason: &str| Refusal::Because(reason.to_owned());
    assert_eq!(refused(&home), because("This is your home folder."));
    assert_eq!(
        refused(&dir.path().join("Homes")),
        because("This folder has your home folder in it.")
    );
}

#[test]
fn folders_that_have_to_stay_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("Homes/me");
    write(&home.join("Music/1.flac"), 1);
    symlink(dir.path().join("Homes"), dir.path().join("Link")).unwrap();
    let guard = Guard {
        vital: vec![(home.clone(), Vital::Home)],
        ..Guard::default()
    };
    let refused = |folder: &Path| match find(What::Folder(folder.to_owned()), &guard) {
        Err(Refusal::Because(reason)) => reason,
        other => panic!("{other:?}"),
    };
    assert_eq!(refused(&home), "This is your home folder.");
    let around = "This folder has your home folder in it.";
    assert_eq!(refused(&dir.path().join("Homes")), around);
    assert_eq!(
        refused(&dir.path().join("Link/me")),
        "This is your home folder."
    );
    for folder in ["Link", "Homes/me/Music"] {
        assert!(
            find(What::Folder(dir.path().join(folder)), &guard).is_ok(),
            "{folder}"
        );
    }
    assert_ne!(refused(&dir.path().join("gone")), "");
    let drive = home.ancestors().last().unwrap();
    assert_eq!(refused(drive), around);
    let drive = What::Folder(drive.to_owned());
    let refused = find(drive, &Guard::default()).unwrap_err();
    assert_eq!(
        refused,
        Refusal::Because("This is the folder of a drive.".to_owned())
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_folder_with_a_drive_in_it_is_refused() {
    let Err(Refusal::Because(reason)) = find(What::Folder("/dev".into()), &Guard::default()) else {
        panic!();
    };
    assert_eq!(reason, "This is the folder of a drive.");
    let shared = mounts::mounted_in(Path::new("/dev/s")).unwrap();
    assert_eq!(shared, None, "a name that only starts like one is another");
}

#[test]
fn a_deletion_can_be_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let songs = ["1.flac", "2.flac"].map(|name| dir.path().join(name));
    for song in &songs {
        write(song, 1);
    }
    let what = files(&songs);
    let stop = AtomicBool::new(true);
    let found = Deletion::find(what.clone(), &Guard::default(), &stop);
    assert_eq!(found.unwrap_err(), Refusal::Stopped);
    let stop = AtomicBool::new(false);
    let deletion = find(what, &Guard::default()).unwrap();
    let deleted = deletion.run(Way::Forever, &stop, |done| {
        stop.store(done == 1, Ordering::Relaxed);
    });
    assert!(deleted.stopped && deleted.gone.have(&songs[0]) && !deleted.gone.have(&songs[1]));
    assert_eq!(left(dir.path()), ["2.flac"]);
}

/// Windows writes the path of a share without a separator at its end, unlike that of a drive.
#[cfg(windows)]
#[test]
fn a_share_is_known_again() {
    let dir = tempfile::tempdir().unwrap();
    let Some(folder) = crate::testing::shared(dir.path()) else {
        return;
    };
    let share = folder.ancestors().last().unwrap();
    let path = share.join("1.flac");
    let item = Item {
        place: place(&path).unwrap(),
        parts: vec![Part::at(path, Kind::File)],
    };
    item.check(Some(share)).unwrap();
}

/// The trash belongs to the user, so this runs again as a program with a home folder of its own.
#[cfg(target_os = "linux")]
#[test]
fn the_trash_has_what_was_deleted() {
    const HOME: &str = "MEDIA_ORGANIZER_TEST_HOME";
    let name = "delete::tests::the_trash_has_what_was_deleted";
    let Some(home) = env::var_os(HOME).map(PathBuf::from) else {
        let home = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(home.path()).unwrap();
        let mut test = Command::new(env::current_exe().unwrap());
        test.args(["--exact", name]).env(HOME, &home);
        test.env("HOME", &home)
            .env("XDG_DATA_HOME", home.join("data"));
        let output = test.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(home.join("data/Trash").is_dir(), "the test has run");
        return;
    };
    let album = home.join("Album");
    write(&album.join("CD 1/1.flac"), 1);
    write(&home.join("2.flac"), 1);
    symlink(home.join("2.flac"), home.join("link.flac")).unwrap();
    let deletion = find(What::Folder(album.clone()), &Guard::default()).unwrap();
    assert!(deletion.found().trash);
    // It takes what has come into the folder since, as it can be taken out again.
    write(&album.join("new.flac"), 1);
    let trash = |deletion: Deletion| deletion.run(Way::Trash, &AtomicBool::new(false), |_| {});
    let deleted = trash(deletion);
    assert!(deleted.left.is_empty() && deleted.gone.have(&album.join("CD 1/1.flac")));
    let link = files(&[home.join("link.flac"), home.join("gone.flac")]);
    assert!(
        trash(find(link, &Guard::default()).unwrap())
            .left
            .is_empty()
    );
    assert!(home.join("2.flac").exists() && !album.exists());
    let trashed = left(&home.join("data/Trash/files"));
    let expected = [
        "Album/",
        "Album/CD 1/",
        "Album/CD 1/1.flac",
        "Album/new.flac",
        "link.flac",
    ];
    assert_eq!(trashed, expected);

    // Someone else has deleted it.
    let song = home.join("2.flac");
    let deletion = find(files(slice::from_ref(&song)), &Guard::default()).unwrap();
    fs::remove_file(&song).unwrap();
    let deleted = trash(deletion);
    assert!(deleted.gone.is_empty());
    assert_eq!(reasons(&deleted), [(song.as_path(), "gone")]);

    // Another folder has the name of the one that was counted.
    write(&album.join("1.flac"), 1);
    let deletion = find(What::Folder(album.clone()), &Guard::default()).unwrap();
    fs::rename(&album, home.join("Aside")).unwrap();
    write(&album.join("other.flac"), 1);
    let deleted = trash(deletion);
    assert_eq!(reasons(&deleted), [(album.as_path(), "changed")]);
    assert!(album.join("other.flac").exists());
}
