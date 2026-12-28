use std::{env, process::Command};

use super::*;
use crate::testing::symlink;

fn write(path: &Path, size: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7; size]).unwrap();
}

fn find(what: What, guard: &Guard) -> Result<Deletion, Refusal> {
    Deletion::find(what, guard, &AtomicBool::new(false))
}

fn delete(deletion: Deletion) -> Deleted {
    deletion.run(Way::Forever, &AtomicBool::new(false), |_| {})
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
    assert!((found.missing, found.link) == (0, false) && found.unread.is_empty());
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
        left(&dir.path().join(".")),
        [&kept[..], &["Other/", "Other/3.flac"]].concat()
    );
    let reasons = deleted.left.iter();
    let reasons: Vec<_> = reasons.map(|(path, error)| (path, error.kind())).collect();
    assert_eq!(
        reasons,
        [(&album.join("CD 2"), ErrorKind::DirectoryNotEmpty)]
    );
    assert!(deleted.gone.have(&album.join("1.flac")) && !deleted.gone.have(&album));

    let deleted = delete(find(folder, &Guard::default()).unwrap());
    assert!(deleted.left.is_empty() && deleted.gone.have(&album.join("CD 2/new.flac")));
    assert_eq!(left(dir.path()), ["Other/", "Other/3.flac"]);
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
    assert!(deleted.gone.have(&link.join("1.flac")));
    assert_eq!(left(dir.path()), ["Music/", "Music/1.flac"]);
}

#[test]
fn files_go_without_what_is_beside_them() {
    let dir = tempfile::tempdir().unwrap();
    let files = ["Album/1.flac", "Album/2.flac", "Album/gone.flac"];
    let files = files.map(|name| dir.path().join(name));
    write(&files[0], 3);
    write(&files[1], 4);
    write(&dir.path().join("Album/1.lrc"), 1);
    // A playlist has one of them twice.
    let what = What::Files([&files[..], &files[..1]].concat());
    let deletion = find(what, &Guard::default()).unwrap();
    let found = deletion.found();
    assert_eq!(
        (found.media, found.others, found.missing, found.size),
        (2, 0, 1, 7)
    );
    // Another program is faster.
    fs::remove_file(&files[1]).unwrap();
    let deleted = delete(deletion);
    assert!(deleted.gone.have(&files[0]));
    assert!(!deleted.gone.have(&files[1]), "the app has not deleted it");
    assert_eq!(deleted.left.len(), 1);
    assert_eq!(left(dir.path()), ["Album/", "Album/1.lrc"]);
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
    let what = What::Files(discs.map(|path| root.join(path)).into());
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
fn folders_that_have_to_stay_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("Homes/me");
    write(&home.join("Music/1.flac"), 1);
    symlink(dir.path().join("Homes"), dir.path().join("Link")).unwrap();
    let guard = Guard {
        vital: vec![(home.clone(), "your home folder")],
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
    let files = ["1.flac", "2.flac"].map(|name| dir.path().join(name));
    for file in &files {
        write(file, 1);
    }
    let what = What::Files(files.to_vec());
    let stop = AtomicBool::new(true);
    let found = Deletion::find(what.clone(), &Guard::default(), &stop);
    assert_eq!(found.unwrap_err(), Refusal::Stopped);
    let stop = AtomicBool::new(false);
    let deletion = find(what, &Guard::default()).unwrap();
    let deleted = deletion.run(Way::Forever, &stop, |done| {
        stop.store(done == 1, Ordering::Relaxed);
    });
    assert!(deleted.stopped && deleted.gone.have(&files[0]) && !deleted.gone.have(&files[1]));
    assert_eq!(left(dir.path()), ["2.flac"]);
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
    let link = What::Files(vec![home.join("link.flac"), home.join("gone.flac")]);
    assert!(
        trash(find(link, &Guard::default()).unwrap())
            .left
            .is_empty()
    );
    assert!(home.join("2.flac").exists() && !album.exists());
    let files = left(&home.join("data/Trash/files"));
    let expected = [
        "Album/",
        "Album/CD 1/",
        "Album/CD 1/1.flac",
        "Album/new.flac",
        "link.flac",
    ];
    assert_eq!(files, expected);

    // Someone else has deleted it.
    let deletion = find(What::Files(vec![home.join("2.flac")]), &Guard::default()).unwrap();
    fs::remove_file(home.join("2.flac")).unwrap();
    let deleted = trash(deletion);
    assert!(deleted.gone.is_empty());
    assert_eq!(deleted.left[0].1.kind(), ErrorKind::NotFound);
}
