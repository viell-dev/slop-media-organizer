//! Files by the serial number of their volume and their number on it, which only an open file tells.

use std::{
    collections::hash_map::DefaultHasher,
    ffi::OsString,
    fs::{File, OpenOptions},
    hash::{Hash, Hasher},
    io,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};

use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES, FILE_ID_INFO,
        FILE_INFO_BY_HANDLE_CLASS, FILE_NAME_NORMALIZED, FILE_REMOTE_PROTOCOL_INFO, FileBasicInfo,
        FileIdInfo, FileRemoteProtocolInfo, GetFileInformationByHandle,
        GetFileInformationByHandleEx, GetFinalPathNameByHandleW,
    },
};

use super::Stat;

/// How many units of 100 nanoseconds a second has. Windows counts time in them, from the start of
/// the year 1601.
const UNITS: i64 = 10_000_000;

/// The start of the Unix epoch in seconds of that count.
const EPOCH: i64 = 11_644_473_600;

pub(super) fn at(path: &Path) -> io::Result<Stat> {
    // Folders cannot be opened otherwise.
    open(path, FILE_FLAG_BACKUP_SEMANTICS)
}

pub(super) fn itself(path: &Path) -> io::Result<Stat> {
    open(
        path,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
    )
}

pub(super) fn now(path: &Path) -> io::Result<Stat> {
    // Windows opens the file for both, also while another program keeps it.
    if !path.symlink_metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    itself(path)
}

fn open(path: &Path, flags: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<Stat> {
    let mut options = OpenOptions::new();
    // Without access to the content, this also works while another program has the file for itself.
    options.access_mode(0).custom_flags(flags.0);
    of(&options.open(path)?)
}

pub(super) fn of(file: &File) -> io::Result<Stat> {
    let known = known(file)?;
    let id = match more::<FILE_ID_INFO>(file) {
        Ok(id) => (
            id.VolumeSerialNumber,
            folded(u128::from_le_bytes(id.FileId.Identifier)),
        ),
        // FAT drives and some network drives have only short numbers.
        Err(_) => (
            known.dwVolumeSerialNumber.into(),
            join(known.nFileIndexHigh, known.nFileIndexLow),
        ),
    };
    let written = known.ftLastWriteTime;
    let changed = more::<FILE_BASIC_INFO>(file);
    Ok(Stat {
        id: match id {
            // These say that the drive has no numbers.
            (volume, 0 | u64::MAX) => (volume, number_of_path(file)?),
            id => id,
        },
        size: join(known.nFileSizeHigh, known.nFileSizeLow),
        modified: since_epoch(join(written.dwHighDateTime, written.dwLowDateTime).cast_signed()),
        changed: changed.map_or((0, 0), |basic| since_epoch(basic.ChangeTime)),
        links: known.nNumberOfLinks.into(),
    })
}

/// Whether an open file or folder is on a network share.
pub(super) fn is_remote(file: &File) -> bool {
    more::<FILE_REMOTE_PROTOCOL_INFO>(file).is_ok()
}

/// Fit the long number of a file in 64 bits. Only the file system `ReFS` has numbers that need more.
/// Their upper half counts folders and the lower one the files that were made in each, so neither
/// gets large enough to run into the other.
#[expect(
    clippy::cast_possible_truncation,
    reason = "it takes the halves one by one"
)]
fn folded(number: u128) -> u64 {
    ((number >> 64) as u64).rotate_left(32) ^ number as u64
}

/// A number for a file on a drive that has none. It is another one once the file has moved, but no
/// two files have the same.
fn number_of_path(file: &File) -> io::Result<u64> {
    let mut hasher = DefaultHasher::new();
    path(file)?.hash(&mut hasher);
    Ok(hasher.finish())
}

fn join(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

pub(super) fn since_epoch(units: i64) -> (i64, i64) {
    (
        units.div_euclid(UNITS) - EPOCH,
        units.rem_euclid(UNITS) * (1_000_000_000 / UNITS),
    )
}

#[expect(unsafe_code, reason = "the standard library keeps this to itself")]
fn known(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut known = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: The handle is open while `file` is borrowed. The call only writes to `known`.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &raw mut known) }?;
    Ok(known)
}

/// A structure of numbers that Windows fills in for a file when asked for this class.
trait Information: Default {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS;
}

impl Information for FILE_ID_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileIdInfo;
}

impl Information for FILE_BASIC_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileBasicInfo;
}

impl Information for FILE_REMOTE_PROTOCOL_INFO {
    const CLASS: FILE_INFO_BY_HANDLE_CLASS = FileRemoteProtocolInfo;
}

#[expect(unsafe_code, reason = "the standard library keeps this to itself")]
fn more<T: Information>(file: &File) -> io::Result<T> {
    /// Windows refuses to write to other addresses, also for a structure without such long numbers.
    #[repr(align(8))]
    struct Aligned<T>(T);

    let mut information = Aligned(T::default());
    let size = u32::try_from(size_of::<T>()).expect("these structures are small");
    // SAFETY: The handle is open while `file` is borrowed. The call writes at most `size` bytes,
    // which `information` has. It is the structure of this class, and any bytes are valid in it.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            T::CLASS,
            (&raw mut information.0).cast(),
            size,
        )
    }?;
    Ok(information.0)
}

/// The path of an open file without links.
#[expect(unsafe_code, reason = "the standard library has no call for this")]
fn path(file: &File) -> io::Result<OsString> {
    let mut path = vec![0; 1 << 15];
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: The handle is open while `file` is borrowed. The call only writes to `path`.
    let length = unsafe { GetFinalPathNameByHandleW(handle, &mut path, FILE_NAME_NORMALIZED) };
    match path.get(..length as usize) {
        Some(path) if !path.is_empty() => Ok(OsString::from_wide(path)),
        _ => Err(io::Error::last_os_error()),
    }
}
