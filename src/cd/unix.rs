//! Asking a drive on Linux.

use std::{
    fs::File,
    io,
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    path::Path,
};

use super::{FRAMES, Frame, Table};

/// The requests of `linux/cdrom.h`, with what they take.
const READ_HEADER: libc::Ioctl = 0x5305;
const READ_ENTRY: libc::Ioctl = 0x5306;
const READ_AUDIO: libc::Ioctl = 0x530e;
const LAST_SESSION: libc::Ioctl = 0x5310;

/// Places are counted in sectors.
const IN_SECTORS: u8 = 1;
/// The number of the entry that says where the last track ends.
const END: u8 = 0xaa;
/// The bit that is set for a track with files.
const DATA: u8 = 0x40;

#[derive(Default)]
#[repr(C)]
struct Header {
    first: u8,
    last: u8,
}

#[derive(Default)]
#[repr(C)]
struct Entry {
    number: u8,
    kind: u8,
    unit: u8,
    start: i32,
    mode: u8,
}

#[derive(Default)]
#[repr(C)]
struct Session {
    start: i32,
    is_one: u8,
    unit: u8,
}

#[repr(C)]
struct Audio {
    start: i32,
    unit: u8,
    sectors: i32,
    sound: *mut Frame,
}

/// A CD drive.
#[derive(Debug)]
pub struct Drive(File);

impl Drive {
    /// Open the drive that a CD is in, given the folder that [stands for it](crate::tags::is_cd), or
    /// the drive itself, such as `/dev/sr0`.
    ///
    /// # Errors
    ///
    /// Fails if there is no such drive, or if the user may not use it.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let name = folder.file_name().unwrap_or_default().as_bytes();
        let device = name.strip_prefix(b"cdda:host=");
        let device = device.map(|name| Path::new("/dev").join(std::ffi::OsStr::from_bytes(name)));
        let mut options = File::options();
        // Without this, Linux only opens a drive for a disc with files.
        options.read(true).custom_flags(libc::O_NONBLOCK);
        options.open(device.as_deref().unwrap_or(folder)).map(Self)
    }

    pub(super) fn table(&self) -> io::Result<Table> {
        let mut header = Header::default();
        self.ask(READ_HEADER, &mut header)?;
        let entry = |number| {
            let unit = IN_SECTORS;
            let mut entry = Entry {
                number,
                unit,
                ..Entry::default()
            };
            self.ask(READ_ENTRY, &mut entry)?;
            Ok::<_, io::Error>((number, sector(entry.start)?, entry.kind & DATA != 0))
        };
        let mut session = Session {
            unit: IN_SECTORS,
            ..Session::default()
        };
        // Not every drive knows sessions.
        let has_several = self.ask(LAST_SESSION, &mut session).is_ok() && session.is_one != 0;
        Ok(Table {
            tracks: (header.first..=header.last)
                .map(entry)
                .collect::<io::Result<_>>()?,
            end: entry(END)?.1,
            session: has_several.then(|| sector(session.start)).transpose()?,
        })
    }

    pub(super) fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()> {
        let sectors = sound.len() / FRAMES as usize;
        let mut audio = Audio {
            start: i32::try_from(start).map_err(io::Error::other)?,
            unit: IN_SECTORS,
            sectors: i32::try_from(sectors).map_err(io::Error::other)?,
            sound: sound.as_mut_ptr(),
        };
        self.ask(READ_AUDIO, &mut audio)
    }

    #[expect(unsafe_code, reason = "the standard library has no call for this")]
    fn ask<T>(&self, request: libc::Ioctl, question: &mut T) -> io::Result<()> {
        // SAFETY: Only this module calls this, and each request with the structure that it takes. The
        // one for sound points to a buffer that has room for its sectors and is borrowed meanwhile.
        let answer = unsafe { libc::ioctl(self.0.as_raw_fd(), request, question) };
        if answer == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

fn sector(place: i32) -> io::Result<u32> {
    u32::try_from(place).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use std::mem::{offset_of, size_of};

    use super::*;

    /// As C has them on 64 bits.
    #[test]
    fn the_structures_are_those_of_linux() {
        assert_eq!((size_of::<Header>(), size_of::<Session>()), (2, 8));
        assert_eq!((size_of::<Entry>(), offset_of!(Entry, start)), (12, 4));
        assert_eq!((size_of::<Audio>(), offset_of!(Audio, sectors)), (24, 8));
        assert_eq!(offset_of!(Audio, sound), 16);
    }
}
