//! What renaming needs of Windows.

use std::{
    ffi::OsString,
    fs::{self, File, FileTimes},
    io,
    os::windows::{
        ffi::OsStringExt,
        fs::{FileTimesExt, FileTypeExt, OpenOptionsExt, symlink_dir, symlink_file},
        io::AsRawHandle,
    },
    path::Path,
};

use windows::{
    Win32::{
        Foundation::{
            ERROR_HANDLE_EOF, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
            HANDLE, WIN32_ERROR,
        },
        Storage::FileSystem::{
            FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_NO_BUFFERING, FindClose, FindFirstStreamW, FindNextStreamW,
            FindStreamInfoStandard, GetDiskFreeSpaceExW, GetVolumeInformationByHandleW,
            WIN32_FIND_STREAM_DATA,
        },
        System::SystemServices::{FILE_NAMED_STREAMS, FILE_READ_ONLY_VOLUME},
    },
    core::HSTRING,
};

use super::LONGEST_NAME;
pub(in crate::rename) use crate::tags::save::rename;
use crate::{
    mounts::Mounts,
    paths,
    stat::Stat,
    tags::save::{create_new, is_encrypted, keep_access},
    tr,
};

/// A path as Windows takes it, whatever its length.
fn native(path: &Path) -> HSTRING {
    paths::unlimited(path).into()
}

/// What tells a drive from the same one mounted at another place. Windows renames files between the
/// two as well.
pub(in crate::rename) fn mount(_folder: &Path) -> u64 {
    0
}

/// How much is left on the drive of a folder, if it says so.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
pub(crate) fn left(folder: &Path) -> Option<u64> {
    let folder = native(folder);
    let mut left = 0;
    // SAFETY: The path is a string that ends with a zero, and the call only writes to `left`.
    let found = unsafe { GetDiskFreeSpaceExW(&folder, Some(&raw mut left), None, None) };
    found.is_ok().then_some(left)
}

/// The longest name that the drive of a folder takes, in bytes. All drives that Windows can write
/// to take the usual ones.
pub(crate) fn longest_name(_folder: &Path) -> usize {
    LONGEST_NAME
}

/// Open a folder with this right to it.
fn open(folder: &Path, right: u32) -> io::Result<File> {
    let mut options = File::options();
    options.access_mode(right);
    // Folders cannot be opened otherwise.
    options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
    options.open(folder)
}

/// Fails if the user may not change what is in a folder.
pub(crate) fn can_change(folder: &Path) -> io::Result<()> {
    let folder = open(folder, FILE_ADD_FILE.0)?;
    // Windows opens it on a drive that is write-protected as well, and only refuses the change.
    if drive_has(&folder, FILE_READ_ONLY_VOLUME).unwrap_or_default() {
        return Err(io::ErrorKind::ReadOnlyFilesystem.into());
    }
    Ok(())
}

/// Make a new file for what is in another one, or for what takes its place if it is `rewritten`.
/// That one gets the access list too, as if it was still the same file. A copy on another drive gets
/// what is usual there, as with the Explorer.
pub(in crate::rename) fn create(
    path: &Path,
    (source, original): (&File, &Path),
    rewritten: bool,
) -> io::Result<File> {
    let file = create_new(path)?;
    if rewritten && Stat::of(source)?.id.0 == Stat::of(&file)?.id.0 {
        keep_access(source, &file).map_err(io::Error::other)?;
    }
    if is_encrypted(&source.metadata()?) && !is_encrypted(&file.metadata()?) {
        return Err(io::Error::other(tr!(
            // Translators: In “{folder}: {reason}”. The file would lose encryption in that folder.
            "{original} is encrypted, and would not be there",
            original = original.display()
        )));
    }
    Ok(file)
}

/// Have the drive keep space for a new file.
pub(in crate::rename) fn reserve(file: &File, size: u64) -> io::Result<()> {
    file.set_len(size)
}

/// Open a file that was written, to read it from the drive itself, and to change it.
pub(in crate::rename) fn reopen(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true).write(true);
    // Windows forgets what it knows of a file once a program asks for the drive itself. That
    // program could only read whole sectors, so the file is then opened again.
    let mut direct = options.clone();
    let _ = direct.custom_flags(FILE_FLAG_NO_BUFFERING.0).open(path);
    options.open(path)
}

/// Give a copy what programs and the user have set on a file. Not every drive can have that, and
/// the file is as good without it. Where the drive can store streams, none of them gets lost, as
/// they have content of their own.
pub(in crate::rename) fn keep_attributes(
    (source, original): (&File, &Path),
    (copy, path): (&File, &Path),
) -> io::Result<()> {
    let streams = streams(original)?;
    if !streams.is_empty() && drive_has(copy, FILE_NAMED_STREAMS)? {
        for stream in streams {
            let [from, to] = [original, path].map(|path| {
                let mut name = path.as_os_str().to_owned();
                name.push(&stream);
                name
            });
            let mut to = File::create(to)?;
            io::copy(&mut File::open(from)?, &mut to)?;
            to.sync_all()?;
        }
    }
    if let Ok(data) = source.metadata() {
        if let Ok(created) = data.created() {
            let _ = copy.set_times(FileTimes::new().set_created(created));
        }
        // This is all that the user can set, such as that a file is hidden.
        let mut permissions = data.permissions();
        // Every file on a disc is read-only. Nobody chose that, and the user can want to change the
        // tags of a copy.
        if drive_has(source, FILE_READ_ONLY_VOLUME).unwrap_or_default() {
            #[expect(
                clippy::permissions_set_readonly_false,
                reason = "it is only so on Linux"
            )]
            permissions.set_readonly(false);
        }
        let _ = copy.set_permissions(permissions);
    }
    Ok(())
}

/// Whether the drive of a file has a feature, such as that it can store something beside the content
/// of a file.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
fn drive_has(file: &File, feature: u32) -> io::Result<bool> {
    let mut features = 0;
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: The handle is open while `file` is borrowed, and the call only writes to `features`.
    unsafe {
        GetVolumeInformationByHandleW(handle, None, None, None, Some(&raw mut features), None)
    }?;
    Ok(features & feature != 0)
}

/// The names of what else is stored with a file beside its content, such as where it was downloaded
/// from. They start with a colon, and follow the path of the file.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
fn streams(file: &Path) -> io::Result<Vec<OsString>> {
    let file = native(file);
    let mut found = WIN32_FIND_STREAM_DATA::default();
    let mut streams = Vec::new();
    // SAFETY: The path is a string that ends with a zero, and the call only writes to `found`, which
    // is the structure for this level.
    let search =
        unsafe { FindFirstStreamW(&file, FindStreamInfoStandard, (&raw mut found).cast(), None) };
    let search = match search.map_err(io::Error::from) {
        Ok(search) => search,
        // It has no content either, as a link to a folder, or its drive has nothing else.
        Err(error) if is_one_of(&error, &[ERROR_HANDLE_EOF]) || is_unsupported(&error) => {
            return Ok(streams);
        }
        Err(error) => return Err(error),
    };
    let end = loop {
        let name = found.cStreamName.split(|unit| *unit == 0).next();
        let name = OsString::from_wide(name.unwrap_or_default());
        if name != "::$DATA" {
            streams.push(name);
        }
        // SAFETY: The search is open, and the call only writes to `found`.
        if let Err(error) = unsafe { FindNextStreamW(search, (&raw mut found).cast()) } {
            break io::Error::from(error);
        }
    };
    // SAFETY: The search is open, and nothing uses it after this.
    let _ = unsafe { FindClose(search) };
    if is_one_of(&end, &[ERROR_HANDLE_EOF]) {
        Ok(streams)
    } else {
        Err(end)
    }
}

fn is_one_of(error: &io::Error, codes: &[WIN32_ERROR]) -> bool {
    let code = error.raw_os_error().and_then(|code| code.try_into().ok());
    code.is_some_and(|code| codes.contains(&WIN32_ERROR(code)))
}

/// Whether a drive says that it has no such thing.
fn is_unsupported(error: &io::Error) -> bool {
    let codes = [
        ERROR_INVALID_FUNCTION,
        ERROR_INVALID_PARAMETER,
        ERROR_NOT_SUPPORTED,
    ];
    is_one_of(error, &codes)
}

/// Make a link with the same target as another one.
pub(in crate::rename) fn symlink(other: &Path, link: &Path) -> io::Result<()> {
    let target = fs::read_link(other)?;
    if fs::symlink_metadata(other)?.file_type().is_symlink_dir() {
        symlink_dir(target, link)
    } else {
        symlink_file(target, link)
    }
}

/// Have everything on the drive of a path written. Windows does that for whoever has opened its
/// root. The right to make folders there is enough, and most users have it.
pub(crate) fn sync_drive(path: &Path) -> io::Result<()> {
    let mounts = Mounts::now();
    open(&mounts.of(path), FILE_ADD_SUBDIRECTORY.0)?.sync_all()
}

/// Have the names in a folder survive a power cut.
pub(in crate::rename) fn sync_folder(folder: &Path) -> io::Result<()> {
    sync(folder)
}

/// Have everything on the drive of a folder survive a power cut.
pub(in crate::rename) fn sync(folder: &Path) -> io::Result<()> {
    // Network drives only do this for files.
    let is_refused = |error: &io::Error| {
        error.kind() == io::ErrorKind::PermissionDenied || is_unsupported(error)
    };
    // The tests rename files very often, and nobody cuts the power then.
    if !cfg!(test) {
        match sync_drive(folder) {
            Ok(()) => return Ok(()),
            // Only a drive with NTFS can deny this to someone, and there the folder is enough.
            Err(error) if is_refused(&error) => {}
            Err(error) => return Err(error),
        }
    }
    match open(folder, FILE_ADD_FILE.0).and_then(|folder| folder.sync_all()) {
        Err(error) if !is_refused(&error) => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        os::windows::fs::MetadataExt,
        process::Command,
        time::{Duration, UNIX_EPOCH},
    };

    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN;

    use super::*;
    use crate::issues::is_in_use;

    #[test]
    fn a_file_is_renamed_only_where_nothing_is() {
        let dir = tempfile::tempdir().unwrap();
        let [one, two] = ["one", "two"].map(|name| dir.path().join(name));
        fs::write(&one, "1").unwrap();
        fs::write(&two, "2").unwrap();
        let failure = rename(&one, &two).unwrap_err();
        assert_eq!(failure.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&two).unwrap(), b"2");
        // The names of long paths are as good as others, and a file that is played can be renamed.
        let long = dir.path().join("a".repeat(200)).join("b".repeat(200));
        fs::create_dir_all(&long).unwrap();
        let playing = File::open(&one).unwrap();
        rename(&one, &long.join("three")).unwrap();
        assert_eq!(fs::read(long.join("three")).unwrap(), b"1");
        drop(playing);
        let gone = rename(&one, &two).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_copy_has_what_windows_stores_with_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let [file, copy] = ["a.flac", "b.flac"].map(|name| dir.path().join(name));
        let stream = |file: &Path| {
            let mut name = file.as_os_str().to_owned();
            name.push(":Zone.Identifier");
            name
        };
        fs::write(&file, "sound").unwrap();
        fs::write(stream(&file), "[ZoneTransfer]").unwrap();
        fs::write(&copy, "sound").unwrap();
        let created = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let source = File::options().read(true).write(true).open(&file).unwrap();
        let times = FileTimes::new().set_created(created);
        source.set_times(times).unwrap();
        let output = Command::new("attrib")
            .args(["+H", "+R"])
            .arg(&file)
            .output();
        assert!(output.unwrap().status.success());

        let target = reopen(&copy).unwrap();
        // A stream that cannot be read is not left behind.
        let mut alone = File::options();
        let used = alone.read(true).share_mode(0).open(stream(&file)).unwrap();
        let failure = keep_attributes((&source, &file), (&target, &copy)).unwrap_err();
        assert!(is_in_use(&failure), "{failure}");
        drop(used);
        keep_attributes((&source, &file), (&target, &copy)).unwrap();
        drop(target);
        assert_eq!(streams(&copy).unwrap(), [":Zone.Identifier:$DATA"]);
        assert_eq!(fs::read(stream(&copy)).unwrap(), b"[ZoneTransfer]");
        let data = fs::metadata(&copy).unwrap();
        assert_eq!(data.created().unwrap(), created);
        assert!(data.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 != 0);
        assert!(data.permissions().readonly());
        assert_eq!(fs::read(&copy).unwrap(), b"sound");
        // A file that is read-only can be renamed and deleted nevertheless.
        let moved = dir.path().join("c.flac");
        rename(&copy, &moved).unwrap();
        fs::remove_file(&moved).unwrap();
    }

    /// As a sheet has that gets other names in it.
    #[test]
    fn what_takes_the_place_of_a_file_has_its_access_list() {
        let icacls = |path: &Path, change: &[&str]| {
            let output = Command::new("icacls").arg(path).args(change).output();
            let output = output.unwrap();
            assert!(output.status.success(), "{output:?}");
            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.replace(path.to_str().unwrap(), "")
        };
        let dir = tempfile::tempdir().unwrap();
        let [sheet, new, copy] = ["a.cue", "b.cue", "c.cue"].map(|name| dir.path().join(name));
        fs::write(&sheet, "").unwrap();
        // Only for its owner.
        icacls(&sheet, &["/inheritance:r", "/grant", "*S-1-3-4:(F)"]);
        let source = File::open(&sheet).unwrap();
        for (path, rewritten) in [(&new, true), (&copy, false)] {
            drop(create(path, (&source, &sheet), rewritten).unwrap());
            assert_eq!(icacls(path, &[]) == icacls(&sheet, &[]), rewritten);
        }
    }

    #[test]
    #[ignore = "it mounts a drive, which only an administrator can do"]
    fn a_mounted_drive_that_is_write_protected_cannot_be_changed() {
        let dir = tempfile::tempdir().unwrap();
        let [image, script, place] =
            ["drive.vhdx", "script.txt", "Drive"].map(|name| dir.path().join(name));
        let succeed = |command: &mut Command| {
            let output = command.output().unwrap();
            assert!(output.status.success(), "{output:?}");
        };
        let mount = |what: &str| {
            let command = format!("{what} $env:IMAGE | Out-Null");
            let mut powershell = Command::new("powershell");
            succeed(
                powershell
                    .args(["-NoProfile", "-Command", &command])
                    .env("IMAGE", &image),
            );
        };
        fs::create_dir(&place).unwrap();
        let commands = format!(
            "create vdisk file=\"{0}\" maximum=50\nselect vdisk file=\"{0}\"\nattach vdisk\n\
             create partition primary\nformat fs=ntfs quick\nassign mount=\"{1}\"",
            image.display(),
            place.display()
        );
        fs::write(&script, commands).unwrap();
        succeed(Command::new("diskpart").arg("/s").arg(&script));
        let album = place.join("Album");
        fs::create_dir(&album).unwrap();
        let before = can_change(&album);
        mount("Dismount-DiskImage");
        mount("Mount-DiskImage -Access ReadOnly");
        let after = can_change(&album);
        mount("Dismount-DiskImage");
        before.unwrap();
        let after = after.unwrap_err();
        assert_eq!(after.kind(), io::ErrorKind::ReadOnlyFilesystem);
    }

    #[test]
    fn a_drive_says_what_it_has_left_and_writes_everything() {
        let dir = tempfile::tempdir().unwrap();
        assert!(left(dir.path()).unwrap() > 0);
        assert_eq!(left(&dir.path().join("gone")), None);
        sync_drive(dir.path()).unwrap();
        sync(dir.path()).unwrap();
        let gone = sync(&dir.path().join("gone")).unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
    }
}
