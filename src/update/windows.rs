//! The app as its installer for Windows has put it there.
//!
//! Windows lets nobody replace a program that runs. So an update only gets the installer of the
//! newer version, which does its work once the app has ended.

use std::{
    env,
    ffi::OsString,
    fs::{self, File},
    io,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

use tempfile::TempDir;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::{App, Control, Download, Failure, Update, failed, lost};
use crate::{PROGRAM, issues::access_reason, tr};

/// The name that the installer has in every release.
pub(super) const ASSET: &str = "Media_Organizer-x86_64-setup.exe";

/// The list of files that the installer leaves in the folder of the app, as `windows_setup.iss` has
/// it.
pub(super) const LIST: &str = "installed-files.txt";

/// How the names of the folders for downloads start.
const DOWNLOADS: &str = "media-organizer-update-";

/// How long an installer still runs at most after it has opened the app.
const REST: Duration = Duration::from_secs(10);

/// The folder that the app is in, which the installer or the `.zip` has made.
#[derive(Clone, Debug)]
pub(super) struct Place {
    folder: PathBuf,
    /// The installer of a newer version, once that was downloaded.
    pub(super) setup: Option<Arc<Setup>>,
}

/// An installer in a folder of its own, which is deleted with this. While the installer runs, Windows
/// does not allow that, and the next version does it.
#[derive(Debug)]
pub(super) struct Setup {
    pub(super) path: PathBuf,
    /// Nobody can change or delete the file while it is open here.
    _file: File,
    _folder: TempDir,
}

/// The folder of the app that this process runs from, if that was packaged.
pub(super) fn running() -> Option<PathBuf> {
    let program = env::current_exe().ok()?;
    let folder = program.parent()?.parent()?;
    // Every package has its documentation there, and no build from source has.
    let documentation = folder.join("share/doc").join(PROGRAM);
    if !documentation.is_dir() {
        return None;
    }
    thread::spawn(|| {
        // What this process downloads is not among these.
        let old = downloads(&env::temp_dir());
        thread::sleep(REST);
        for folder in old {
            // One that is in use stays.
            let _ = fs::remove_dir_all(folder);
        }
    });
    Some(folder.to_owned())
}

/// What starts this copy of the app.
pub(super) fn program() -> io::Result<PathBuf> {
    env::current_exe()
}

/// Start a program, which goes on after this process has ended.
pub(super) fn start(path: &Path) -> io::Result<()> {
    crate::environment::command(path).spawn().map(drop)
}

/// The folders in this one with what the app has downloaded.
pub(super) fn downloads(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let is_download = |name: OsString| name.as_encoded_bytes().starts_with(DOWNLOADS.as_bytes());
    let entries = entries.filter(|entry| is_download(entry.file_name()));
    entries.map(|entry| entry.path()).collect()
}

/// What Windows trusts. That includes the virus scanners and companies that look into connections.
pub(super) fn tls() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

impl Place {
    pub(super) fn new(folder: PathBuf) -> io::Result<Self> {
        fs::read_dir(&folder)?;
        Ok(Self {
            folder,
            setup: None,
        })
    }

    /// Whether an installer can replace this copy: it has to be one that an installer has made, in a
    /// folder that the app can write to, as the installer has the same rights.
    pub(super) fn installs(&self) -> bool {
        self.folder.join(LIST).is_file() && tempfile::tempfile_in(&self.folder).is_ok()
    }

    /// Download the installer of a newer version. It is opened by [`Self::start`].
    pub(super) fn install(
        &self,
        app: &App,
        _: &Update,
        download: &Download,
        control: &Control<'_>,
    ) -> Result<Self, Failure> {
        let unwritten = |error: io::Error| {
            let what = tr!(
                "Could not write to {folder}",
                folder = env::temp_dir().display()
            );
            failed(what, access_reason(&error))
        };
        let folder = tempfile::Builder::new().prefix(DOWNLOADS).tempdir();
        let folder = folder.map_err(unwritten)?;
        let path = folder.path().join(ASSET);
        let mut file = File::create_new(&path).map_err(unwritten)?;
        app.download(download, &mut file, control, &unwritten)?;
        // A file that is open for writing cannot be started.
        drop(file);
        let mut options = File::options();
        let file = options.read(true).share_mode(FILE_SHARE_READ.0).open(&path);
        let setup = Setup {
            _file: file.map_err(unwritten)?,
            path,
            _folder: folder,
        };
        Ok(Self {
            folder: self.folder.clone(),
            setup: Some(Arc::new(setup)),
        })
    }

    /// Whether the installer is still there. The drive with it can be gone.
    pub(super) fn check(&self) -> Result<(), Failure> {
        let Some(setup) = &self.setup else {
            return Ok(());
        };
        let found = fs::metadata(&setup.path);
        found
            .map(drop)
            .map_err(|error| Failure::Failed(lost(&setup.path, &error)))
    }

    /// Start the installer, which waits until the app has ended, and opens it at the end.
    pub(super) fn start(&self) -> io::Result<()> {
        let Some(setup) = &self.setup else {
            return Err(io::Error::other(tr!(
                // Translators: In “Could not start the new version: {error}”.
                "there is no installer"
            )));
        };
        let option = |name: &str, path: PathBuf| {
            let mut option = OsString::from(name);
            option.push(path);
            option
        };
        let program = self.folder.join("bin").join(PROGRAM);
        crate::environment::command(&setup.path)
            .args(["/SILENT", "/NORESTART"])
            .arg(option("/DIR=", self.folder.clone()))
            .arg(option("/OPEN=", program.with_extension("exe")))
            .spawn()
            .map(drop)
    }
}
