//! A stand-in for GitHub, for the tests of updates and of their window.

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

use gtk::glib::{ChecksumType, compute_checksum_for_data};
use serde_json::{Value, json};

/// What a release has for this system.
const ASSET: &str = if cfg!(windows) {
    "Media_Organizer-x86_64-setup.exe"
} else {
    "Media_Organizer-x86_64.AppImage"
};

/// No server answers while this is locked.
pub(crate) static BUSY: Mutex<()> = Mutex::new(());

/// The server, which has an answer for each path. Without any, it refuses to answer.
pub(crate) struct Server {
    pub(crate) address: SocketAddr,
}

impl Server {
    pub(crate) fn new(answers: impl FnOnce(SocketAddr) -> HashMap<&'static str, Vec<u8>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let answers = answers(address);
        // It ends with the tests.
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(&stream).lines();
                let request = lines.next().unwrap().unwrap();
                let agent = lines
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty());
                let agent = agent.map(|line| line.to_lowercase());
                assert!(
                    agent
                        .into_iter()
                        .any(|line| line.starts_with("user-agent: media-organizer/"))
                );
                drop(BUSY.lock().unwrap());
                let path = request.split(' ').nth(1).unwrap();
                let (state, answer) = match answers.get(path) {
                    Some(answer) => ("200 OK", &answer[..]),
                    None if answers.is_empty() => ("403 Forbidden", &[][..]),
                    None => ("404 Not Found", &[][..]),
                };
                let length = answer.len();
                let head = format!(
                    "HTTP/1.1 {state}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                // The app can end the connection first.
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(answer);
            }
        });
        Self { address }
    }
}

/// A program that says that it is this version.
pub(crate) fn program(version: &str) -> Vec<u8> {
    format!("#!/bin/sh\n[ \"$1\" = --version ] && echo media-organizer {version}\n").into_bytes()
}

/// Install this version in a folder, and return where the app finds itself then.
#[cfg(unix)]
pub(crate) fn installed(folder: &Path, version: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;

    let path = folder.join("Media Organizer.AppImage");
    fs::write(&path, program(version)).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o750)).unwrap();
    path
}

/// Leave what an installer leaves in a folder, and return where the app finds itself then.
#[cfg(windows)]
pub(crate) fn installed(folder: &Path, _version: &str) -> PathBuf {
    fs::write(folder.join("installed-files.txt"), "").unwrap();
    folder.to_owned()
}

/// A release as GitHub describes it, with a file that it has at this path.
pub(crate) fn release(server: SocketAddr, version: &str, path: &str, file: &[u8]) -> Value {
    let digest = compute_checksum_for_data(ChecksumType::Sha256, file).unwrap();
    json!({
        "tag_name": version,
        "draft": false,
        "prerelease": version.contains('-'),
        "body": format!("**Download:** [Installer](https://example.com)\n\nNew in {version}"),
        "assets": [
            { "name": "sources.tar", "state": "uploaded", "size": 1, "digest": "sha256:00",
              "browser_download_url": "" },
            { "name": ASSET, "state": "uploaded", "size": file.len(),
              "digest": format!("sha256:{digest}"),
              "browser_download_url": format!("http://{server}{path}") },
        ],
    })
}

/// A server with one release, after changing what it says about that.
pub(crate) fn one(version: &'static str, file: Vec<u8>, change: impl FnOnce(&mut Value)) -> Server {
    Server::new(|server| {
        let mut release = release(server, version, "/file", &file);
        change(&mut release);
        let text = |value: &Value| serde_json::to_vec(value).unwrap();
        HashMap::from([
            ("/releases?per_page=100", text(&json!([release]))),
            ("/releases/latest", text(&release)),
            ("/file", file),
        ])
    })
}
