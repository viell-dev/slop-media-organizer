//! Newer versions of the app: finding them, and replacing the AppImage that it runs from.
//!
//! An AppImage is a single file, which is mounted while the app runs. Another file can take its
//! place meanwhile, and the app goes on from the old one until it ends.

use std::{
    env,
    fmt::Display,
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use aws_lc_rs::digest::{Context, Digest, SHA256};
use semver::Version;
use serde_json::Value;
use ureq::{Agent, Body, http::Response};

use crate::issues::access_reason;

/// What `--version` prints before the version.
pub const PROGRAM: &str = env!("CARGO_PKG_NAME");

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where the user can download any version.
pub const RELEASES_PAGE: &str = "https://github.com/viell-dev/slop-media-organizer/releases";

const RELEASES: &str = "https://api.github.com/repos/viell-dev/slop-media-organizer/releases";

/// The name that the AppImage has in every release.
const ASSET: &str = "Media_Organizer-x86_64.AppImage";

/// More than the notes of the releases on one page ever need, in bytes.
const MOST_NOTES: u64 = 16 << 20;

/// How long a server can say nothing.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long a new version can take to say which one it is.
const START: Duration = Duration::from_mins(1);

/// The AppImage that the app runs from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppImage {
    path: PathBuf,
    /// The device and the number of the file, which another file does not have.
    file: (u64, u64),
    /// The version in the file, which is a newer one than this build after an update.
    version: Version,
    /// The address with the list of releases.
    releases: String,
}

/// A newer version of the app.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Update {
    /// The version that is newer.
    pub version: Version,
    /// What is new in it, and in the versions between, in Markdown. The newest comes first.
    pub notes: Vec<(Version, String)>,
    /// What to install, unless the release has nothing that this version knows how to use.
    pub download: Option<Download>,
}

/// The AppImage of a release.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Download {
    /// How large it is, in bytes.
    pub size: u64,
    address: String,
    /// Its SHA-256 in hexadecimal digits.
    digest: String,
}

/// Why there was no update.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    /// The user has stopped it.
    Stopped,
    /// Something went wrong, for this reason. The old version is still there.
    Failed(String),
}

/// How to follow an update, and how to stop it.
pub struct Control<'a> {
    /// Stops it, unless the new version is there already.
    pub stop: &'a AtomicBool,
    /// Called often with the number of bytes that are there.
    pub progress: &'a dyn Fn(u64),
}

impl std::fmt::Debug for Control<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("stop", self.stop)
            .finish_non_exhaustive()
    }
}

/// A failure with what was done and why that did not work.
fn failed(what: impl Display, why: impl Display) -> Failure {
    Failure::Failed(format!("{what}: {why}"))
}

/// The device and the number of a file. A link is not one: an update would only replace that.
fn mark(path: &Path) -> io::Result<(u64, u64)> {
    let found = fs::symlink_metadata(path)?;
    if found.is_file() {
        Ok((found.dev(), found.ino()))
    } else {
        Err(io::Error::other("not a file"))
    }
}

impl AppImage {
    /// The one that this process runs from, if it does.
    #[must_use]
    pub fn running() -> Option<Self> {
        // A program that was started by one from another AppImage has these variables too, but is
        // not in that folder.
        let folder = fs::canonicalize(env::var_os("APPDIR")?).ok()?;
        let program = env::current_exe().ok()?;
        let path = env::var_os("APPIMAGE").filter(|_| program.starts_with(folder))?;
        Self::new(path.into(), VERSION, RELEASES).ok()
    }

    /// The AppImage at `path`, which has this version, with the address of the list of releases.
    ///
    /// # Errors
    /// Fails if there is no such file, or if that is not the number of a version.
    pub fn new(path: PathBuf, version: &str, releases: &str) -> io::Result<Self> {
        Ok(Self {
            file: mark(&path)?,
            path,
            version: Version::parse(version).map_err(io::Error::other)?,
            releases: releases.to_owned(),
        })
    }

    /// The version in the file.
    #[must_use]
    pub fn version(&self) -> &Version {
        &self.version
    }

    /// Look for a newer version than the one in the file. If the newest one has nothing to install,
    /// this is the newest that has, which can know more about later ones.
    ///
    /// # Errors
    /// Fails with the reason if the releases cannot be read.
    pub fn look(&self) -> Result<Option<Update>, String> {
        // The newest release is on the first page of the list. A stable version only gets stable
        // ones, which can be far behind on it.
        let stable = self.version.pre.is_empty();
        let list = if stable {
            format!("{}/latest", self.releases)
        } else {
            format!("{}?per_page=30", self.releases)
        };
        let unread = |error: &dyn Display| format!("Could not read the list of versions: {error}");
        let answer = self.get(&list).map_err(|error| unread(&error))?;
        let answer = answer.into_body().into_with_config().limit(MOST_NOTES);
        let answer = answer.read_to_vec().map_err(|error| unread(&error))?;
        let answer = serde_json::from_slice(&answer).map_err(|error| unread(&error))?;
        let releases = match answer {
            Value::Array(releases) => releases,
            release => vec![release],
        };
        let newer = releases.iter().filter_map(|release| {
            let version = Version::parse(release["tag_name"].as_str()?).ok()?;
            let newer = version.cmp_precedence(&self.version).is_gt();
            (newer && (version.pre.is_empty() || !stable)).then_some((version, release))
        });
        let mut newer: Vec<_> = newer.collect();
        newer.sort_by(|(one, _), (other, _)| other.cmp_precedence(one));
        let usable = |(_, release): &(Version, &Value)| download(release).is_some();
        let chosen = newer.iter().position(usable).unwrap_or(0);
        let notes = newer.iter().skip(chosen).map(|(version, release)| {
            let notes = release["body"].as_str().unwrap_or_default();
            (version.clone(), notes.to_owned())
        });
        Ok(newer.get(chosen).map(|(version, release)| Update {
            version: version.clone(),
            notes: notes.collect(),
            download: download(release),
        }))
    }

    fn get(&self, address: &str) -> Result<Response<Body>, ureq::Error> {
        let agent: Agent = Agent::config_builder()
            .https_only(self.releases.starts_with("https:"))
            .user_agent(format!("{PROGRAM}/{VERSION}"))
            .timeout_connect(Some(PATIENCE))
            .timeout_recv_response(Some(PATIENCE))
            .timeout_per_read(Some(PATIENCE))
            .build()
            .into();
        agent.get(address).call()
    }

    /// Put a newer version in the place of this one. Returns what is there then.
    ///
    /// The old file stays until the new one is complete, has the right contents and has started.
    ///
    /// # Errors
    /// Fails if any of that does not work, or if it was stopped.
    pub fn install(&self, update: &Update, control: &Control<'_>) -> Result<Self, Failure> {
        let Some(download) = &update.download else {
            let reason = "The new version has nothing that this one can install";
            return Err(Failure::Failed(reason.to_owned()));
        };
        let folder = self.path.parent().unwrap_or(Path::new("/"));
        let unwritten = |error: io::Error| {
            let what = format!("Could not write to {}", folder.display());
            failed(what, access_reason(&error))
        };
        // This is deleted again if anything goes wrong.
        let new = tempfile::Builder::new()
            .prefix(".media-organizer-")
            .suffix(".new")
            .tempfile_in(folder);
        let (mut file, new) = new.map_err(unwritten)?.into_parts();
        self.download(download, &mut file, control, &unwritten)?;
        let before = fs::metadata(&self.path).map_err(|error| self.lost(&error))?;
        let mode = before.permissions().mode() & 0o777;
        let mode = fs::Permissions::from_mode(mode);
        file.set_permissions(mode).map_err(unwritten)?;
        file.sync_all().map_err(unwritten)?;
        // A file that is open for writing cannot be started.
        drop(file);

        let says = says(&new, START).map_err(|error| {
            let what = "The new version does not start on this system";
            failed(what, access_reason(&error))
        })?;
        if says != format!("{PROGRAM} {}", update.version) {
            let reason = "The file that was downloaded is not the version that it should be";
            return Err(Failure::Failed(reason.to_owned()));
        }
        if control.stop.load(Ordering::Relaxed) {
            return Err(Failure::Stopped);
        }
        self.check()?;
        let file = mark(&new).map_err(unwritten)?;
        new.persist(&self.path).map_err(|error| {
            let reason = access_reason(&error.error);
            failed(format!("Could not replace {}", self.path.display()), reason)
        })?;
        // The new version is there. After a power cut it can still be the old one.
        let _ = File::open(folder).and_then(|folder| folder.sync_all());
        Ok(Self {
            file,
            version: update.version.clone(),
            ..self.clone()
        })
    }

    /// Whether the file is still the one that this knows, which the user can replace at any time.
    ///
    /// # Errors
    /// Fails with what is wrong if it is not.
    pub fn check(&self) -> Result<(), Failure> {
        match mark(&self.path) {
            Ok(found) if found == self.file => Ok(()),
            Ok(_) => {
                let reason = "There is another file by now. Close the app, and open that one";
                Err(failed(self.path.display(), reason))
            }
            Err(error) => Err(self.lost(&error)),
        }
    }

    fn lost(&self, error: &io::Error) -> Failure {
        let what = format!("{} was moved or deleted", self.path.display());
        failed(what, access_reason(error))
    }

    /// Write a newer version into `file`, and compare it with what the release says about it.
    fn download(
        &self,
        download: &Download,
        file: &mut File,
        control: &Control<'_>,
        unwritten: &impl Fn(io::Error) -> Failure,
    ) -> Result<(), Failure> {
        let unread = |error: &dyn Display| failed("Could not download the new version", error);
        let answer = self
            .get(&download.address)
            .map_err(|error| unread(&error))?;
        let mut answer = answer.into_body().into_reader();
        let mut digest = Context::new(&SHA256);
        let mut there = 0;
        let mut buffer = vec![0; 1 << 16];
        loop {
            if control.stop.load(Ordering::Relaxed) {
                return Err(Failure::Stopped);
            }
            let count = answer.read(&mut buffer).map_err(|error| unread(&error))?;
            if count == 0 {
                break;
            }
            there += count as u64;
            if there > download.size {
                break;
            }
            digest.update(&buffer[..count]);
            file.write_all(&buffer[..count]).map_err(unwritten)?;
            (control.progress)(there);
        }
        if there != download.size || digits(digest.finish()) != download.digest {
            return Err(unread(&"it is not complete, or damaged"));
        }
        Ok(())
    }

    /// Become the version in the file. Returns why that did not work, or not at all.
    #[must_use]
    #[expect(unsafe_code, reason = "the standard library has no call for this")]
    pub fn start(&self) -> io::Error {
        // An open file, such as that of the player, would stay open in the new version. The old
        // AppImage is mounted for as long as one of them is.
        // SAFETY: This only marks file descriptors, and nothing uses them once this process has
        // become another program. If it does not, they are as open as before.
        let marked = unsafe {
            libc::close_range(
                3,
                libc::c_uint::MAX,
                libc::CLOSE_RANGE_CLOEXEC.cast_signed(),
            )
        };
        if marked != 0 {
            return io::Error::last_os_error();
        }
        Command::new(&self.path).exec()
    }
}

/// A digest in hexadecimal digits, two for each byte.
fn digits(digest: Digest) -> String {
    let bytes = digest.as_ref().iter();
    bytes.fold(String::new(), |digits, byte| format!("{digits}{byte:02x}"))
}

/// The AppImage of a release, if it is described as this version expects it.
fn download(release: &Value) -> Option<Download> {
    let assets = release["assets"].as_array()?;
    let asset = assets.iter().find(|asset| asset["name"] == ASSET)?;
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    Some(Download {
        size: asset["size"].as_u64()?,
        address: asset["browser_download_url"].as_str()?.to_owned(),
        digest: digest.to_owned(),
    })
}

/// What a program prints as its version.
fn says(program: &Path, limit: Duration) -> io::Result<String> {
    let start = Instant::now();
    let mut child = loop {
        let child = Command::new(program)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match child {
            // Another thread that starts a program has every open file for a moment, so this one
            // can still be open for writing.
            Err(error)
                if error.kind() == io::ErrorKind::ExecutableFileBusy && start.elapsed() < limit =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            child => break child?,
        }
    };
    let ended = loop {
        match child.try_wait()? {
            Some(ended) => break ended,
            None if start.elapsed() > limit => {
                child.kill()?;
                child.wait()?;
                return Err(io::Error::other("it does not answer"));
            }
            None => thread::sleep(Duration::from_millis(20)),
        }
    };
    if !ended.success() {
        return Err(io::Error::other(ended.to_string()));
    }
    let mut text = String::new();
    let output = child.stdout.take().expect("it was asked for");
    output.take(1 << 10).read_to_string(&mut text)?;
    Ok(text.trim_end().to_owned())
}

#[cfg(test)]
mod github;
#[cfg(test)]
mod tests;
