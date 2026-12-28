//! Where the system mounts drives, from `/etc/fstab` and the kernel's list of mounts.

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

/// A drive that `/etc/fstab` names a folder for, whether or not it is mounted.
struct Drive {
    /// What is mounted, such as a device or a network address.
    source: OsString,
    /// The folder it is mounted at.
    folder: PathBuf,
    /// The name it is to be shown by, if one is given.
    name: Option<OsString>,
}

/// A folder in the kernel's list of mounts.
struct Mount {
    folder: PathBuf,
    /// Whether this only stands for a drive, which is mounted there once the folder is opened.
    automatic: bool,
    /// The desktop mounts its shares as separate folders under one FUSE mount.
    gvfs: bool,
}

/// The drives in `/etc/fstab`, none if that cannot be read.
fn drives() -> Vec<Drive> {
    table(&fs::read("/etc/fstab").unwrap_or_default())
}

/// The folders of the drives in `/etc/fstab` that are not mounted, by their real paths.
pub(crate) fn unmounted() -> Vec<PathBuf> {
    // Without the kernel's list, no drive is known to be mounted.
    let mounts = mounts(&fs::read("/proc/self/mountinfo").unwrap_or_default());
    let folders = drives().into_iter().map(|drive| {
        // This opens no folder, so it mounts nothing.
        real_path(&drive.folder)
    });
    folders
        .filter(|folder| !is_mounted(folder, &mounts))
        .collect()
}

/// The drives that are mounted now.
pub(crate) struct Mounts(Vec<Mount>);

impl Mounts {
    pub(crate) fn now() -> Self {
        Self(mounts(
            &fs::read("/proc/self/mountinfo").unwrap_or_default(),
        ))
    }

    /// The folder where the drive of a path is mounted.
    pub(crate) fn of(&self, path: &Path) -> PathBuf {
        let path = real_path(path);
        let around = self
            .0
            .iter()
            .filter(|mount| path.starts_with(&mount.folder));
        let Some(mount) = around.max_by_key(|mount| mount.folder.as_os_str().len()) else {
            return "/".into();
        };
        if mount.gvfs
            && let Some(share) = share(&mount.folder, &path)
        {
            return share;
        }
        mount.folder.clone()
    }

    /// Whether a drive is mounted at this folder.
    pub(crate) fn has(&self, folder: &Path) -> bool {
        folder == Path::new("/")
            || is_mounted(folder, &self.0)
            || folder.parent().is_some_and(|parent| self.is_gvfs(parent)) && folder.is_dir()
    }

    pub(crate) fn is_gvfs(&self, folder: &Path) -> bool {
        self.0
            .iter()
            .any(|mount| mount.gvfs && mount.folder == folder)
    }
}

/// The first folder under the common mount identifies the share, also when the album is gone.
pub(crate) fn share(root: &Path, path: &Path) -> Option<PathBuf> {
    let name = path.strip_prefix(root).ok()?.iter().next()?;
    Some(root.join(name))
}

/// The folder of a drive that is mounted in `folder`, which is to be a real path, or that is mounted
/// at it. A drive counts that is only mounted once someone opens its folder.
///
/// # Errors
///
/// Returns why the kernel's list could not be read.
pub(crate) fn mounted_in(folder: &Path) -> io::Result<Option<PathBuf>> {
    let mounts = mounts(&fs::read("/proc/self/mountinfo")?).into_iter();
    let folders = mounts.map(|mount| mount.folder);
    let within = folders.filter(|mount| mount.starts_with(folder));
    // The folder itself comes first.
    Ok(within.min_by_key(|mount| mount.as_os_str().len()))
}

/// Whether a drive has the same [number] each time that it is connected.
pub(crate) const NUMBERED: bool = false;

/// The number of the drive at a folder, if it is the same each time that the drive is connected.
/// Linux gives a drive any number. The folder where it is mounted usually has its name instead.
pub(crate) fn number(_folder: &Path) -> Option<u64> {
    None
}

/// The path of a folder without symbolic links. As much of it as does not exist stays as it is.
fn real_path(folder: &Path) -> PathBuf {
    let mut known = folder.ancestors();
    let real = known.find_map(|known| {
        let rest = folder.strip_prefix(known).ok()?;
        Some(fs::canonicalize(known).ok()?.join(rest))
    });
    real.unwrap_or_else(|| folder.to_owned())
}

fn is_mounted(folder: &Path, mounts: &[Mount]) -> bool {
    mounts
        .iter()
        .any(|mount| mount.folder == folder && !mount.automatic)
}

/// Open the folder of a drive that the system mounts as soon as someone does, given the name
/// the desktop shows the drive by and its device file if it has one. Return whether the system
/// has such a drive, which is mounted then. It has none if several could be meant.
///
/// This blocks for as long as the system takes, which can be a minute for a network share that
/// does not answer.
///
/// # Errors
///
/// Returns why the folder could not be opened, or the kernel's list not read.
pub fn open_automatic(name: &str, device: Option<&Path>) -> io::Result<bool> {
    let mounts = mounts(&fs::read("/proc/self/mountinfo")?);
    let drives = drives();
    let Some(folder) = automatic(&drives, &mounts, name, device) else {
        return Ok(false);
    };
    // Reading the first entry is what some network shares fail at.
    fs::read_dir(folder)?.next().transpose()?;
    Ok(true)
}

/// The folder where a drive is mounted once that is opened, as [`open_automatic`] describes.
fn automatic<'a>(
    drives: &'a [Drive],
    mounts: &[Mount],
    name: &str,
    device: Option<&Path>,
) -> Option<&'a Path> {
    let mut meant = drives.iter().filter(|drive| match device {
        Some(device) => drive.device().as_deref() == Some(device),
        None => !drive.is_local() && drive.is_called(name),
    });
    let folder = &meant.next()?.folder;
    let watched = mounts
        .iter()
        .any(|mount| mount.folder == *folder && mount.automatic);
    (meant.next().is_none() && watched).then_some(folder)
}

impl Drive {
    fn is_called(&self, name: &str) -> bool {
        let known = self.name.as_deref().or(self.folder.file_name());
        known.is_some_and(|known| known.to_string_lossy() == name)
    }

    /// Whether this is a device of the computer rather than a network share.
    fn is_local(&self) -> bool {
        self.source.as_bytes().starts_with(b"/dev/") || self.udev_link().is_some()
    }

    /// The device file, if the drive is connected.
    fn device(&self) -> Option<PathBuf> {
        let link = self.udev_link().unwrap_or_else(|| (&self.source).into());
        // Looking at a folder that is mounted at another place could mount a drive.
        link.starts_with("/dev")
            .then(|| fs::canonicalize(link).ok())?
    }

    /// The link to the device file of a drive that is given by what identifies it.
    fn udev_link(&self) -> Option<PathBuf> {
        let (folder, id) = [
            (&b"UUID="[..], "by-uuid"),
            (b"LABEL=", "by-label"),
            (b"PARTUUID=", "by-partuuid"),
            (b"PARTLABEL=", "by-partlabel"),
        ]
        .into_iter()
        .find_map(|(kind, folder)| Some((folder, self.source.as_bytes().strip_prefix(kind)?)))?;
        Some(
            Path::new("/dev/disk")
                .join(folder)
                .join(OsStr::from_bytes(id)),
        )
    }
}

/// The drives in a file system table.
fn table(table: &[u8]) -> Vec<Drive> {
    let drives = fields(table).filter_map(|mut fields| {
        let device = fields.next()?;
        let folder = fields.next()?;
        let options = fields.nth(1).unwrap_or_default();
        let mut options = options.split(|byte| *byte == b',');
        let name = options.find_map(|option| option.strip_prefix(b"x-gvfs-name="));
        (!device.starts_with(b"#") && folder.starts_with(b"/")).then(|| Drive {
            source: unescape(device, b'\\', 3, 8),
            folder: unescape(folder, b'\\', 3, 8).into(),
            name: name.map(|name| unescape(name, b'%', 2, 16)),
        })
    });
    drives.collect()
}

/// The mounts in the kernel's list.
fn mounts(list: &[u8]) -> Vec<Mount> {
    let mounts = fields(list).filter_map(|mut fields| {
        let folder = fields.nth(4)?;
        // The type follows a lone dash, which comes after a varying number of fields.
        let mut rest = fields.skip_while(|field| *field != b"-");
        let kind = rest.nth(1)?;
        Some(Mount {
            automatic: kind == b"autofs",
            gvfs: kind == b"fuse.gvfsd-fuse",
            folder: unescape(folder, b'\\', 3, 8).into(),
        })
    });
    mounts.collect()
}

/// The fields of each line.
fn fields(table: &[u8]) -> impl Iterator<Item = impl Iterator<Item = &[u8]>> {
    table.split(|byte| *byte == b'\n').map(|line| {
        line.split(u8::is_ascii_whitespace)
            .filter(|field| !field.is_empty())
    })
}

/// Replace the escapes that stand for spaces and other special bytes: a `mark`, followed by
/// this number of `digits` in this `radix`.
fn unescape(field: &[u8], mark: u8, digits: usize, radix: u32) -> OsString {
    let mut bytes = Vec::with_capacity(field.len());
    let mut rest = field;
    while let Some((&byte, after)) = rest.split_first() {
        let code = (byte == mark)
            .then(|| after.get(..digits))
            .flatten()
            .and_then(|digits| str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, radix).ok());
        bytes.push(code.unwrap_or(byte));
        rest = if code.is_some() {
            &after[digits..]
        } else {
            after
        };
    }
    OsString::from_vec(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_system_table_names_folders_and_drives() {
        let drives = table(
            b"# <file system> <dir> <type>\n\
            UUID=1 / ext4 defaults 0 1\n\
            \n\
            \t//nas/My\\040Music\t/mnt/My\\040Music\\134x cifs noauto 0 0\n\
            UUID=2 none swap sw 0 0\n\
            #UUID=3 /old ext4\n\
            //nas/b /mnt/b cifs noauto,x-gvfs-name=My%20Share%,x-systemd.automount\n\
            //nas/c /mnt/c\n\
            UUID=4",
        );
        let called = |name: &str| {
            let drives = drives.iter().filter(|drive| drive.is_called(name));
            let folders = drives.map(|drive| drive.folder.to_str().unwrap());
            folders.collect::<Vec<_>>()
        };
        assert_eq!(drives.len(), 4);
        assert_eq!(drives[1].source, "//nas/My Music");
        assert_eq!(called("My Music\\x"), ["/mnt/My Music\\x"]);
        assert_eq!(called("My Share%"), ["/mnt/b"]);
        assert_eq!(called("b"), [""; 0], "it has another name");
        assert_eq!(called("c"), ["/mnt/c"]);
        assert_eq!(called(""), [""; 0]);
    }

    #[test]
    fn links_are_followed_as_far_as_a_path_exists() {
        let dir = tempfile::tempdir().unwrap();
        let real = fs::canonicalize(dir.path()).unwrap();
        fs::create_dir(real.join("Music")).unwrap();
        std::os::unix::fs::symlink("Music", real.join("Link")).unwrap();
        for (folder, path) in [
            ("Link", "Music"),
            ("Link/disk", "Music/disk"),
            ("Link/a/b", "Music/a/b"),
        ] {
            assert_eq!(real_path(&real.join(folder)), real.join(path));
        }
    }

    const MOUNTS: &[u8] = b"26 1 259:3 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p3 rw\n\
        44 26 0:38 / /mnt/My\\040Music rw,relatime shared:23 master:2 - autofs systemd-1 rw\n\
        45 26 0:39 / /mnt/other rw - autofs systemd-1 rw\n\
        46 45 0:40 / /mnt/other rw,relatime - cifs //nas/autofs rw\n\
        47";

    #[test]
    fn a_folder_that_waits_for_its_drive_is_not_mounted() {
        let mounts = mounts(MOUNTS);
        let mounted = |folder: &str| is_mounted(Path::new(folder), &mounts);
        assert!(mounted("/"));
        assert!(mounted("/mnt/other"));
        assert!(!mounted("/mnt/My Music"));
        assert!(!mounted("/mnt"));
    }

    #[test]
    fn the_nearest_mount_has_the_drive_of_a_path() {
        let mounts = Mounts(mounts(MOUNTS));
        for (path, folder) in [
            ("/", "/"),
            ("/no-such-folder/a", "/"),
            ("/mnt/other/a/b", "/mnt/other"),
            ("/mnt/others", "/"),
        ] {
            assert_eq!(mounts.of(Path::new(path)), Path::new(folder));
        }
        assert!(mounts.has(Path::new("/")) && mounts.has(Path::new("/mnt/other")));
        assert!(!mounts.has(Path::new("/mnt/My Music")));
        assert!(Mounts::now().has(&Mounts::now().of(Path::new("/proc"))));
    }

    #[test]
    fn each_desktop_share_is_a_drive_until_it_goes_away() {
        let dir = tempfile::tempdir().unwrap();
        let base = fs::canonicalize(dir.path()).unwrap();
        let root = base.join("gvfs");
        let share = root.join("smb-share:server=nas,share=music");
        let album = share.join("Album");
        fs::create_dir_all(&album).unwrap();
        let link = base.join("link");
        std::os::unix::fs::symlink(&album, &link).unwrap();
        let folder = root.to_str().unwrap().replace(' ', r"\040");
        let list = format!("1 1 0:1 / {folder} rw shared:1 - fuse.gvfsd-fuse gvfsd-fuse rw");
        let mounts = Mounts(mounts(list.as_bytes()));
        assert_eq!(mounts.of(&link), share);
        assert!(mounts.has(&share));
        fs::remove_dir(&album).unwrap();
        assert!(mounts.has(&share), "the user can delete an album");
        fs::remove_dir(&share).unwrap();
        fs::create_dir(root.join("another")).unwrap();
        assert!(mounts.has(&root));
        assert!(!mounts.has(&share));
        fs::create_dir(&share).unwrap();
        assert!(mounts.has(&share));
    }

    #[test]
    fn a_drive_is_opened_only_when_no_other_can_be_meant() {
        let mounts = mounts(
            b"1 1 0:1 / /nas1/Music rw - autofs systemd-1 rw\n\
            2 1 0:2 / /nas2/Music rw - autofs systemd-1 rw\n\
            3 1 0:3 / /nas1/Films rw - autofs systemd-1 rw\n\
            4 1 0:4 / /mnt/null rw - autofs systemd-1 rw\n",
        );
        let drives = table(
            b"//nas1/Music /nas1/Music cifs\n\
            //nas2/Music /nas2/Music cifs\n\
            //nas1/Films /nas1/Films cifs\n\
            //nas1/Manual /nas1/Manual cifs\n\
            UUID=1 /usb/Films ext4\n\
            /dev/null /mnt/null ext4\n",
        );
        let open = |name: &str, device: Option<&str>| {
            automatic(&drives, &mounts, name, device.map(Path::new))
        };
        assert_eq!(open("Music", None), None);
        assert_eq!(open("Films", None), Some(Path::new("/nas1/Films")));
        assert_eq!(open("Manual", None), None);
        assert_eq!(open("Other", None), None);
        // A device is known by its file. The name it is shown by can be its label.
        assert_eq!(
            open("Films", Some("/dev/null")),
            Some(Path::new("/mnt/null"))
        );
        assert_eq!(open("Films", Some("/dev/zero")), None);
        assert_eq!(open("null", None), None);
    }
}
