//! What renaming needs of Linux.

use std::{
    fs::{self, File, Permissions},
    io,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};

use rustix::{
    fs::{
        Access, Advice, AtFlags, CWD, FallocateFlags, RenameFlags, StatVfs, StatVfsMountFlags,
        StatxFlags, access, fadvise, fallocate, fstatvfs, renameat_with, statvfs, statx, syncfs,
    },
    io::Errno,
};

use super::LONGEST_NAME;
use crate::tags::{is_cd, save::user_attributes};

/// Give something another path on its drive, where nothing is yet.
pub(in crate::rename) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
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

/// What tells a drive from the same one mounted at another place. Files cannot be renamed between
/// the two.
pub(in crate::rename) fn mount(folder: &Path) -> u64 {
    let mount = statx(CWD, folder, AtFlags::empty(), StatxFlags::MNT_ID);
    mount.map_or(0, |found| found.stx_mnt_id)
}

/// How much is left on the drive of a folder, if it says so.
pub(in crate::rename) fn left(folder: &Path) -> Option<u64> {
    let drive = statvfs(folder).ok().filter(|drive| drive.f_blocks > 0)?;
    Some(drive.f_bavail.saturating_mul(drive.f_frsize))
}

/// The longest name that the drive of a folder takes, in bytes.
pub(in crate::rename) fn longest_name(folder: &Path) -> usize {
    let found = statvfs(folder).ok();
    let found = found.and_then(|drive| usize::try_from(drive.f_namemax).ok());
    found.map_or(LONGEST_NAME, |longest| longest.clamp(32, LONGEST_NAME))
}

/// Fails if the user may not change what is in a folder.
pub(in crate::rename) fn can_change(folder: &Path) -> io::Result<()> {
    Ok(access(folder, Access::WRITE_OK | Access::EXEC_OK)?)
}

/// Make a new file for what is in another one, or for what takes its place if it is `rewritten`.
pub(in crate::rename) fn create(
    path: &Path,
    _original: (&File, &Path),
    _rewritten: bool,
) -> io::Result<File> {
    File::options().write(true).create_new(true).open(path)
}

/// Have the drive keep space for a new file, as far as it can.
pub(in crate::rename) fn reserve(file: &File, size: u64) -> io::Result<()> {
    match fallocate(file, FallocateFlags::empty(), 0, size) {
        // The drive cannot do this. Without enough space, writing fails instead.
        Err(Errno::NOTSUP | Errno::NOSYS | Errno::INVAL) => Ok(()),
        result => Ok(result?),
    }
}

/// Open a file that was written, to read it from the drive itself, and to change it.
pub(in crate::rename) fn reopen(path: &Path) -> io::Result<File> {
    let file = File::options().read(true).write(true).open(path)?;
    let _ = fadvise(&file, 0, None, Advice::DontNeed);
    Ok(file)
}

/// Give a copy what programs and the user have set on a file. Not every drive can have that, and
/// the file is as good without it.
#[expect(clippy::unnecessary_wraps, reason = "it can fail on Windows")]
pub(in crate::rename) fn keep_attributes(
    (source, path): (&File, &Path),
    (copy, _): (&File, &Path),
) -> io::Result<()> {
    let _ = user_attributes(source, copy);
    if let Ok(data) = source.metadata() {
        let own = if is_on_disc(source, path) { 0o200 } else { 0 };
        let _ = copy.set_permissions(Permissions::from_mode(data.mode() & 0o777 | own));
    }
    Ok(())
}

/// Whether a file is on a disc, or on another drive that can only be read. Nobody chose that its owner
/// cannot change it then, and the user can want to change the tags of a copy.
fn is_on_disc(file: &File, path: &Path) -> bool {
    let is_read_only = |drive: StatVfs| drive.f_flag.contains(StatVfsMountFlags::RDONLY);
    fstatvfs(file).is_ok_and(is_read_only) || path.parent().is_some_and(is_cd)
}

/// Make a link with the same target as another one.
pub(in crate::rename) fn symlink(other: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(other)?, link)
}

/// Have the names in a folder survive a power cut.
pub(in crate::rename) fn sync_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// Have everything on the drive of a folder survive a power cut.
pub(in crate::rename) fn sync(folder: &Path) -> io::Result<()> {
    Ok(syncfs(File::open(folder)?)?)
}
