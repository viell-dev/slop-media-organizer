//! Listings on Windows. Those of a network share tell the versions of the files too, as opening each
//! file for that takes many times as long as the listing.

use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    mem::offset_of,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};

use windows::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, HANDLE},
    Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_ID_BOTH_DIR_INFO, FILE_INFO_BY_HANDLE_CLASS, FILE_LIST_DIRECTORY,
        FileIdBothDirectoryInfo, FileIdBothDirectoryRestartInfo, GetFileInformationByHandleEx,
    },
};

use super::{Entry, Kind, plain};
use crate::{
    stat::{Stat, system},
    tags::Version,
};

/// How much of a listing to ask for at once, in units of 8 bytes. A network share sends up to 64 KiB
/// at a time.
const BUFFER: usize = (64 << 10) / size_of::<u64>();

/// The bit in the kind of a reparse point that says that it stands for something else, as symbolic
/// links and mounted folders do. Others are files and folders that a drive stores in its own way.
const STANDS_FOR_ANOTHER: u32 = 0x2000_0000;

/// What is known of the drive that a folder is on.
#[derive(Clone, Copy, Default)]
pub(crate) enum Drive {
    #[default]
    Unknown,
    /// Listings are not to tell versions.
    ///
    /// That is so on the computer's own drives, where a file is opened quickly. For a file with
    /// several names, their listings can be behind, as a change shows only by the name that it was
    /// made with. A share of another Windows computer has the same flaw, which is taken for the
    /// time that it saves.
    Plain,
    /// Listings tell versions. The drive has this serial number.
    Telling(u64),
}

pub(super) fn list(folder: &Path, drive: Drive) -> io::Result<Vec<io::Result<Entry>>> {
    if let Drive::Plain = drive {
        return plain(folder, drive);
    }
    match telling(folder, drive) {
        Ok(Some(entries)) => Ok(entries.into_iter().map(Ok).collect()),
        Ok(None) => plain(folder, Drive::Plain),
        // The usual way may work, and otherwise has the usual errors.
        Err(_) => plain(folder, Drive::Unknown),
    }
}

/// List a folder with the versions of its files. Returns `None` if its drive turns out to be
/// [plain](Drive::Plain).
fn telling(folder: &Path, drive: Drive) -> io::Result<Option<Vec<Entry>>> {
    let folder = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(folder)?;
    let known = match drive {
        Drive::Telling(volume) => Some(volume),
        _ if system::is_remote(&folder) => None,
        _ => return Ok(None),
    };
    let records = records(&folder)?;
    let volume = if let Some(volume) = known {
        volume
    } else {
        // The numbers in a listing are shorter than those that some drives have. The folder is in its
        // own listing, which tells whether they agree.
        let (volume, number) = Stat::of(&folder)?.id;
        let own = records.iter().find(|record| record.name == ".");
        if own.is_none_or(|own| own.number != number) {
            return Ok(None);
        }
        volume
    };
    let entries = records.into_iter();
    let entries = entries.filter(|record| record.name != "." && record.name != "..");
    Ok(Some(entries.map(|record| record.entry(volume)).collect()))
}

/// Everything that is in the listing of a folder.
fn records(folder: &File) -> io::Result<Vec<Record>> {
    let mut records = Vec::new();
    let mut class = FileIdBothDirectoryRestartInfo;
    loop {
        let part = match part(folder, class) {
            Ok(part) => part,
            Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => return Ok(records),
            Err(error) => return Err(error.into()),
        };
        let mut rest = Some(&part[..]);
        while let Some(bytes) = rest {
            let record = Record::read(bytes).ok_or(io::ErrorKind::InvalidData)?;
            rest = (record.next > 0).then(|| bytes.get(record.next..).unwrap_or_default());
            records.push(record);
        }
        class = FileIdBothDirectoryInfo;
    }
}

/// The next part of a folder's listing.
#[expect(unsafe_code, reason = "the standard library lists without numbers")]
fn part(folder: &File, class: FILE_INFO_BY_HANDLE_CLASS) -> windows::core::Result<Vec<u8>> {
    let mut buffer = vec![0_u64; BUFFER];
    let size = u32::try_from(size_of_val(&buffer[..])).expect("the buffer is small");
    // SAFETY: The handle is open while `folder` is borrowed. The call writes at most `size` bytes,
    // which `buffer` has, and any bytes are valid in it. It is aligned as the structure is.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(folder.as_raw_handle()),
            class,
            buffer.as_mut_ptr().cast(),
            size,
        )
    }?;
    Ok(buffer.into_iter().flat_map(u64::to_ne_bytes).collect())
}

/// What a listing tells of a file or folder.
struct Record {
    /// Where the next one starts, counted from this one, or 0 for the last.
    next: usize,
    name: OsString,
    attributes: u32,
    /// The kind of a reparse point.
    tag: u32,
    size: u64,
    written: i64,
    number: u64,
}

impl Record {
    /// Read the first record, unless it is cut off.
    fn read(bytes: &[u8]) -> Option<Self> {
        type Info = FILE_ID_BOTH_DIR_INFO;
        let short = |at: usize| Some(u32::from_ne_bytes(*bytes.get(at..)?.first_chunk()?));
        let long = |at: usize| Some(i64::from_ne_bytes(*bytes.get(at..)?.first_chunk()?));
        let name = bytes.get(offset_of!(Info, FileName)..)?;
        let length = short(offset_of!(Info, FileNameLength))?;
        let (name, _) = name.get(..length as usize)?.as_chunks();
        let name: Vec<_> = name.iter().map(|unit| u16::from_ne_bytes(*unit)).collect();
        Some(Self {
            next: short(offset_of!(Info, NextEntryOffset))? as usize,
            name: OsString::from_wide(&name),
            attributes: short(offset_of!(Info, FileAttributes))?,
            // Only a file that is no reparse point has extended attributes, whose size this is.
            tag: short(offset_of!(Info, EaSize))?,
            size: long(offset_of!(Info, EndOfFile))?.cast_unsigned(),
            written: long(offset_of!(Info, LastWriteTime))?,
            number: long(offset_of!(Info, FileId))?.cast_unsigned(),
        })
    }

    fn entry(self, volume: u64) -> Entry {
        let has = |attribute: u32| self.attributes & attribute != 0;
        let reparse = has(FILE_ATTRIBUTE_REPARSE_POINT.0);
        let kind = if reparse && self.tag & STANDS_FOR_ANOTHER != 0 {
            Kind::Link
        } else if !has(FILE_ATTRIBUTE_DIRECTORY.0) {
            Kind::File
        } else if reparse {
            // It can be on another server.
            Kind::Folder(Drive::Unknown)
        } else {
            Kind::Folder(Drive::Telling(volume))
        };
        // These numbers say that the drive has none.
        let numbered = !matches!(self.number, 0 | u64::MAX);
        let tells = matches!(kind, Kind::File) && !reparse && numbered;
        let version = tells.then(|| Version {
            file_id: (volume, self.number),
            size: self.size,
            modified: system::since_epoch(self.written),
        });
        Entry {
            name: self.name,
            kind: Ok(kind),
            version,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record of a file named `a.b` with these attributes, this tag and this number.
    fn record(attributes: u32, tag: u32, number: u64) -> Vec<u8> {
        let mut bytes = vec![0; offset_of!(FILE_ID_BOTH_DIR_INFO, FileName)];
        let mut put = |at: usize, value: &[u8]| bytes[at..at + value.len()].copy_from_slice(value);
        put(
            offset_of!(FILE_ID_BOTH_DIR_INFO, FileNameLength),
            &6_u32.to_ne_bytes(),
        );
        put(
            offset_of!(FILE_ID_BOTH_DIR_INFO, FileAttributes),
            &attributes.to_ne_bytes(),
        );
        put(
            offset_of!(FILE_ID_BOTH_DIR_INFO, EaSize),
            &tag.to_ne_bytes(),
        );
        put(
            offset_of!(FILE_ID_BOTH_DIR_INFO, FileId),
            &number.to_ne_bytes(),
        );
        bytes.extend("a.b".encode_utf16().flat_map(u16::to_ne_bytes));
        bytes
    }

    #[test]
    fn what_a_file_is_decides_whether_its_version_is_taken_from_a_listing() {
        const FOLDER: u32 = FILE_ATTRIBUTE_DIRECTORY.0;
        const REPARSE: u32 = FILE_ATTRIBUTE_REPARSE_POINT.0;
        const SYMLINK: u32 = 0xa000_000c;
        const DEDUPLICATED: u32 = 0x8000_0013;
        const OTHER_SERVER: u32 = 0x8000_000a;
        let entry = |attributes, tag, number| {
            let entry = Record::read(&record(attributes, tag, number))
                .unwrap()
                .entry(5);
            assert_eq!(entry.name, "a.b");
            (
                entry.kind.unwrap(),
                entry.version.map(|version| version.file_id),
            )
        };
        // The tag of what is no reparse point is a size.
        let plain = entry(0, SYMLINK, 8);
        assert!(matches!(plain, (Kind::File, Some((5, 8)))));
        assert!(matches!(entry(0, 0, 0), (Kind::File, None)));
        assert!(matches!(entry(0, 0, u64::MAX), (Kind::File, None)));
        assert!(matches!(
            entry(REPARSE, DEDUPLICATED, 8),
            (Kind::File, None)
        ));
        assert!(matches!(entry(REPARSE, SYMLINK, 8), (Kind::Link, None)));
        let link = entry(REPARSE | FOLDER, SYMLINK, 8);
        assert!(matches!(link, (Kind::Link, None)));
        let folder = entry(FOLDER, 0, 8);
        assert!(matches!(folder, (Kind::Folder(Drive::Telling(5)), None)));
        let folder = entry(REPARSE | FOLDER, OTHER_SERVER, 8);
        assert!(matches!(folder, (Kind::Folder(Drive::Unknown), None)));
    }

    #[test]
    fn a_record_that_is_cut_off_is_not_read() {
        let bytes = record(0, 0, 8);
        assert!(Record::read(&bytes).is_some());
        for length in 0..bytes.len() {
            assert!(Record::read(&bytes[..length]).is_none(), "{length}");
        }
    }
}
