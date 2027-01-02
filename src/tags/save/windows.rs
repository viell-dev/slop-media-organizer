//! The parts of a save that know Windows access lists, attributes and streams.

use std::{
    collections::BTreeMap,
    ffi::c_void,
    fs::{self, File, FileTimes, Metadata},
    io,
    os::windows::{
        fs::{FileTimesExt, MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};

use tempfile::Builder;
use windows::{
    Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE},
        Security::{
            DACL_SECURITY_INFORMATION, GetKernelObjectSecurity, PSECURITY_DESCRIPTOR,
            SE_DACL_AUTO_INHERIT_REQ, SE_DACL_AUTO_INHERITED, SetKernelObjectSecurity,
        },
        Storage::FileSystem::{
            COMPRESSION_FORMAT_DEFAULT, COMPRESSION_FORMAT_NONE, COPYFILE_FLAGS,
            COPYPROGRESSROUTINE_PROGRESS, CopyFileExW, FILE_ATTRIBUTE_COMPRESSED,
            FILE_ATTRIBUTE_ENCRYPTED, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_WRITE_DATA, GetVolumeInformationByHandleW,
            LPPROGRESS_ROUTINE_CALLBACK_REASON, MOVE_FILE_FLAGS, MoveFileExW, PROGRESS_CANCEL,
            PROGRESS_CONTINUE, READ_CONTROL, WRITE_DAC,
        },
        System::{
            IO::DeviceIoControl, Ioctl::FSCTL_SET_COMPRESSION,
            SystemServices::ACCESS_ALLOWED_ACE_TYPE,
        },
    },
    core::HSTRING,
};

use super::{Copying, Error, OLD, Pending, cannot_create};
use crate::{issues::is_in_use, paths, pending, rename::sync_drive, tags::error::Displaced};

/// Open the file that is to be replaced. No other program can write to it until it is closed, and
/// this fails if one could already. The player can go on reading it.
pub(super) fn open(target: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.share_mode((FILE_SHARE_READ | FILE_SHARE_DELETE).0);
    options.read(true).write(true).open(target)
}

pub(super) fn check_kind(stat: &Metadata) -> Result<(), Error> {
    if stat.is_file() {
        Ok(())
    } else {
        Err(Error::FileKind)
    }
}

/// Make a file that is to [get the access list](keep_access) of another one. Unlike other temporary
/// files, it does not get an attribute that says so, as it is to stay.
pub(crate) fn create_new(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.access_mode((READ_CONTROL | WRITE_DAC | FILE_WRITE_DATA).0);
    options.create_new(true).write(true).open(path)
}

/// Give a [new file](create_new) the access list of another one. Before it has any content, no one
/// can read that then who cannot read the other file.
pub(crate) fn keep_access(source: &File, copy: &File) -> Result<(), Error> {
    let access = AccessList::of(source)?;
    // Most files have what they get from their folder, as the copy does.
    if !AccessList::of(copy)?.gives_the_same_as(&access) {
        access.set(copy)?;
        if !AccessList::of(copy)?.gives_the_same_as(&access) {
            return Err(Error::Access);
        }
    }
    Ok(())
}

/// Whether Windows encrypts a file for its user.
pub(crate) fn is_encrypted(file: &Metadata) -> bool {
    file.file_attributes() & FILE_ATTRIBUTE_ENCRYPTED.0 != 0
}

/// Copy a file with its attributes and all its streams to a new one in the same folder.
pub(super) fn copy(source: &File, target: &Path, copying: &Copying<'_>) -> Result<Pending, Error> {
    let folder = target.parent().ok_or(Error::FileKind)?;
    let stat = source.metadata()?;
    let access = AccessList::of(source)?;
    let make = || -> Result<Pending, Error> {
        let (empty, copy) = pending::create(folder, create_new).map_err(cannot_create)?;
        keep_access(source, &empty)?;
        Ok(copy)
    };
    let has_access = |copy: &Path| -> io::Result<bool> {
        let copy = File::options().access_mode(READ_CONTROL.0).open(copy)?;
        Ok(AccessList::of(&copy)?.gives_the_same_as(&access))
    };

    // Windows overwrites the empty file. If the original is hidden, a Samba server then gives it the
    // usual access of new files again, so that is tried before anyone could read the content.
    let hidden = stat.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM).0;
    if hidden != 0 {
        let trial = make()?;
        let mut options = File::options();
        options.write(true).truncate(true).attributes(hidden);
        drop(options.open(&trial.path)?);
        if !has_access(&trial.path)? {
            return Err(Error::Access);
        }
    }

    let copy = make()?;
    if copy_all(target, &copy.path, copying)? != stat.len() {
        return Err(Error::SizeChanged);
    }
    if is_encrypted(&copy.path.metadata()?) != is_encrypted(&stat) || !has_access(&copy.path)? {
        return Err(Error::Access);
    }
    Ok(copy)
}

/// A copy that Windows makes.
struct Copy<'a> {
    copying: &'a Copying<'a>,
    /// How many bytes of the content have been copied, without the other streams.
    content: i64,
    stopped: bool,
}

/// Copy a file with its attributes and streams over another one, as [`fs::copy`] does, but tell
/// `copying` how far it is. Returns the size of the content.
#[expect(
    unsafe_code,
    reason = "the call of the standard library cannot be followed or stopped"
)]
fn copy_all(from: &Path, to: &Path, copying: &Copying<'_>) -> Result<u64, Error> {
    let [from, to] = [from, to].map(|path| HSTRING::from(paths::unlimited(path)));
    let mut copy = Copy {
        copying,
        content: 0,
        stopped: false,
    };
    // SAFETY: Both paths are strings that end with a zero. They and `copy`, which only the
    // function uses until then, are there until the call returns.
    let result = unsafe {
        let copy = (&raw mut copy).cast();
        CopyFileExW(
            &from,
            &to,
            Some(copied),
            Some(copy),
            None,
            COPYFILE_FLAGS(0),
        )
    };
    if copy.stopped {
        return Err(Error::Stopped);
    }
    result.map_err(io::Error::from)?;
    Ok(copy.content.cast_unsigned())
}

/// Windows calls this for each part that is copied.
#[expect(unsafe_code, reason = "Windows calls it with a pointer")]
unsafe extern "system" fn copied(
    _total: i64,
    all: i64,
    _stream_size: i64,
    of_stream: i64,
    stream: u32,
    _reason: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _from: HANDLE,
    _to: HANDLE,
    copy: *const c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    // SAFETY: This is the pointer that `copy_all` gave, and nothing else uses it during the copy.
    let copy = unsafe { &mut *copy.cast_mut().cast::<Copy<'_>>() };
    // The content comes first.
    if stream == 1 {
        copy.content = of_stream;
    }
    if (copy.copying)(all.cast_unsigned()) {
        PROGRESS_CONTINUE
    } else {
        copy.stopped = true;
        PROGRESS_CANCEL
    }
}

/// Give something another path on its drive, where nothing is yet.
#[expect(
    unsafe_code,
    reason = "the call of the standard library replaces files"
)]
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let [from, to] = [from, to].map(|path| HSTRING::from(paths::unlimited(path)));
    // SAFETY: Both paths are strings that end with a zero, and are there until the call returns.
    unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }?;
    Ok(())
}

/// Give a new file its name, where nothing is yet.
pub(crate) fn place(new: &Path, to: &Path) -> io::Result<()> {
    rename(new, to)
}

/// Put the copy in the place of the file. A network share does not replace a file that is open, as
/// the one that plays is.
pub(super) fn replace(copy: &Path, target: &Path) -> io::Result<()> {
    match fs::rename(copy, target) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            let Ok(old) = make_room(target) else {
                return Err(error);
            };
            fill(target, copy, &old)
        }
        result => result,
    }
}

/// What a drive needs for a file to take the place of another one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Drive {
    /// It has the old or the new file at any moment, or at least the copy, which the next refresh
    /// puts in the place of the file. That is so for NTFS.
    Safe,
    /// It can have none of them for a while, or does not say what it is.
    Other,
}

impl Drive {
    /// Ask for the drive of a file. A share can take long to answer.
    pub(crate) fn of(file: &File) -> Self {
        if file_system(file).is_ok_and(|name| name == "NTFS") {
            Self::Safe
        } else {
            Self::Other
        }
    }

    /// A file that is open here cannot be replaced.
    #[expect(clippy::unused_self, reason = "it depends on the drive on Linux")]
    pub(super) fn keep(self, source: File) -> Option<File> {
        drop(source);
        None
    }

    /// Have the drive write that a file took the place of another one, if it could otherwise have
    /// neither of them when it is pulled out. Windows can write that half a minute later on FAT and
    /// exFAT, unless it expects that the drive is pulled out at any time, as it does with most
    /// sticks.
    ///
    /// # Errors
    /// Fails if the drive cannot write it, such as when it is gone.
    pub(crate) fn sync(self, file: &Path) -> io::Result<()> {
        match self {
            Self::Safe => Ok(()),
            Self::Other => write_out(file),
        }
    }
}

/// Have the drive of a file write it, with the folders that it is in and where its content is.
fn write_out(file: &Path) -> io::Result<()> {
    match File::options().write(true).open(file) {
        // Windows only does this for a file that can be changed. Another program may read the new
        // one already, and not let others change it.
        Err(error) if is_in_use(&error) => sync_drive(file),
        file => file?.sync_all(),
    }
}

/// The name of the file system that has a file.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
fn file_system(file: &File) -> io::Result<String> {
    let mut name = [0; 32];
    // SAFETY: The handle is open until the call returns, which only writes to `name`.
    unsafe {
        let handle = HANDLE(file.as_raw_handle());
        GetVolumeInformationByHandleW(handle, None, None, None, None, Some(&mut name))
    }?;
    let end = name.iter().position(|unit| *unit == 0);
    Ok(String::from_utf16_lossy(&name[..end.unwrap_or(name.len())]))
}

/// Give a file another name in its folder, which a share does even if it is open.
fn make_room(target: &Path) -> io::Result<PathBuf> {
    let (Some(folder), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(io::ErrorKind::InvalidFilename.into());
    };
    // It still says which file this is, should the app end before the copy is in its place.
    let mut prefix = name.to_owned();
    prefix.push(OLD);
    let mut names = Builder::new();
    names.prefix(&prefix).disable_cleanup(true);
    let old = names.make_in(folder, |old| rename(target, old))?;
    Ok(old.path().to_owned())
}

/// Put the copy where the old file was, and remove that one, or put it back.
fn fill(target: &Path, copy: &Path, old: &Path) -> io::Result<()> {
    if let Err(error) = rename(copy, target) {
        return Err(match rename(old, target) {
            Ok(()) => error,
            Err(_) => io::Error::other(Displaced {
                error,
                path: old.to_owned(),
            }),
        });
    }
    // Its name stays until the player closes it. The new file is there, so the save has worked even
    // if the old one cannot go.
    let _ = fs::remove_file(old);
    Ok(())
}

/// Give the copy the age of the file, and have it written to the drive.
pub(super) fn finish(source: &File, copy: &Path) -> io::Result<()> {
    let copy = File::options().read(true).write(true).open(copy)?;
    let source = source.metadata()?;
    keep_compression(&source, &copy)?;
    copy.set_times(FileTimes::new().set_created(source.created()?))?;
    copy.sync_all()
}

/// Have Windows compress a copy only if it compresses the file. A new file is as its folder is.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
fn keep_compression(source: &Metadata, copy: &File) -> io::Result<()> {
    let is_compressed = |file: &Metadata| file.file_attributes() & FILE_ATTRIBUTE_COMPRESSED.0 != 0;
    let wanted = is_compressed(source);
    if is_compressed(&copy.metadata()?) == wanted {
        return Ok(());
    }
    let format = if wanted {
        COMPRESSION_FORMAT_DEFAULT
    } else {
        COMPRESSION_FORMAT_NONE
    };
    let size = u32::try_from(size_of_val(&format)).map_err(io::Error::other)?;
    let mut returned = 0;
    // SAFETY: The handle is open while `copy` is borrowed. The call reads a number of the given
    // size, and only writes to `returned`.
    unsafe {
        DeviceIoControl(
            HANDLE(copy.as_raw_handle()),
            FSCTL_SET_COMPRESSION,
            Some((&raw const format).cast()),
            size,
            None,
            0,
            Some(&raw mut returned),
            None,
        )
    }?;
    Ok(())
}

/// Who can do what with a file, and whether that also follows from its folder. It is a security
/// descriptor without anything else, in numbers because Windows wants it aligned like them.
#[derive(Debug, Eq, PartialEq)]
struct AccessList(Vec<u32>);

impl AccessList {
    /// Whether everyone can do the same with files that have these lists. A Samba server stores
    /// them in its own way, and returns some entries twice.
    fn gives_the_same_as(&self, other: &Self) -> bool {
        self == other
            // The first number says how the list came to the file.
            || self.0.first() == other.0.first()
                && self.allowed().is_some_and(|allowed| Some(allowed) == other.allowed())
    }

    /// What a list allows, by the kind of the entry and whom it is for. All entries count together,
    /// so it makes no difference how they are split and in which order they are. That is not so for
    /// a list that also denies, which has no result here. A Samba server goes by one entry alone for
    /// the owner of a file, even if it returns two that differ. But the owner can change them anyway.
    fn allowed(&self) -> Option<BTreeMap<(u32, &[u32]), u32>> {
        // Where the list starts, in bytes. Without one, everyone can do everything.
        let start = self.0.get(4).filter(|&&start| start != 0)?;
        let [_, count, rest @ ..] = self.0.get(*start as usize / 4..)? else {
            return None;
        };
        let mut rest = rest;
        let mut allowed = BTreeMap::new();
        for _ in 0..count & 0xffff {
            // It has the kind of the entry in its lowest byte, and the size in the upper half.
            let head = *rest.first()?;
            let entry;
            (entry, rest) = rest.split_at_checked((head >> 16) as usize / 4)?;
            match entry {
                [_, what, whom @ ..] if head & 0xff == ACCESS_ALLOWED_ACE_TYPE => {
                    *allowed.entry((head, whom)).or_default() |= what;
                }
                _ => return None,
            }
        }
        Some(allowed)
    }

    #[expect(unsafe_code, reason = "the standard library has no call for this")]
    fn of(file: &File) -> io::Result<Self> {
        let handle = HANDLE(file.as_raw_handle());
        let mut list = Self(Vec::new());
        loop {
            let descriptor = PSECURITY_DESCRIPTOR(list.0.as_mut_ptr().cast());
            let size = u32::try_from(size_of_val(&*list.0)).map_err(io::Error::other)?;
            let mut needed = 0;
            // SAFETY: The handle is open while `file` is borrowed. The call writes at most `size`
            // bytes to the descriptor, which the vector has, and to `needed`.
            let result = unsafe {
                GetKernelObjectSecurity(
                    handle,
                    DACL_SECURITY_INFORMATION.0,
                    Some(descriptor),
                    size,
                    &raw mut needed,
                )
            };
            match result {
                Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {
                    list.0.resize(needed.div_ceil(4) as usize, 0);
                }
                result => return result.map(|()| list).map_err(Into::into),
            }
        }
    }

    /// Give this list to a file as it is, rather than what the file's folder would make of it now.
    #[expect(unsafe_code, reason = "the standard library has no call for this")]
    fn set(&self, file: &File) -> io::Result<()> {
        let mut list = self.0.clone();
        // Windows only keeps the note that the list has inherited parts if asked to. The flags are
        // the upper half of the first number.
        let [inherited, request] =
            [SE_DACL_AUTO_INHERITED, SE_DACL_AUTO_INHERIT_REQ].map(|flag| u32::from(flag.0) << 16);
        if let Some(flags) = list.first_mut().filter(|flags| **flags & inherited != 0) {
            *flags |= request;
        }
        let descriptor = PSECURITY_DESCRIPTOR(list.as_mut_ptr().cast());
        // SAFETY: The handle is open while `file` is borrowed. The descriptor is one that Windows
        // has filled in, and the call only reads it.
        unsafe {
            SetKernelObjectSecurity(
                HANDLE(file.as_raw_handle()),
                DACL_SECURITY_INFORMATION,
                descriptor,
            )
        }?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsString,
        io::Read,
        process::Command,
        time::{Duration, UNIX_EPOCH},
    };

    use tempfile::NamedTempFile;
    use windows::Win32::{
        Storage::FileSystem::{FILE_ATTRIBUTE_TEMPORARY, FILE_SHARE_WRITE},
        System::SystemServices::ACCESS_DENIED_ACE_TYPE,
    };

    use super::{
        super::{
            is_replaced,
            tests::{Failure, read, title},
        },
        *,
    };
    use crate::{
        tags::{Field::Title, tests::fixture},
        testing::{self, shared},
    };

    fn run(program: &str, file: &Path, arguments: &[&str]) {
        let output = Command::new(program).arg(file).args(arguments).output();
        let output = output.unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    fn access(path: &Path) -> io::Result<AccessList> {
        AccessList::of(&File::open(path)?)
    }

    fn stream(path: &Path, name: &str) -> PathBuf {
        let mut path = path.as_os_str().to_owned();
        path.push(format!(":{name}"));
        path.into()
    }

    #[test]
    fn a_save_keeps_what_windows_stores_with_a_file() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        let stream = stream(&path, "Zone.Identifier");
        fs::write(&stream, b"[ZoneTransfer]")?;
        let created = UNIX_EPOCH + Duration::from_secs(1_000_000_000);
        let file = File::options().write(true).open(&path)?;
        file.set_times(FileTimes::new().set_created(created))?;
        drop(file);
        run("attrib", &path, &["+H"]);

        title(&read(&path)?).save(&path)?;
        assert_eq!(read(&path)?.fields[&Title], ["Changed"]);
        assert_eq!(fs::read(&stream)?, b"[ZoneTransfer]");
        let stat = fs::metadata(&path)?;
        assert_eq!(stat.created()?, created);
        let has = |attribute| stat.file_attributes() & attribute != 0;
        assert!(has(FILE_ATTRIBUTE_HIDDEN.0) && !has(FILE_ATTRIBUTE_TEMPORARY.0));
        Ok(())
    }

    /// Either way, also where the folder would have it otherwise.
    #[test]
    fn a_save_keeps_whether_windows_compresses_a_file() -> Result<(), Failure> {
        for (switch, other) in [("/C", "/U"), ("/U", "/C")] {
            let (dir, path) = fixture("flac")?;
            let compact =
                |switch: &str, what: &Path| Command::new("compact").arg(switch).arg(what).output();
            compact(switch, &path)?;
            compact(other, dir.path())?;
            let state = |path: &Path| -> io::Result<u32> {
                Ok(fs::metadata(path)?.file_attributes() & FILE_ATTRIBUTE_COMPRESSED.0)
            };
            let before = state(&path)?;
            title(&read(&path)?).save(&path)?;
            assert_eq!(state(&path)?, before, "{switch}");
            assert_ne!(state(dir.path())?, before, "{switch}");
        }
        Ok(())
    }

    #[test]
    fn a_save_keeps_who_can_access_a_file() -> Result<(), Failure> {
        // Access of the file's own beside what its folder gives, and only access of its own.
        for (arguments, hidden) in [
            (&["/grant", "*S-1-5-32-546:(R)"][..], "-H"),
            (&["/inheritance:d", "/remove:g", "*S-1-5-32-545"], "+H"),
            (&["/inheritance:r", "/grant", "*S-1-3-4:(F)"], "-H"),
        ] {
            let (dir, path) = fixture("flac")?;
            let folder = access_of_new_file(dir.path())?;
            run("icacls", &path, arguments);
            run("attrib", &path, &[hidden]);
            let before = access(&path)?;
            assert_ne!(before, folder, "{arguments:?}");
            let change = title(&read(&path)?);
            let ready = change.prepare(&path, &|_| true)?;
            assert_eq!(access(&ready.file.copy.path)?, before, "{arguments:?}");
            ready.save()?;
            assert_eq!(access(&path)?, before, "{arguments:?}");
            assert_eq!(read(&path)?.fields[&Title], ["Changed"]);
        }
        Ok(())
    }

    /// A list with these entries: whether it allows, what, and to whom.
    fn list(flags: u32, entries: &[(bool, u32, u32)]) -> AccessList {
        let entries = entries.iter().flat_map(|&(allows, what, whom)| {
            let kind = if allows {
                ACCESS_ALLOWED_ACE_TYPE
            } else {
                ACCESS_DENIED_ACE_TYPE
            };
            [20 << 16 | kind, what, 0x101, 0x500_0000, whom]
        });
        let entries: Vec<_> = entries.collect();
        let count = u32::try_from(entries.len() / 5).expect("a few entries");
        let size = 8 + 20 * count;
        let head = [flags << 16 | 1, 0, 0, 0, 20, size << 16 | 2, count];
        AccessList([&head[..], &entries].concat())
    }

    #[test]
    fn a_list_can_be_split_in_another_way_but_not_allow_anything_else() {
        const FLAGS: u32 = 0x9004;
        const READ: u32 = 0x12_0089;
        const WRITE: u32 = 0x12_019f;
        let [owner, group, all] = [(true, WRITE, 1), (true, READ, 2), (true, 0, 3)];
        let file = list(FLAGS, &[owner, group, all]);
        let same = |one: &AccessList, other: &AccessList| {
            let same = one.gives_the_same_as(other);
            assert_eq!(other.gives_the_same_as(one), same);
            same
        };
        // The second one is what Samba makes of the first one, and the third one what it makes of
        // that after the mode of the file was set on the server.
        for entries in [
            &[owner, group, all][..],
            &[owner, group, group, owner, all],
            &[owner, group, group, (true, READ, 1), all],
            &[all, group, owner],
        ] {
            assert!(same(&file, &list(FLAGS, entries)), "{entries:?}");
        }

        for entries in [
            &[][..],
            &[owner, all],
            &[owner, group],
            &[owner, group, (true, READ, 3)],
            &[owner, group, all, (true, READ, 3)],
            &[owner, group, all, (true, WRITE, 2)],
            &[owner, group, all, (true, READ, 4)],
            &[(false, READ, 3), owner, group, all],
        ] {
            assert!(!same(&file, &list(FLAGS, entries)), "{entries:?}");
        }
        assert!(!same(
            &file,
            &list(0x8004, &[owner, group, group, owner, all])
        ));
        // Without a list, everyone can do everything.
        assert!(!same(&file, &AccessList(vec![FLAGS << 16 | 1, 0, 0, 0, 0])));

        // The first entry that fits counts here.
        let denied = (false, READ, 2);
        let file = list(FLAGS, &[denied, owner, group]);
        assert!(same(&file, &list(FLAGS, &[denied, owner, group])));
        assert!(!same(&file, &list(FLAGS, &[denied, owner, owner, group])));
        assert!(!same(&file, &list(FLAGS, &[owner, group, denied])));
    }

    fn access_of_new_file(folder: &Path) -> io::Result<AccessList> {
        access(&NamedTempFile::new_in(folder)?.into_temp_path())
    }

    fn names(folder: &Path) -> io::Result<Vec<OsString>> {
        let entries = fs::read_dir(folder)?;
        entries.map(|entry| Ok(entry?.file_name())).collect()
    }

    #[test]
    fn a_file_can_be_read_while_it_is_replaced() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let original = fs::read(&path)?;
        let shared = shared(&path);
        if shared.is_none() {
            eprintln!("Windows shares no drive here, so only the disk itself is tried");
        }
        for path in [Some(path), shared].into_iter().flatten() {
            fs::write(&path, &original)?;
            // The player and the visualizer open files like this.
            let mut playing = [File::open(&path)?, File::open(&path)?];
            let mut start = [0; 100];
            playing[0].read_exact(&mut start)?;
            let saved = title(&read(&path)?).save(&path)?;
            assert_eq!(saved.version, read(&path)?.version);
            assert_eq!(read(&path)?.fields[&Title], ["Changed"]);
            let mut rest = Vec::new();
            playing[0].read_to_end(&mut rest)?;
            assert_eq!([&start, &rest[..]].concat(), original);
            drop(playing);
            assert_eq!(names(dir.path())?, [path.file_name().unwrap()]);
        }
        Ok(())
    }

    /// Nothing else has the content of the file for a moment, so it may not get lost.
    #[test]
    fn a_file_that_made_room_comes_back_without_a_copy() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let original = fs::read(&path)?;
        let name = path.file_name().unwrap();
        let copy = dir.path().join("copy");
        let old = make_room(&path)?;
        assert_eq!(names(dir.path())?, [old.file_name().unwrap()]);
        assert!(is_replaced(old.file_name().unwrap()) && !is_replaced(name));
        let missing = fill(&path, &copy, &old).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        assert_eq!(names(dir.path())?, [name]);
        assert_eq!(fs::read(&path)?, original);

        // Another program has made a file of this name in the meantime.
        let old = make_room(&path)?;
        fs::write(&path, "Another file")?;
        fs::write(&copy, "The copy")?;
        let taken = Error::from(fill(&path, &copy, &old).unwrap_err());
        let shown = taken.describe(&crate::tags::Custom::default());
        assert_eq!(shown, taken.to_string());
        assert!(
            shown.ends_with(&format!(". The file is now {}", old.display())),
            "{shown}"
        );
        assert_eq!(fs::read(&path)?, b"Another file");
        assert_eq!(fs::read(&old)?, original);
        Ok(())
    }

    /// The Explorer and others look into a new file at once.
    #[test]
    fn a_drive_writes_a_file_that_others_may_not_change() -> Result<(), Failure> {
        let (_dir, path) = fixture("flac")?;
        let name = file_system(&File::open(&path)?)?;
        assert!(!name.is_empty() && !name.contains('\0'), "{name:?}");
        write_out(&path)?;
        let reading = testing::keep(&path, FILE_SHARE_READ);
        let change = File::options().write(true).open(&path);
        assert!(is_in_use(&change.unwrap_err()));
        write_out(&path)?;
        drop(reading);
        fs::remove_file(&path)?;
        assert_eq!(
            write_out(&path).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        Ok(())
    }

    #[test]
    fn a_save_leaves_a_file_alone_that_another_program_uses() -> Result<(), Failure> {
        let (dir, path) = fixture("flac")?;
        let original = fs::read(&path)?;
        let change = title(&read(&path)?);
        let read_only = (FILE_SHARE_READ, false);
        let writing = (FILE_SHARE_READ | FILE_SHARE_DELETE, true);
        for (share, write) in [read_only, writing] {
            let mut options = File::options();
            options.share_mode(share.0).read(true).write(write);
            let used = options.open(&path)?;
            assert!(matches!(change.save(&path), Err(Error::Io(_))));
            drop(used);
        }

        // Nor can one start to write once the copy is made. One that reads and does not let go of
        // the file keeps it in its place.
        let ready = change.prepare(&path, &|_| true)?;
        assert!(File::options().write(true).open(&path).is_err());
        let mut options = File::options();
        options.share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0);
        let reading = options.read(true).open(&path)?;
        assert!(matches!(ready.save(), Err(Error::Io(_))));
        assert_eq!(fs::read(&path)?, original);
        drop(reading);
        change.save(&path)?;
        assert_eq!(names(dir.path())?, [path.file_name().unwrap()]);
        assert_ne!(fs::read(&path)?, original);
        Ok(())
    }
}
