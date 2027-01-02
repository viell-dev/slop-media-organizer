//! The parts of a save that know Unix permissions and attributes.

use std::{
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

use rustix::{
    fs::{
        AtFlags, CWD, FsWord, RenameFlags, StatxFlags, XattrFlags, fgetxattr, fgetxattr_query,
        flistxattr, flistxattr_query, fremovexattr, fsetxattr, fstatfs, fsync, renameat_with,
        statx,
    },
    io::Errno,
};

use super::{Copying, Error, Pending, cannot_create};
use crate::pending;

// Mode bits alone can grant the wrong access when the source has named ACL entries
// or the new file inherited a default ACL from its parent.
const ACL: &str = "system.posix_acl_access";

fn acl(file: &File) -> io::Result<Option<Vec<u8>>> {
    match fgetxattr_query(file, ACL) {
        Ok(len) => {
            let mut bytes = vec![0; len];
            let read = fgetxattr(file, ACL, bytes.as_mut_slice())?;
            bytes.truncate(read);
            Ok(Some(bytes))
        }
        Err(Errno::NODATA | Errno::NOTSUP) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Give something another path on its drive, where nothing is yet.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // A share can still remember a file by another spelling of its name or folder.
        Err(Errno::EXIST) => rename_if_gone(from, to),
        // Some network drives cannot look and rename in one go. Only another program that takes the
        // same name in between would lose its file.
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => match to.symlink_metadata() {
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
            Err(error) => Err(error),
        },
        result => Ok(result?),
    }
}

/// Try a name that seemed taken only if the drive now says it is free.
fn rename_if_gone(from: &Path, to: &Path) -> io::Result<()> {
    let flags = AtFlags::STATX_FORCE_SYNC | AtFlags::SYMLINK_NOFOLLOW;
    let found = statx(CWD, to, flags, StatxFlags::BASIC_STATS);
    // On CIFS, the first lookup can report the name gone but leave it in the cache. A second
    // lookup clears it. Looking up the source in between can make the stale name valid again.
    if matches!(found, Err(Errno::NOENT))
        && to
            .symlink_metadata()
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
    {
        // Someone can take it before the retry. Never fall back to a plain rename here.
        return Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?);
    }
    Err(Errno::EXIST.into())
}

/// Give a new file its name, where nothing is yet.
pub(crate) fn place(new: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, new, CWD, to, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => place_in_steps(new, to),
        result => Ok(result?),
    }
}

/// Do the same on network drives that cannot look and rename in one go. An empty file gets the name
/// first, which fails if anything else has it.
fn place_in_steps(new: &Path, to: &Path) -> io::Result<()> {
    File::create_new(to)?;
    fs::rename(new, to).inspect_err(|_| {
        let _ = fs::remove_file(to);
    })
}

/// The drives that have either the old or the new file at any moment while one takes the place of the
/// other, by the numbers that Linux gives their file systems: ext4, Btrfs and XFS, and what CIFS,
/// SMB and NFS mount, where that is up to the server. Writing at once would only make saves slower.
const SAFE: [FsWord; 6] = [
    0xef53,
    0x9123_683e,
    0x5846_5342,
    0xff53_4d42,
    0xfe53_4d42,
    0x6969,
];

/// The number of FAT.
const FAT: FsWord = 0x4d44;

/// What a drive needs for a file to take the place of another one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Drive {
    /// It is one of those in [`SAFE`].
    Safe,
    Fat,
    /// It can have neither of the two files for a while, or does not say what it is.
    Other,
}

impl Drive {
    /// Ask for the drive of a file. A share can take long to answer.
    pub(crate) fn of(file: &File) -> Self {
        match fstatfs(file).map(|drive| drive.f_type) {
            Ok(FAT) => Self::Fat,
            Ok(number) if SAFE.contains(&number) => Self::Safe,
            _ => Self::Other,
        }
    }

    /// Keep the file that is to be replaced open where that helps. FAT gives the space of a file
    /// away once nothing has it open, and the drive can know that before it knows the new file.
    pub(super) fn keep(self, source: File) -> Option<File> {
        (self == Self::Fat).then_some(source)
    }

    /// Have the drive write that a file took the place of another one, if it could otherwise have
    /// neither of them when it is pulled out. Linux writes that up to a minute later on FAT and
    /// NTFS.
    ///
    /// # Errors
    /// Fails if the drive cannot write it, such as when it is gone.
    pub(crate) fn sync(self, file: &Path) -> io::Result<()> {
        if self == Self::Safe {
            return Ok(());
        }
        File::open(file)?.sync_all()?;
        // The folder can still have the name of the copy, for the same content.
        let folder = file.parent().ok_or(io::ErrorKind::InvalidFilename)?;
        match fsync(File::open(folder)?) {
            // Not every drive writes a folder on its own.
            Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => Ok(()),
            result => Ok(result?),
        }
    }
}

/// Put the copy in the place of the file.
pub(super) fn replace(copy: &Path, target: &Path) -> io::Result<()> {
    fs::rename(copy, target)
}

/// Give a copy the attributes that programs have set on a file.
pub(crate) fn user_attributes(source: &File, copy: &File) -> io::Result<()> {
    let len = match flistxattr_query(source) {
        Ok(0) | Err(Errno::NOTSUP) => return Ok(()),
        result => result?,
    };
    let mut names = vec![0; len];
    let count = flistxattr(source, names.as_mut_slice())?;
    for name in names[..count]
        .split(|&b| b == 0)
        .filter(|n| n.starts_with(b"user."))
    {
        let mut bytes = vec![0; fgetxattr_query(source, name)?];
        let read = fgetxattr(source, name, bytes.as_mut_slice())?;
        fsetxattr(copy, name, &bytes[..read], XattrFlags::empty())?;
    }
    Ok(())
}

/// Open the file that is to be replaced.
pub(super) fn open(target: &Path) -> io::Result<File> {
    File::options().read(true).write(true).open(target)
}

pub(super) fn check_kind(stat: &fs::Metadata) -> Result<(), Error> {
    if !stat.is_file() || stat.mode() & 0o7000 != 0 {
        return Err(Error::FileKind);
    }
    Ok(())
}

/// Copy the content of a file to a new one in the same folder, which only the user can access.
pub(super) fn copy(source: &File, target: &Path, copying: &Copying<'_>) -> Result<Pending, Error> {
    let folder = target.parent().ok_or(Error::FileKind)?;
    let (mut copy, pending) = pending::create(folder, |path| {
        File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
    })
    .map_err(cannot_create)?;
    let [stat, temp] = [source, &copy].map(File::metadata);
    let (stat, temp) = (stat?, temp?);
    if stat.uid() != temp.uid() || stat.gid() != temp.gid() {
        return Err(Error::Ownership);
    }
    copy_contents(source, &mut copy, stat.len(), copying)?;
    Ok(pending)
}

/// How much is copied before `copying` is told of it. An old drive takes less than a second for this.
const STEP: u64 = 16 << 20;

fn copy_contents(
    mut source: impl Read,
    copy: &mut File,
    size: u64,
    copying: &Copying<'_>,
) -> Result<(), Error> {
    let mut copied = 0;
    loop {
        let step = io::copy(&mut source.by_ref().take(STEP), copy)?;
        copied += step;
        if !copying(copied) {
            return Err(Error::Stopped);
        }
        if step < STEP {
            break;
        }
    }
    if copied != size {
        return Err(Error::SizeChanged);
    }
    Ok(())
}

/// Give the copy everything else that the file has, and have it written to the drive.
pub(super) fn finish(source: &File, copy: &Path) -> io::Result<()> {
    let copy = File::options().read(true).write(true).open(copy)?;
    if let Some(bytes) = acl(source)? {
        fsetxattr(&copy, ACL, &bytes, XattrFlags::empty())?;
    } else if acl(&copy)?.is_some() {
        fremovexattr(&copy, ACL)?;
    }
    user_attributes(source, &copy)?;
    copy.set_permissions(source.metadata()?.permissions())?;
    copy.sync_all()
}

#[cfg(test)]
mod tests {
    use std::{
        cell::RefCell,
        os::unix::fs::{FileExt, PermissionsExt},
    };

    use super::{
        super::tests::{Failure, read, title},
        *,
    };
    use crate::tags::tests::fixture;

    #[test]
    fn refuse_setuid() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o4644))?;
        assert!(matches!(
            title(&read(&path)?).save(&path),
            Err(Error::FileKind)
        ));
        Ok(())
    }

    #[test]
    fn a_new_file_takes_no_name_that_is_in_use() -> Result<(), Failure> {
        let dir = tempfile::tempdir()?;
        let [new, name] = ["new", "name"].map(|name| dir.path().join(name));
        for place in [place, place_in_steps] {
            fs::write(&new, "new")?;
            place(&new, &name)?;
            assert!(!new.exists());
            fs::write(&new, "other")?;
            let error = place(&new, &name).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(&name)?, b"new");
            fs::remove_file(&name)?;
            fs::remove_file(&new)?;
            place(&new, &name).unwrap_err();
            assert!(!name.exists());
        }
        Ok(())
    }

    #[test]
    fn a_drive_that_says_nothing_has_to_write_the_file() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        for drive in [Drive::of(&File::open(&path)?), Drive::Fat, Drive::Other] {
            drive.sync(&path)?;
        }
        // Linux has many file systems that the app does not know, such as this one.
        assert_eq!(Drive::of(&File::open("/proc/version")?), Drive::Other);
        fs::remove_file(&path)?;
        Drive::Safe.sync(&path)?;
        for drive in [Drive::Fat, Drive::Other] {
            let error = drive.sync(&path).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
        }
        Ok(())
    }

    #[test]
    fn refuse_non_regular() -> Result<(), Failure> {
        let dir = tempfile::tempdir()?;
        let fifo = dir.path().join("pipe");
        rustix::fs::mkfifoat(
            rustix::fs::CWD,
            &fifo,
            rustix::fs::Mode::from_raw_mode(0o600),
        )?;
        assert!(matches!(
            check_kind(&fs::metadata(fifo)?),
            Err(Error::FileKind)
        ));
        Ok(())
    }

    #[test]
    fn refuse_group_change() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let group = fs::metadata(&path)?.gid();
        let groups = std::process::Command::new("id").arg("-G").output()?;
        assert!(groups.status.success());
        let Some(other) = std::str::from_utf8(&groups.stdout)?
            .split_whitespace()
            .map(|s| s.parse::<u32>().unwrap())
            .find(|&gid| gid != group)
        else {
            eprintln!("Skipping group-change check because no second group is available");
            return Ok(());
        };
        std::os::unix::fs::chown(dir.path(), None, Some(other))?;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o2700))?;
        assert!(matches!(
            title(&read(&path)?).save(&path),
            Err(Error::Ownership)
        ));
        Ok(())
    }

    #[test]
    fn reject_short_copy() {
        let mut file = tempfile::tempfile().unwrap();
        assert!(matches!(
            copy_contents(&b"abc"[..], &mut file, 4, &|_| true),
            Err(Error::SizeChanged)
        ));
    }

    #[test]
    fn a_large_file_is_copied_in_steps() -> Result<(), Failure> {
        for size in [2 * STEP, 2 * STEP + 5] {
            let (source, mut copy) = (tempfile::tempfile()?, tempfile::tempfile()?);
            source.set_len(size)?;
            source.write_at(b"last", size - 4)?;
            let steps = RefCell::new(Vec::new());
            copy_contents(&source, &mut copy, size, &|copied| {
                steps.borrow_mut().push(copied);
                true
            })?;
            assert_eq!(steps.into_inner(), [STEP, 2 * STEP, size]);
            let mut last = [0; 4];
            copy.read_exact_at(&mut last, size - 4)?;
            assert_eq!((&last, copy.metadata()?.len()), (b"last", size));
        }
        Ok(())
    }

    #[test]
    fn preserve_user_attributes() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        let name = "user.baloo.rating";
        let value = b"8\0\xff";
        fsetxattr(File::open(&path)?, name, value, XattrFlags::empty())?;
        let check = || -> Result<(), Failure> {
            let mut bytes = [0; 3];
            assert_eq!(fgetxattr(File::open(&path)?, name, &mut bytes[..])?, 3);
            assert_eq!(&bytes, value);
            Ok(())
        };
        title(&read(&path)?).save(&path)?;
        check()
    }

    #[test]
    fn preserve_acl() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac").unwrap();
        assert!(
            std::process::Command::new("setfacl")
                .args(["-m", "u:65534:r--"])
                .arg(&path)
                .status()?
                .success()
        );
        let initial = acl(&File::open(&path)?)?;
        assert!(initial.is_some());
        title(&read(&path)?).save(&path)?;
        assert_eq!(acl(&File::open(&path)?)?, initial);
        Ok(())
    }
}
