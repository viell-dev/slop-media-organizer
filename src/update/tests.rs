use std::collections::HashMap;

use serde_json::json;
use tempfile::TempDir;

use super::{
    github::{Server, one, program, release},
    *,
};

/// An installed version, with the folder that it is in.
struct Installed {
    folder: TempDir,
    app: AppImage,
}

impl Installed {
    fn new(version: &str, server: &Server) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Media Organizer.AppImage");
        fs::write(&path, program(version)).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
        let releases = format!("http://{}/releases", server.address);
        let app = AppImage::new(path, version, &releases).unwrap();
        Self { folder, app }
    }

    fn files(&self) -> Vec<String> {
        let files = fs::read_dir(self.folder.path()).unwrap();
        files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// What became of an update to what the server has, with nothing left behind.
    fn install(&self) -> Result<AppImage, Failure> {
        let update = self.app.look().unwrap().unwrap();
        let control = Control {
            stop: &AtomicBool::new(false),
            progress: &|_| {},
        };
        let result = self.app.install(&update, &control);
        assert_eq!(self.files(), ["Media Organizer.AppImage"]);
        result
    }

    fn says(&self) -> String {
        says(&self.app.path, START).unwrap()
    }
}

fn reason(result: Result<AppImage, Failure>) -> String {
    match result {
        Err(Failure::Failed(reason)) => reason,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_newest_version_is_offered_with_all_notes_since() {
    let server = Server::new(|server| {
        let file = program("");
        let release = |version| release(server, version, "/file", &file);
        let with = |version, key: &str, value: Value| {
            let mut release = release(version);
            release[key] = value;
            release
        };
        let all = json!([
            release("0.1.0-alpha.9"),
            release("0.1.0-alpha.11"),
            release("0.1.0-alpha.10"),
            release("0.1.0-alpha.8"),
            // This version cannot install these.
            with("0.1.0-alpha.12", "assets", json!([])),
            with("0.1.0-alpha.13", "assets", Value::Null),
            release("v0.2.0"),
        ]);
        let list = |list: &Value| serde_json::to_vec(list).unwrap();
        HashMap::from([
            ("/releases?per_page=30", list(&all)),
            ("/releases/latest", list(&release("0.1.0"))),
        ])
    });
    let look = |version| Installed::new(version, &server).app.look().unwrap();
    let update = look("0.1.0-alpha.9").unwrap();
    assert_eq!(update.version.to_string(), "0.1.0-alpha.11");
    let notes = update.notes.iter().map(|(_, notes)| notes.as_str());
    let notes: Vec<_> = notes.collect();
    assert_eq!(notes, ["New in 0.1.0-alpha.11", "New in 0.1.0-alpha.10"]);
    assert_eq!(look("0.1.0-beta.1"), None);
    // The user hears of one that has to be downloaded by hand if there is no other.
    assert!(update.download.is_some());
    let update = look("0.1.0-alpha.11").unwrap();
    assert_eq!(update.version.to_string(), "0.1.0-alpha.13");
    assert_eq!(update.notes.len(), 2);
    assert_eq!(update.download, None);
    // Stable versions have a page of their own, and the others can become stable.
    assert_eq!(look("0.0.9").unwrap().version.to_string(), "0.1.0");
    assert_eq!(look("0.1.0"), None);
}

#[test]
fn an_update_takes_the_place_of_the_file() {
    let server = one("0.1.0-alpha.2", program("0.1.0-alpha.2"), |_| {});
    let installed = Installed::new("0.1.0-alpha.1", &server);
    let new = installed.install().unwrap();
    assert_eq!(installed.says(), "slop-media-organizer 0.1.0-alpha.2");
    let mode = fs::metadata(&new.path).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o750);
    // It is not offered again before a restart.
    assert_eq!(new.look().unwrap(), None);
    // The app that still runs knows that this is not its file any more.
    let again = installed.install();
    assert!(reason(again).contains("another file"), "{new:?}");
    assert_eq!(new.check(), Ok(()));
    assert!(installed.app.check().is_err());
}

#[test]
fn a_test_version_updates_to_the_stable_one_but_not_back() {
    let stable = one("0.1.0", program("0.1.0"), |_| {});
    let installed = Installed::new("0.1.0-rc.1", &stable);
    installed.install().unwrap();
    assert_eq!(installed.says(), "slop-media-organizer 0.1.0");
    let test = one("0.2.0-alpha.1", program("0.2.0-alpha.1"), |_| {});
    let installed = Installed::new("0.1.0", &test);
    assert_eq!(installed.app.look().unwrap(), None);
}

#[test]
fn a_link_is_not_an_appimage() {
    let folder = tempfile::tempdir().unwrap();
    let [file, link] = ["file", "link"].map(|name| folder.path().join(name));
    fs::write(&file, program("0.1.0")).unwrap();
    std::os::unix::fs::symlink(&file, &link).unwrap();
    assert!(AppImage::new(file, "0.1.0", "").is_ok());
    assert!(AppImage::new(link, "0.1.0", "").is_err());
}

#[test]
fn the_old_version_stays_if_there_is_anything_wrong_with_the_new_one() {
    let good = || program("0.1.0-alpha.2");
    let long = [good(), b"# more".to_vec()].concat();
    let set = |key: &'static str, value: Value| {
        move |release: &mut Value| release["assets"][1][key] = value
    };
    let nothing = |_: &mut Value| {};
    let servers = [
        (
            one("0.1.0-alpha.2", good(), set("digest", json!("sha256:00"))),
            "damaged",
        ),
        (
            one("0.1.0-alpha.2", good(), set("size", json!(9000))),
            "damaged",
        ),
        (
            one("0.1.0-alpha.2", long, set("size", json!(20))),
            "damaged",
        ),
        (
            one("0.1.0-alpha.2", program("0.1.0-alpha.3"), nothing),
            "not the version",
        ),
        (
            one("0.1.0-alpha.2", b"#!/bin/sh\nexit 3".to_vec(), nothing),
            "does not start",
        ),
        (
            one("0.1.0-alpha.2", b"not a program".to_vec(), nothing),
            "does not start",
        ),
        (
            one("0.1.0-alpha.2", good(), |release| {
                let address = release["assets"][1]["browser_download_url"].take();
                let address = address.as_str().unwrap().replace("file", "gone");
                release["assets"][1]["browser_download_url"] = json!(address);
            }),
            "404",
        ),
    ];
    for (server, expected) in servers {
        let installed = Installed::new("0.1.0-alpha.1", &server);
        let reason = reason(installed.install());
        assert!(reason.contains(expected), "{expected}: {reason}");
        assert_eq!(installed.says(), "slop-media-organizer 0.1.0-alpha.1");
    }
}

#[test]
fn an_update_can_be_stopped() {
    let server = one("0.1.0-alpha.2", program("0.1.0-alpha.2"), |_| {});
    let installed = Installed::new("0.1.0-alpha.1", &server);
    let update = installed.app.look().unwrap().unwrap();
    let stop = AtomicBool::new(false);
    let progress = |there| {
        assert_eq!(there, update.download.as_ref().unwrap().size);
        stop.store(true, Ordering::Relaxed);
    };
    let control = Control {
        stop: &stop,
        progress: &progress,
    };
    let result = installed.app.install(&update, &control);
    assert_eq!(result, Err(Failure::Stopped));
    assert_eq!(installed.files(), ["Media Organizer.AppImage"]);
}

#[test]
fn an_update_needs_its_file_and_a_folder_that_it_can_write_to() {
    let server = one("0.1.0-alpha.2", program("0.1.0-alpha.2"), |_| {});
    let installed = Installed::new("0.1.0-alpha.1", &server);
    let update = installed.app.look().unwrap().unwrap();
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
        fs::remove_file(&installed.app.path).unwrap();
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
    assert!(says(&path, Duration::from_millis(100)).is_err());
    assert!(start.elapsed() < Duration::from_secs(50));
}

#[test]
fn no_list_is_not_the_same_as_no_newer_version() {
    let server = Server::new(|_| HashMap::from([("/releases?per_page=30", b"<html>".to_vec())]));
    let installed = Installed::new("0.1.0-alpha.1", &server);
    assert!(
        installed
            .app
            .look()
            .unwrap_err()
            .starts_with("Could not read the list")
    );
    let stable = Installed::new("0.1.0", &server);
    assert!(stable.app.look().unwrap_err().contains("404"));
}
