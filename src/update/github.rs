//! A stand-in for GitHub, for the tests of updates and of their window.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener},
    sync::Mutex,
    thread,
};

use aws_lc_rs::digest::{SHA256, digest};
use serde_json::{Value, json};

/// No server answers while this is locked.
pub(crate) static BUSY: Mutex<()> = Mutex::new(());

/// The server, which has an answer for each path.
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
                        .any(|line| line.starts_with("user-agent: slop-"))
                );
                drop(BUSY.lock().unwrap());
                let path = request.split(' ').nth(1).unwrap();
                let (state, answer) = answers
                    .get(path)
                    .map_or(("404 Not Found", &[][..]), |answer| ("200 OK", answer));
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
    format!("#!/bin/sh\n[ \"$1\" = --version ] && echo slop-media-organizer {version}\n")
        .into_bytes()
}

/// A release as GitHub describes it, with a file that it has at this path.
pub(crate) fn release(server: SocketAddr, version: &str, path: &str, file: &[u8]) -> Value {
    let digest = digest(&SHA256, file);
    let digest: Vec<_> = digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let digest = digest.concat();
    json!({
        "tag_name": version,
        "draft": false,
        "prerelease": version.contains('-'),
        "body": format!("New in {version}"),
        "assets": [
            { "name": "sources.tar", "state": "uploaded", "size": 1, "digest": "sha256:00",
              "browser_download_url": "" },
            { "name": "Media_Organizer-x86_64.AppImage", "state": "uploaded", "size": file.len(),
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
            ("/releases?per_page=30", text(&json!([release]))),
            ("/releases/latest", text(&release)),
            ("/file", file),
        ])
    })
}
