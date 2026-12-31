//! The app as an AppImage or a package that the system updates.
//!
//! An AppImage is a single file, which is mounted while the app runs. Another file can take its
//! place meanwhile, and the app goes on from the old one until it ends.

use std::{
    env,
    fs::{self, File},
    io::{self, Read},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

use ureq::tls::TlsConfig;

use super::{App, Control, Download, Failure, Update, failed, lost};
use crate::{issues::access_reason, tr};

/// The name that the AppImage has in every release.
pub(super) const ASSET: &str = "Media_Organizer-x86_64.AppImage";

/// How long a new version can take to say which one it is.
pub(super) const START: Duration = Duration::from_mins(1);

/// The AppImage or the launcher of an installed package.
#[derive(Clone, Debug)]
pub(super) struct Place {
    pub(super) path: PathBuf,
    /// The device and the number of the file, which another file does not have.
    file: (u64, u64),
}

/// Only the package manager can replace this launcher and the files in the private folder.
pub(super) const LAUNCHER: &str = "/usr/bin/media-organizer";
const PACKAGE: &str = "/usr/lib/media-organizer";

/// Which copy to start, with the folder that `AppRun` gets its libraries and translations from.
fn bundle(
    program: &Path,
    folder: Option<PathBuf>,
    image: Option<PathBuf>,
) -> Option<(PathBuf, PathBuf)> {
    // Even a terminal in another AppImage can have APPIMAGE and APPDIR set. The program itself
    // tells us if the package started it. Linux adds the suffix after an upgrade while it runs.
    let binary = Path::new(PACKAGE).join("usr/bin/media-organizer");
    if program == binary || program == binary.with_file_name("media-organizer (deleted)") {
        return Some((LAUNCHER.into(), PACKAGE.into()));
    }
    let folder = fs::canonicalize(folder?).ok()?;
    let image = image?;
    program.starts_with(&folder).then_some((image, folder))
}

pub(super) fn bundled() -> Option<(PathBuf, PathBuf)> {
    bundle(
        &env::current_exe().ok()?,
        env::var_os("APPDIR").map(Into::into),
        env::var_os("APPIMAGE").map(Into::into),
    )
}

/// The program to start this copy again.
pub(super) fn running() -> Option<PathBuf> {
    Some(bundled()?.0)
}

/// Start the AppImage or package through its launcher, or run the program itself.
pub(super) fn program() -> io::Result<PathBuf> {
    running().map_or_else(env::current_exe, Ok)
}

/// Become the program in a file. This only returns if that did not work.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
pub(super) fn start(path: &Path) -> io::Result<()> {
    // An open file, such as that of the player, would stay open in the new process. An AppImage is
    // mounted for as long as one of its files is.
    // SAFETY: This only marks file descriptors, and nothing uses them once this process has become
    // another program. If it does not, they are as open as before.
    let marked = unsafe {
        libc::close_range(
            3,
            libc::c_uint::MAX,
            libc::CLOSE_RANGE_CLOEXEC.cast_signed(),
        )
    };
    if marked != 0 {
        return Err(io::Error::last_os_error());
    }
    Err(crate::environment::command(path).exec())
}

/// The certificates that Mozilla trusts, as the ones of the system are not in the same place
/// everywhere.
pub(super) fn tls() -> TlsConfig {
    TlsConfig::default()
}

/// The device and the number of a file. A link is not one: an update would only replace that.
fn mark(path: &Path) -> io::Result<(u64, u64)> {
    let found = fs::symlink_metadata(path)?;
    if found.is_file() {
        Ok((found.dev(), found.ino()))
    } else {
        Err(io::Error::other(tr!(
            // Translators: The path of the AppImage no longer points to a file.
            "not a file"
        )))
    }
}

impl Place {
    pub(super) fn new(path: PathBuf) -> io::Result<Self> {
        let file = mark(&path)?;
        Ok(Self { path, file })
    }

    /// Whether a newer version can take the place of this one.
    pub(super) fn installs(&self) -> bool {
        self.path != Path::new(LAUNCHER)
    }

    /// Put a newer version in the place of this one.
    ///
    /// The old file stays until the new one has started as well.
    pub(super) fn install(
        &self,
        app: &App,
        update: &Update,
        download: &Download,
        control: &Control<'_>,
    ) -> Result<Self, Failure> {
        let folder = self.path.parent().unwrap_or(Path::new("/"));
        let unwritten = |error: io::Error| {
            let what = tr!("Could not write to {folder}", folder = folder.display());
            failed(what, access_reason(&error))
        };
        // This is deleted again if anything goes wrong.
        let new = tempfile::Builder::new()
            .prefix(".media-organizer-")
            .suffix(".new")
            .tempfile_in(folder);
        let (mut file, new) = new.map_err(unwritten)?.into_parts();
        app.download(download, &mut file, control, &unwritten)?;
        let before =
            fs::metadata(&self.path).map_err(|error| Failure::Failed(lost(&self.path, &error)))?;
        let mode = before.permissions().mode() & 0o777;
        let mode = fs::Permissions::from_mode(mode);
        file.set_permissions(mode).map_err(unwritten)?;
        file.sync_all().map_err(unwritten)?;
        // A file that is open for writing cannot be started.
        drop(file);

        let says = says(&new, START).map_err(|error| {
            let what = tr!("The new version does not start on this system");
            failed(what, access_reason(&error))
        })?;
        // The name before the version can be another one some day.
        let version = says.rsplit(' ').next();
        if version != Some(&update.version.to_string()) {
            let reason = tr!("The file that was downloaded is not the version that it should be");
            return Err(Failure::Failed(reason.to_owned()));
        }
        if control.stop.load(Ordering::Relaxed) {
            return Err(Failure::Stopped);
        }
        self.check()?;
        let file = mark(&new).map_err(unwritten)?;
        new.persist(&self.path).map_err(|error| {
            let reason = access_reason(&error.error);
            failed(
                tr!("Could not replace {file}", file = self.path.display()),
                reason,
            )
        })?;
        // The new version is there. After a power cut it can still be the old one.
        let _ = File::open(folder).and_then(|folder| folder.sync_all());
        Ok(Self {
            file,
            path: self.path.clone(),
        })
    }

    /// Whether the file is still the one that this knows, which the user can replace at any time.
    pub(super) fn check(&self) -> Result<(), Failure> {
        match mark(&self.path) {
            Ok(found) if found == self.file => Ok(()),
            Ok(_) => {
                let reason = tr!("There is another file by now. Close the app, and open that one");
                Err(failed(self.path.display(), reason))
            }
            Err(error) => Err(Failure::Failed(lost(&self.path, &error))),
        }
    }

    /// Become the version in the file. This only returns if that did not work.
    pub(super) fn start(&self) -> io::Result<()> {
        start(&self.path)
    }
}

/// What a program prints as its version.
pub(super) fn says(program: &Path, limit: Duration) -> io::Result<String> {
    let start = Instant::now();
    let mut child = loop {
        let child = crate::environment::command(program)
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
                return Err(io::Error::other(tr!(
                    // Translators: In “The new version does not start on this system: {why}”.
                    // “it” is the new version of Media Organizer.
                    "it does not answer"
                )));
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
mod tests {
    use super::*;

    #[test]
    fn the_installed_program_takes_precedence_over_an_inherited_appimage() {
        let folder = tempfile::tempdir().unwrap();
        let image = folder.path().join("another.AppImage");
        let find =
            |program: &Path| bundle(program, Some(folder.path().into()), Some(image.clone()));
        let installed = Path::new(PACKAGE).join("usr/bin/media-organizer");
        let package = Some((LAUNCHER.into(), PACKAGE.into()));
        assert_eq!(bundle(&installed, None, None), package);
        assert_eq!(find(&installed), package);
        assert_eq!(
            find(&installed.with_file_name("media-organizer (deleted)")),
            package
        );
        assert_eq!(find(Path::new("/usr/local/bin/media-organizer")), None);
        let mounted = folder.path().join("usr/bin/media-organizer");
        assert_eq!(
            find(&mounted),
            Some((image, folder.path().canonicalize().unwrap()))
        );
    }
}
