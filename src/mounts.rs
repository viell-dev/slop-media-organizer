//! Where the system mounts drives, from `/etc/fstab` and the kernel's list of mounts.

use std::{ffi::OsString, fs, io, os::unix::ffi::OsStringExt, path::PathBuf};

/// A drive that `/etc/fstab` names a folder for, whether or not it is mounted.
pub(crate) struct Drive {
    /// The folder it is mounted at.
    pub(crate) folder: PathBuf,
    /// The name it is to be shown by, if one is given.
    name: Option<OsString>,
}

/// The drives in `/etc/fstab`, none if that cannot be read.
pub(crate) fn drives() -> Vec<Drive> {
    table(&fs::read("/etc/fstab").unwrap_or_default())
}

/// Open the folder of a drive that the system mounts as soon as someone does, given the name
/// the desktop shows it by. Return whether the system has such a drive, which is mounted then.
///
/// This blocks for as long as the system takes, which can be a minute for a network share that
/// does not answer.
///
/// # Errors
///
/// Returns why the folder could not be opened, or the kernel's list not read.
pub fn open_automatic(name: &str) -> io::Result<bool> {
    let automatic = automatic(&fs::read("/proc/self/mountinfo")?);
    let folders = drives()
        .into_iter()
        .filter(|drive| drive.is_called(name) && automatic.contains(&drive.folder))
        .map(|drive| drive.folder);
    open_any(folders)
}

/// Open each folder and return whether there are any. Fail only if none can be opened.
fn open_any(folders: impl Iterator<Item = PathBuf>) -> io::Result<bool> {
    let mut result = Ok(false);
    for folder in folders {
        // Reading the first entry is what some network shares fail at.
        match fs::read_dir(folder).and_then(|mut entries| entries.next().transpose()) {
            Ok(_) => return Ok(true),
            Err(error) => result = Err(error),
        }
    }
    result
}

impl Drive {
    fn is_called(&self, name: &str) -> bool {
        let known = self.name.as_deref().or(self.folder.file_name());
        known.is_some_and(|known| known.to_string_lossy() == name)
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
            folder: unescape(folder, b'\\', 3, 8).into(),
            name: name.map(|name| unescape(name, b'%', 2, 16)),
        })
    });
    drives.collect()
}

/// The folders the kernel watches to have a drive mounted there once one is opened, given its
/// list of mounts.
fn automatic(mounts: &[u8]) -> Vec<PathBuf> {
    let folders = fields(mounts).filter_map(|mut fields| {
        let folder = fields.nth(4)?;
        // The type follows a lone dash, which comes after a varying number of fields.
        let mut rest = fields.skip_while(|field| *field != b"-");
        (rest.nth(1)? == b"autofs").then(|| unescape(folder, b'\\', 3, 8).into())
    });
    folders.collect()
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
    use std::path::Path;

    use super::*;

    #[test]
    fn the_file_system_table_names_folders_and_drives() {
        let drives = table(
            b"# <file system> <dir> <type>\n\
            UUID=1 / ext4 defaults 0 1\n\
            \n\
            \t//nas/Music\t/mnt/My\\040Music\\134x cifs noauto 0 0\n\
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
        assert_eq!(called("My Music\\x"), ["/mnt/My Music\\x"]);
        assert_eq!(called("My Share%"), ["/mnt/b"]);
        assert_eq!(called("b"), [""; 0], "it has another name");
        assert_eq!(called("c"), ["/mnt/c"]);
        assert_eq!(called(""), [""; 0]);
    }

    #[test]
    fn automatic_mounts_are_told_from_others() {
        let mounts = b"26 1 259:3 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p3 rw\n\
            44 26 0:38 / /mnt/My\\040Music rw,relatime shared:23 master:2 - autofs systemd-1 rw\n\
            45 26 0:39 / /mnt/other rw - autofs systemd-1 rw\n\
            46 44 0:40 / /mnt/autofs rw,relatime - cifs //nas/autofs rw\n\
            47";
        assert_eq!(
            automatic(mounts),
            [Path::new("/mnt/My Music"), Path::new("/mnt/other")]
        );
    }

    #[test]
    fn one_folder_that_opens_is_enough() {
        let dir = tempfile::tempdir().unwrap();
        let (there, gone) = (dir.path().to_owned(), dir.path().join("gone"));
        assert!(!open_any(std::iter::empty()).unwrap());
        assert!(open_any([there.clone()].into_iter()).unwrap());
        assert!(open_any([gone.clone(), there].into_iter()).unwrap());
        let error = open_any([gone].into_iter()).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
