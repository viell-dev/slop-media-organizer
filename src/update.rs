//! Newer versions of the app: finding them, and having them take the place of this one. Also
//! starting the app again, as a newer version or as it is.

#[cfg_attr(windows, path = "update/windows.rs")]
#[cfg_attr(not(windows), path = "update/unix.rs")]
mod system;

use std::{
    fmt::Display,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use gtk::glib::{Checksum, ChecksumType};
use semver::Version;
use serde_json::Value;
use ureq::{Agent, Body, http::Response};

use self::system::Place;
use crate::{PROGRAM, VERSION, issues::access_reason, tr};

pub(crate) fn tls() -> ureq::tls::TlsConfig {
    system::tls()
}

/// Where the user can download any version.
pub const RELEASES_PAGE: &str = "https://github.com/viell-dev/slop-media-organizer/releases";

const RELEASES: &str = "https://api.github.com/repos/viell-dev/slop-media-organizer/releases";

/// More than the notes of the releases on one page ever need, in bytes.
const MOST_NOTES: u64 = 16 << 20;

/// How long a server can say nothing.
const PATIENCE: Duration = Duration::from_secs(30);

/// The copy of the app that runs, if it is one that can hear of newer versions.
#[derive(Clone, Debug)]
pub struct App {
    place: Place,
    /// The version that a restart starts, which is a newer one than this build after an update.
    version: Version,
    /// The address with the list of releases.
    releases: String,
}

/// How finished a version is, from the most finished on. Who chooses one also gets those before it.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum Channel {
    /// It is meant for everyone.
    #[default]
    Stable,
    /// It becomes the stable version if nobody finds a fault.
    Candidate,
    /// It has all that is planned, and faults are looked for.
    Beta,
    /// Things can still change in it.
    Alpha,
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

/// What a release has for this system.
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

/// What starts once the app has ended.
#[derive(Clone, Debug)]
pub enum Next {
    /// What the user would open to start this copy again: its AppImage or its program.
    Same(PathBuf),
    /// The copy as it is after an update.
    Updated(App),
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

/// What was done and why that did not work.
fn reason(what: impl Display, why: impl Display) -> String {
    tr!(
        // Translators: A failed update. {what} says what failed, {why} gives the reason.
        "{what}: {why}",
        what,
        why
    )
}

fn failed(what: impl Display, why: impl Display) -> Failure {
    Failure::Failed(reason(what, why))
}

/// Why a file that was there before is not found.
fn lost(path: &Path, error: &io::Error) -> String {
    let what = tr!("{file} was moved or deleted", file = path.display());
    reason(what, access_reason(error))
}

/// The AppImage that this process runs from, if it does.
#[must_use]
pub fn appimage() -> Option<PathBuf> {
    #[cfg(windows)]
    return None;
    #[cfg(not(windows))]
    system::running().filter(|path| path != Path::new(system::LAUNCHER))
}

/// Where this copy keeps its GTK libraries and translations, if it has its own.
#[cfg(unix)]
#[must_use]
pub fn bundle_directory() -> Option<PathBuf> {
    Some(system::bundled()?.1)
}

impl Next {
    /// This copy again. After an update, its AppImage is the newer version.
    ///
    /// # Errors
    /// Fails with the reason if its file is not there any more.
    pub fn same() -> Result<Self, String> {
        let path = system::program().map_err(|error| access_reason(&error))?;
        let found = fs::metadata(&path).map_err(|error| lost(&path, &error));
        found.map(|_| Self::Same(path))
    }

    /// Start it. The app has to have closed its windows before, and to end after that.
    ///
    /// # Errors
    /// Returns why that did not work.
    pub fn start(&self) -> io::Result<()> {
        match self {
            Self::Same(path) => system::start(path),
            Self::Updated(app) => app.place.start(),
        }
    }
}

impl Channel {
    /// That of a version.
    #[must_use]
    pub fn of(version: &Version) -> Self {
        match version.pre.split('.').next() {
            None | Some("") => Self::Stable,
            Some("rc") => Self::Candidate,
            Some("beta") => Self::Beta,
            Some(_) => Self::Alpha,
        }
    }
}

impl App {
    /// The packaged copy that this process runs from, if any.
    #[must_use]
    pub fn running() -> Option<Self> {
        Self::new(system::running()?, VERSION, RELEASES).ok()
    }

    /// The copy at `path`, which has this version, with the address of the list of releases. The
    /// path is that of the AppImage or package launcher, or on Windows the folder with the app.
    ///
    /// # Errors
    /// Fails if there is no such copy, or if that is not the number of a version.
    pub fn new(path: PathBuf, version: &str, releases: &str) -> io::Result<Self> {
        Ok(Self {
            place: Place::new(path)?,
            version: Version::parse(version).map_err(io::Error::other)?,
            releases: releases.to_owned(),
        })
    }

    /// The version that a restart starts.
    #[must_use]
    pub fn version(&self) -> &Version {
        &self.version
    }

    /// Look for a newer version than that, which is `wanted` or more finished. A version that is less
    /// finished itself gets there through later ones of the same number, and not into those of the next.
    ///
    /// If the newest one has nothing to install, this is the newest that has, which can know more
    /// about later ones.
    ///
    /// # Errors
    /// Fails with the reason if the releases cannot be read.
    pub fn look(&self, wanted: Channel) -> Result<Option<Update>, String> {
        let own = Channel::of(&self.version);
        // The list has the newest first, and one page of it has more than there are between two
        // stable versions. If only those count, the last one has an address of its own.
        let list = if own.max(wanted) == Channel::Stable {
            format!("{}/latest", self.releases)
        } else {
            format!("{}?per_page=100", self.releases)
        };
        let unread =
            |error: &dyn Display| tr!("Could not read the list of versions: {error}", error);
        let answer = self.get(&list).map_err(|error| match error {
            ureq::Error::StatusCode(403 | 429) => unread(&tr!(
                "GitHub refused to answer, as it does after many requests from one network. Try \
                 again later."
            )),
            error => unread(&error),
        })?;
        let answer = answer.into_body().into_with_config().limit(MOST_NOTES);
        let answer = answer.read_to_vec().map_err(|error| unread(&error))?;
        let answer = serde_json::from_slice(&answer).map_err(|error| unread(&error))?;
        let releases = match answer {
            Value::Array(releases) => releases,
            release => vec![release],
        };
        let fits = |version: &Version| Channel::of(version) <= wanted;
        let number = |version: &Version| (version.major, version.minor, version.patch);
        let leads_there = |version: &Version| {
            number(version) == number(&self.version) && Channel::of(version) <= own
        };
        let newer = releases.iter().filter_map(|release| {
            let version = Version::parse(release["tag_name"].as_str()?).ok()?;
            let newer = version.cmp_precedence(&self.version).is_gt();
            (newer && (fits(&version) || leads_there(&version))).then_some((version, release))
        });
        let mut newer: Vec<_> = newer.collect();
        newer.sort_by(|(one, _), (other, _)| other.cmp_precedence(one));
        let installs = self.place.installs();
        let download = |release: &Value| download(release).filter(|_| installs);
        let is_there = newer.iter().any(|(version, _)| fits(version));
        let offers = |(version, _): &(Version, &Value)| fits(version) || !is_there;
        let usable = |newer: &(Version, &Value)| offers(newer) && download(newer.1).is_some();
        let chosen = newer.iter().position(usable);
        let chosen = chosen.or_else(|| newer.iter().position(offers));
        let chosen = chosen.unwrap_or_default();
        let notes = newer.iter().skip(chosen).map(|(version, release)| {
            let notes = release["body"].as_str().unwrap_or_default();
            // The line with the links for a first installation is not needed here.
            let rest = notes.strip_prefix("**Download:**");
            let rest = rest.and_then(|rest| rest.split_once("\n\n"));
            (
                version.clone(),
                rest.map_or(notes, |(_, rest)| rest).to_owned(),
            )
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
            .tls_config(system::tls())
            .build()
            .into();
        agent.get(address).call()
    }

    /// Get a newer version. Returns what a restart starts then.
    ///
    /// This version stays until the new one is complete and has the right contents.
    ///
    /// # Errors
    /// Fails if that does not work, or if it was stopped.
    pub fn install(&self, update: &Update, control: &Control<'_>) -> Result<Self, Failure> {
        let Some(download) = update.download.as_ref().filter(|_| self.place.installs()) else {
            let reason = tr!("The new version has nothing that this one can install");
            return Err(Failure::Failed(reason.to_owned()));
        };
        Ok(Self {
            place: self.place.install(self, update, download, control)?,
            version: update.version.clone(),
            releases: self.releases.clone(),
        })
    }

    /// Whether a restart still finds what it needs, which the user can move at any time.
    ///
    /// # Errors
    /// Fails with what is wrong if it does not.
    pub fn check(&self) -> Result<(), Failure> {
        self.place.check()
    }

    /// Write a newer version into `file`, and compare it with what the release says about it.
    fn download(
        &self,
        download: &Download,
        file: &mut File,
        control: &Control<'_>,
        unwritten: &impl Fn(io::Error) -> Failure,
    ) -> Result<(), Failure> {
        let unread = |error: &dyn Display| failed(tr!("Could not download the new version"), error);
        let answer = self
            .get(&download.address)
            .map_err(|error| unread(&error))?;
        let mut answer = answer.into_body().into_reader();
        let mut digest = Checksum::new(ChecksumType::Sha256).expect("GLib knows SHA-256");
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
        if there != download.size || digest.string().as_deref() != Some(&*download.digest) {
            return Err(unread(&tr!(
                // Translators: In “Could not download the new version: {why}”. “it” is the download.
                "it is not complete, or damaged"
            )));
        }
        Ok(())
    }
}

/// What a release has for this system, if it is described as this version expects it.
fn download(release: &Value) -> Option<Download> {
    let assets = release["assets"].as_array()?;
    let asset = assets.iter().find(|asset| asset["name"] == system::ASSET)?;
    let digest = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    Some(Download {
        size: asset["size"].as_u64()?,
        address: asset["browser_download_url"].as_str()?.to_owned(),
        digest: digest.to_owned(),
    })
}

#[cfg(test)]
mod github;
#[cfg(test)]
mod tests;
