//! What tests need of the system, in the way that each one has it.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

/// Make a symbolic link to a file or folder. Windows only lets administrators do this, unless its
/// developer mode is on.
pub(crate) fn symlink(to: impl AsRef<Path>, link: impl AsRef<Path>) -> io::Result<()> {
    #[cfg(windows)]
    {
        let (to, link) = (to.as_ref(), link.as_ref());
        if link.parent().unwrap().join(to).is_dir() {
            std::os::windows::fs::symlink_dir(to, link)
        } else {
            std::os::windows::fs::symlink_file(to, link)
        }
    }
    #[cfg(not(windows))]
    std::os::unix::fs::symlink(to, link)
}

/// A path as text with a slash between its names, also on Windows.
pub(crate) fn slashes(path: impl AsRef<Path>) -> String {
    let text = path.as_ref().to_str().unwrap();
    text.replace(std::path::MAIN_SEPARATOR, "/")
}

/// A path that was written with slashes, as the system gives it to the app.
pub(crate) fn native(path: &Path) -> PathBuf {
    path.components().collect()
}

/// A file name of these bytes. Where names have to be text, it has a replacement character for
/// each byte that is none.
pub(crate) fn name(bytes: &[u8]) -> OsString {
    #[cfg(windows)]
    {
        String::from_utf8_lossy(bytes).into_owned().into()
    }
    #[cfg(not(windows))]
    std::os::unix::ffi::OsStringExt::from_vec(bytes.to_vec())
}

/// A file name with something in the middle that is no text.
pub(crate) fn not_text(start: &str, end: &str) -> OsString {
    #[cfg(windows)]
    let middle: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0xd800]);
    #[cfg(not(windows))]
    let middle: OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![0xff]);
    [start.as_ref(), middle.as_os_str(), end.as_ref()]
        .into_iter()
        .collect()
}

/// A file or folder that nobody may read, or change, while this exists, except for root.
pub(crate) struct Locked<'a> {
    path: &'a Path,
    #[cfg(not(windows))]
    permissions: fs::Permissions,
}

impl<'a> Locked<'a> {
    pub(crate) fn new(path: &'a Path) -> Self {
        #[cfg(windows)]
        let denied = "(RD)";
        #[cfg(not(windows))]
        let denied = 0;
        Self::with(path, denied)
    }

    /// Let nobody change what is in a folder.
    pub(crate) fn unchanged(path: &'a Path) -> Self {
        #[cfg(windows)]
        let denied = "(WD,AD)";
        #[cfg(not(windows))]
        let denied = 0o555;
        Self::with(path, denied)
    }

    #[cfg(windows)]
    fn with(path: &'a Path, denied: &str) -> Self {
        icacls(path, "/deny", &format!("*S-1-1-0:{denied}"));
        Self { path }
    }

    #[cfg(not(windows))]
    fn with(path: &'a Path, mode: u32) -> Self {
        let permissions = fs::metadata(path).unwrap().permissions();
        let locked = std::os::unix::fs::PermissionsExt::from_mode(mode);
        fs::set_permissions(path, locked).unwrap();
        Self { path, permissions }
    }

    /// Whether the system really keeps this user from reading it.
    pub(crate) fn holds(&self) -> bool {
        let path = self.path;
        if path.is_dir() {
            fs::read_dir(path).is_err()
        } else {
            fs::File::open(path).is_err()
        }
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        #[cfg(windows)]
        icacls(self.path, "/remove:d", "*S-1-1-0");
        #[cfg(not(windows))]
        fs::set_permissions(self.path, self.permissions.clone()).unwrap();
    }
}

#[cfg(windows)]
fn icacls(path: &Path, option: &str, who: &str) {
    let mut command = std::process::Command::new("icacls");
    let output = command.arg(path).args([option, who]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
}
