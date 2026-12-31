#[cfg_attr(windows, path = "tests/windows.rs")]
#[cfg_attr(not(windows), path = "tests/unix.rs")]
mod system;

use std::{collections::HashMap, fs};

use serde_json::json;
use tempfile::TempDir;

use super::{
    github::{Server, installed, one, program, release},
    *,
};

/// An installed version, with the folder that it is in.
struct Installed {
    folder: TempDir,
    app: App,
}

impl Installed {
    fn new(version: &str, server: &Server) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = installed(folder.path(), version);
        let releases = format!("http://{}/releases", server.address);
        let app = App::new(path, version, &releases).unwrap();
        Self { folder, app }
    }

    fn files(&self) -> Vec<String> {
        let files = fs::read_dir(self.folder.path()).unwrap();
        files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    /// What became of an update to what the server has, with nothing left behind.
    fn install(&self) -> Result<App, Failure> {
        let update = self.app.look(Channel::Stable).unwrap().unwrap();
        let control = Control {
            stop: &AtomicBool::new(false),
            progress: &|_| {},
        };
        let before = self.files();
        let result = self.app.install(&update, &control);
        assert_eq!(self.files(), before);
        result
    }
}

fn reason(result: Result<App, Failure>) -> String {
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
            ("/releases?per_page=100", list(&all)),
            ("/releases/latest", list(&release("0.1.0"))),
        ])
    });
    let look = |version| {
        // Windows looks at the folder, which goes away with this.
        let installed = Installed::new(version, &server);
        installed.app.look(Channel::Stable).unwrap()
    };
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
fn a_version_is_offered_if_it_is_as_finished_as_the_user_wants() {
    // What there is, what the user has and wants, what is offered, and which notes come with it.
    let look = |there: &[&str], version, wanted| {
        let there: Vec<_> = there.iter().map(|&version| version.to_owned()).collect();
        let server = Server::new(move |server| {
            let releases = there
                .iter()
                .map(|version| release(server, version, "/file", b""));
            let releases: Vec<_> = releases.collect();
            let mut stable = releases.iter();
            let stable = stable.find(|release| release["prerelease"] == false);
            let latest = stable.map(|release| ("/releases/latest", json!(release)));
            let all = [("/releases?per_page=100", json!(releases))];
            let answers = all.into_iter().chain(latest);
            answers
                .map(|(path, answer)| (path, serde_json::to_vec(&answer).unwrap()))
                .collect()
        });
        let found = Installed::new(version, &server).app.look(wanted);
        let Some(found) = found.unwrap() else {
            return (String::new(), 0);
        };
        (found.version.to_string(), found.notes.len())
    };
    let found = |version: &str, notes| (version.to_owned(), notes);
    let nothing = found("", 0);

    // Who wants stable versions and has an alpha goes on to the betas, the candidates and the stable
    // version of that number, and stays with stable versions from there.
    let mut there = vec!["0.1.0-alpha.2", "0.1.0-alpha.1"];
    let all = [
        "0.1.0-beta.1",
        "0.1.0-beta.2",
        "0.1.0-rc.1",
        "0.1.0",
        "0.2.0-alpha.1",
        "0.2.0-beta.1",
        "0.2.0-rc.1",
    ];
    let mut version = "0.1.0-alpha.2";
    for next in &all[..4] {
        assert_eq!(look(&there, version, Channel::Stable), nothing);
        there.insert(0, *next);
        assert_eq!(look(&there, version, Channel::Stable), found(next, 1));
        version = *next;
    }
    for next in &all[4..] {
        there.insert(0, *next);
        assert_eq!(look(&there, "0.1.0", Channel::Stable), nothing);
        // The next number does not lead there. The notes are those of all versions since.
        assert_eq!(
            look(&there, "0.1.0-beta.1", Channel::Stable),
            found("0.1.0", 3)
        );
    }

    // Each choice also gets what is more finished.
    let offered = |wanted| look(&there, "0.1.0", wanted);
    assert_eq!(offered(Channel::Candidate), found("0.2.0-rc.1", 1));
    assert_eq!(offered(Channel::Beta), found("0.2.0-rc.1", 2));
    assert_eq!(offered(Channel::Alpha), found("0.2.0-rc.1", 3));
    there.insert(0, "0.3.0-alpha.1");
    assert_eq!(
        look(&there, "0.1.0", Channel::Alpha),
        found("0.3.0-alpha.1", 4)
    );
    assert_eq!(look(&there, "0.1.0", Channel::Beta), found("0.2.0-rc.1", 2));
    there.insert(0, "0.2.0");
    assert_eq!(look(&there, "0.1.0", Channel::Candidate), found("0.2.0", 2));
    assert_eq!(look(&there, "0.1.0", Channel::Stable), found("0.2.0", 1));

    // With an alpha, betas are not left for later alphas of the next number.
    assert_eq!(
        look(&["0.2.0-alpha.3"], "0.2.0-alpha.2", Channel::Beta),
        found("0.2.0-alpha.3", 1)
    );
    assert_eq!(
        look(&["0.3.0-alpha.1"], "0.2.0-alpha.2", Channel::Beta),
        nothing
    );
}

#[test]
fn a_test_version_updates_to_the_stable_one_but_not_back() {
    let stable = one("0.1.0", program("0.1.0"), |_| {});
    let installed = Installed::new("0.1.0-rc.1", &stable);
    let new = installed.install().unwrap();
    assert_eq!(new.version().to_string(), "0.1.0");
    let test = one("0.2.0-alpha.1", program("0.2.0-alpha.1"), |_| {});
    let installed = Installed::new("0.1.0", &test);
    assert_eq!(installed.app.look(Channel::Stable).unwrap(), None);
}

#[test]
fn a_file_that_is_not_the_one_of_the_release_is_not_used() {
    let good = || program("0.1.0-alpha.2");
    let long = [good(), b"# more".to_vec()].concat();
    let set = |key: &'static str, value: Value| {
        move |release: &mut Value| release["assets"][1][key] = value
    };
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
        assert_eq!(installed.app.check(), Ok(()));
    }
}

#[test]
fn an_update_can_be_stopped() {
    let server = one("0.1.0-alpha.2", program("0.1.0-alpha.2"), |_| {});
    let installed = Installed::new("0.1.0-alpha.1", &server);
    let update = installed.app.look(Channel::Stable).unwrap().unwrap();
    let stop = AtomicBool::new(false);
    let progress = |there| {
        assert_eq!(there, update.download.as_ref().unwrap().size);
        stop.store(true, Ordering::Relaxed);
    };
    let control = Control {
        stop: &stop,
        progress: &progress,
    };
    let before = installed.files();
    let result = installed.app.install(&update, &control);
    assert!(matches!(result, Err(Failure::Stopped)), "{result:?}");
    assert_eq!(installed.files(), before);
}

#[test]
fn no_list_is_not_the_same_as_no_newer_version() {
    let server = Server::new(|_| HashMap::from([("/releases?per_page=100", b"<html>".to_vec())]));
    let installed = Installed::new("0.1.0-alpha.1", &server);
    assert!(
        installed
            .app
            .look(Channel::Stable)
            .unwrap_err()
            .starts_with("Could not read the list")
    );
    let stable = Installed::new("0.1.0", &server);
    assert!(
        stable
            .app
            .look(Channel::Stable)
            .unwrap_err()
            .contains("404")
    );
    let refused = Installed::new("0.1.0", &Server::new(|_| HashMap::new()));
    let reason = refused.app.look(Channel::Stable).unwrap_err();
    assert!(reason.contains("Try again later"), "{reason}");
}
