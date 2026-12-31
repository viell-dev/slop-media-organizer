use std::{
    os::unix::fs::PermissionsExt,
    time::{Duration, Instant},
};

use super::{super::system, *};

/// What the AppImage says that it is.
fn says(app: &App) -> String {
    system::says(&app.place.path, system::START).unwrap()
}

#[test]
fn an_update_takes_the_place_of_the_file() {
    let server = one("0.1.0-alpha.2", program("0.1.0-alpha.2"), |_| {});
    let installed = Installed::new("0.1.0-alpha.1", &server);
    let new = installed.install().unwrap();
    assert_eq!(says(&installed.app), "media-organizer 0.1.0-alpha.2");
    let mode = fs::metadata(&new.place.path).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o750);
    // It is not offered again before a restart.
    assert_eq!(new.look(Channel::Stable).unwrap(), None);
    // The app that still runs knows that this is not its file any more.
    let again = installed.install();
    assert!(reason(again).contains("another file"), "{new:?}");
    assert_eq!(new.check(), Ok(()));
    assert!(installed.app.check().is_err());
}

#[test]
fn a_link_is_not_an_appimage() {
    let folder = tempfile::tempdir().unwrap();
    let [file, link] = ["file", "link"].map(|name| folder.path().join(name));
    fs::write(&file, program("0.1.0")).unwrap();
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(App::new(file, "0.1.0", "").is_ok());
    assert!(App::new(link, "0.1.0", "").is_err());
}

#[test]
fn the_old_version_stays_if_there_is_anything_wrong_with_the_new_one() {
    let servers = [
        (
            one("0.1.0-alpha.2", program("0.1.0-alpha.3"), |_| {}),
            "not the version",
        ),
        (
            one("0.1.0-alpha.2", b"#!/bin/sh\nexit 3".to_vec(), |_| {}),
            "does not start",
        ),
        (
            one("0.1.0-alpha.2", b"not a program".to_vec(), |_| {}),
            "does not start",
        ),
    ];
    for (server, expected) in servers {
        let installed = Installed::new("0.1.0-alpha.1", &server);
        let reason = reason(installed.install());
        assert!(reason.contains(expected), "{expected}: {reason}");
        assert_eq!(says(&installed.app), "media-organizer 0.1.0-alpha.1");
    }
}

#[test]
fn an_update_needs_its_file_and_a_folder_that_it_can_write_to() {
    let server = one("0.1.0-alpha.2", program("0.1.0-alpha.2"), |_| {});
    let installed = Installed::new("0.1.0-alpha.1", &server);
    let update = installed.app.look(Channel::Stable).unwrap().unwrap();
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| {},
    };
    let mode = |mode| {
        let mode = fs::Permissions::from_mode(mode);
        fs::set_permissions(installed.folder.path(), mode).unwrap();
    };
    mode(0o500);
    let refused = installed.app.install(&update, &control);
    mode(0o700);
    // An administrator can write to it all the same.
    if let Err(refused) = refused {
        let Failure::Failed(refused) = refused else {
            panic!("{refused:?}")
        };
        assert!(refused.contains("permission denied"), "{refused}");
        fs::remove_file(&installed.app.place.path).unwrap();
        let reason = reason(installed.app.install(&update, &control));
        assert!(reason.contains("was moved or deleted"), "{reason}");
        assert_eq!(installed.files(), [""; 0]);
    }
}

#[test]
fn a_program_that_does_not_answer_is_ended() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("program");
    fs::write(&path, "#!/bin/sh\nexec sleep 100").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    let start = Instant::now();
    assert!(system::says(&path, Duration::from_millis(100)).is_err());
    assert!(start.elapsed() < Duration::from_secs(50));
}

#[test]
fn the_system_package_announces_a_release_but_never_installs_it() {
    let server = one("0.2.0-beta.1", program("0.2.0-beta.1"), |_| {});
    let mut installed = Installed::new("0.1.0-beta.2", &server);
    let image = installed.app.look(Channel::Beta).unwrap().unwrap();
    assert!(image.download.is_some());
    installed.app.place.path = system::LAUNCHER.into();
    assert_eq!(installed.app.look(Channel::Stable).unwrap(), None);
    let offer = installed.app.look(Channel::Beta).unwrap().unwrap();
    assert_eq!(offer.version, image.version);
    assert_eq!(offer.notes, image.notes);
    assert_eq!(offer.download, None);
    let control = Control {
        stop: &AtomicBool::new(false),
        progress: &|_| panic!("No download"),
    };
    assert!(reason(installed.app.install(&image, &control)).contains("nothing"));
}
