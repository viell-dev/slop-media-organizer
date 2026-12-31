//! Asking a drive on Linux.

use std::{
    fs::File,
    io,
    os::{
        fd::AsRawFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    path::Path,
    ptr,
};

use super::{
    FRAMES, Frame, Table,
    marks::{self, Given, MARKS, READING, has_marks, split},
    requests::Requests,
};

/// The requests of `linux/cdrom.h`, with what they take.
const READ_HEADER: libc::Ioctl = 0x5305;
const READ_ENTRY: libc::Ioctl = 0x5306;
const READ_AUDIO: libc::Ioctl = 0x530e;
const LAST_SESSION: libc::Ioctl = 0x5310;

/// The request of `scsi/sg.h` for sending a drive a command of its own, and what stands for that and
/// for getting an answer in there.
const SEND: libc::Ioctl = 0x2285;
const COMMAND: i32 = b'S' as i32;
const FROM_DRIVE: i32 = -3;

/// The commands that a drive gets, and which kind of answer to READ CD is wanted: sectors with sound,
/// with that sound and with its marks.
const GET_CONFIGURATION: u8 = 0x46;
const READ_CD: u8 = 0xbe;
const SOUND: u8 = 1 << 2;
const WITH_MARKS: u8 = 0x10 | 0x02;

/// How many bytes a sector has with its marks.
pub(super) const MARKED: usize = marks::SOUND + MARKS;

/// How long a drive can take for a command, in milliseconds. Linux gives it as long for its own.
const PATIENCE: u32 = 60_000;

/// Places are counted in sectors.
const IN_SECTORS: u8 = 1;
/// The number of the entry that says where the last track ends.
const END: u8 = 0xaa;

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
    /// The higher half has the bits of the track.
    bits: u8,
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

#[repr(C)]
struct Command {
    kind: i32,
    direction: i32,
    question_size: u8,
    report_size: u8,
    pieces: u16,
    answer_size: u32,
    answer: *mut u8,
    question: *mut u8,
    report: *mut u8,
    patience: u32,
    flags: u32,
    id: i32,
    user: *mut libc::c_void,
    status: [u8; 4],
    host: u16,
    driver: u16,
    /// How many bytes the answer lacks.
    lacks: i32,
    duration: u32,
    /// The lowest bit is set if anything went wrong.
    info: u32,
}

/// A CD drive.
#[derive(Debug)]
pub struct Drive {
    device: File,
    pub(super) given: Given,
    pub(super) requests: Requests,
}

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
        let device = options.open(device.as_deref().unwrap_or(folder))?;
        Ok(Self {
            device,
            given: Given::default(),
            requests: Requests::default(),
        })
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
            Ok::<_, io::Error>((number, sector(entry.start)?, entry.bits >> 4))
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

    /// Whether the drive says that it can mark the sound that it could not correct.
    pub(super) fn says_marks(&self) -> bool {
        const SIZE: u8 = 16;
        let mut answer = [0; SIZE as usize];
        let mut question = [0; 10];
        // This asks for all features from that one on, of which only the first has room. Some drives do not
        // answer for a long time if they are asked for a single one.
        question[0] = GET_CONFIGURATION;
        question[2..4].copy_from_slice(&READING.to_be_bytes());
        question[8] = SIZE;
        let answered = self.send(&mut question, &mut answer);
        answered.is_ok_and(|lacks| has_marks(&answer[..answer.len() - lacks]))
    }

    pub(super) fn read_with_marks(
        &self,
        start: u32,
        sound: &mut [Frame],
        marks: &mut [bool],
    ) -> io::Result<()> {
        let sectors = sound.len() / FRAMES as usize;
        let mut answer = vec![0; sectors * MARKED];
        let mut question = [READ_CD, SOUND, 0, 0, 0, 0, 0, 0, 0, WITH_MARKS, 0, 0];
        question[2..6].copy_from_slice(&start.to_be_bytes());
        let sectors = u32::try_from(sectors).map_err(io::Error::other)?;
        question[6..9].copy_from_slice(&sectors.to_be_bytes()[1..]);
        if self.send(&mut question, &mut answer)? != 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        split(&answer, sound, marks);
        Ok(())
    }

    /// Send the drive a command, and return how many bytes the answer lacks.
    fn send(&self, question: &mut [u8], answer: &mut [u8]) -> io::Result<usize> {
        let mut command = Command {
            kind: COMMAND,
            direction: FROM_DRIVE,
            question_size: u8::try_from(question.len()).map_err(io::Error::other)?,
            report_size: 0,
            pieces: 0,
            answer_size: u32::try_from(answer.len()).map_err(io::Error::other)?,
            answer: answer.as_mut_ptr(),
            question: question.as_mut_ptr(),
            report: ptr::null_mut(),
            patience: PATIENCE,
            flags: 0,
            id: 0,
            user: ptr::null_mut(),
            status: [0; 4],
            host: 0,
            driver: 0,
            lacks: 0,
            duration: 0,
            info: 0,
        };
        self.ask(SEND, &mut command)?;
        if command.info & 1 == 0 {
            usize::try_from(command.lacks).map_err(io::Error::other)
        } else {
            Err(io::Error::other("the drive could not do this"))
        }
    }

    #[expect(unsafe_code, reason = "the standard library has no call for this")]
    fn ask<T>(&self, request: libc::Ioctl, question: &mut T) -> io::Result<()> {
        // SAFETY: Only this module calls this, and each request with the structure that it takes. The
        // one for sound points to a buffer that has room for its sectors and is borrowed meanwhile, and
        // so do those for the parts of a command, which has their sizes.
        let answer = unsafe { libc::ioctl(self.device.as_raw_fd(), request, question) };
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
        assert_eq!(
            (size_of::<Command>(), offset_of!(Command, answer)),
            (88, 16)
        );
        assert_eq!(offset_of!(Command, status), 64);
        assert_eq!(offset_of!(Command, lacks), 72);
        assert_eq!(offset_of!(Command, info), 80);
    }
}
