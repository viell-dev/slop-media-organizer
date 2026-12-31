//! Asking a drive on Windows.

use std::{
    ffi::c_void,
    fs::File,
    io,
    os::windows::io::AsRawHandle,
    path::{Component, Path, Prefix},
    ptr,
};

use windows::Win32::{
    Devices::Cdrom::{
        CD_RAW_SECTOR_WITH_C2_SIZE, CDDA, CDROM_READ_TOC_EX, CDROM_TOC, CDROM_TOC_SESSION_DATA,
        IOCTL_CDROM_GET_CONFIGURATION, IOCTL_CDROM_GET_LAST_SESSION, IOCTL_CDROM_RAW_READ,
        IOCTL_CDROM_READ_TOC, IOCTL_CDROM_READ_TOC_EX, RAW_READ_INFO, RawWithC2, TRACK_MODE_TYPE,
    },
    Foundation::HANDLE,
    System::IO::DeviceIoControl,
};

use super::{
    FRAMES, Frame, SECTORS_IN_A_SECOND, Table,
    marks::{Given, READING, has_marks, split},
    requests::Requests,
    text::Texts,
};

/// The first two seconds of a disc are before its first sector.
const BEFORE_START: u32 = 150;
/// Windows counts places on a CD as if each sector had so many bytes, also those with sound.
const COUNTED: i64 = 2048;
/// How many bytes a sector has with its marks.
pub(super) const MARKED: usize = CD_RAW_SECTOR_WITH_C2_SIZE as usize;
/// The question for the texts of a CD, and how long the answer can be. That is up to 256 packs in each
/// of 8 languages, and what comes before them.
const CD_TEXT: u8 = 5;
const TEXTS: usize = 4 + 8 * 256 * 18;

/// `GET_CONFIGURATION_IOCTL_INPUT` of `ntddcdrm.h`, which the crate for Windows does not have.
#[repr(C)]
struct Configuration {
    feature: u32,
    /// 2 asks only for `feature`.
    kind: u32,
    reserved: [*const u8; 2],
}

/// A CD drive.
#[derive(Debug)]
pub struct Drive {
    device: File,
    pub(super) given: Given,
    pub(super) requests: Requests,
}

impl Drive {
    /// Open the drive that a CD is in, such as `D:\`.
    ///
    /// # Errors
    ///
    /// Fails if there is no such drive, or if the user may not use it.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let letter = match folder.components().next() {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => Some(char::from(letter)),
                _ => None,
            },
            _ => None,
        };
        let letter = letter.ok_or(io::ErrorKind::NotFound)?;
        Ok(Self {
            device: File::open(format!(r"\\.\{letter}:"))?,
            given: Given::default(),
            requests: Requests::default(),
        })
    }

    pub(super) fn table(&self) -> io::Result<Table> {
        let mut toc = CDROM_TOC::default();
        self.ask(
            IOCTL_CDROM_READ_TOC,
            None::<&()>,
            (&raw mut toc).cast(),
            size_of_val(&toc),
        )?;
        let count = usize::from(toc.LastTrack.saturating_sub(toc.FirstTrack)) + 1;
        let entries = toc
            .TrackData
            .get(..=count)
            .ok_or(io::ErrorKind::InvalidData)?;
        let entries = entries.iter().map(|entry| {
            let [_, minutes, seconds, sectors] = entry.Address.map(u32::from);
            let start = (minutes * 60 + seconds) * SECTORS_IN_A_SECOND + sectors;
            let start = start.saturating_sub(BEFORE_START);
            // The higher half says something else.
            (entry.TrackNumber, start, entry._bitfield & 0xf)
        });
        let mut tracks: Vec<_> = entries.collect();
        // The last entry says where the last track ends.
        let end = tracks.pop().map_or(0, |(_, end, _)| end);
        let session = self.last_session().ok().flatten();
        let session = tracks.iter().find(|(number, ..)| Some(*number) == session);
        let session = session.map(|(_, start, _)| *start);
        Ok(Table {
            tracks,
            end,
            session,
        })
    }

    /// The number of the first track in the last session, if there are several.
    fn last_session(&self) -> io::Result<Option<u8>> {
        let mut last = CDROM_TOC_SESSION_DATA::default();
        let size = size_of_val(&last);
        self.ask(
            IOCTL_CDROM_GET_LAST_SESSION,
            None::<&()>,
            (&raw mut last).cast(),
            size,
        )?;
        let has_several = last.FirstCompleteSession != last.LastCompleteSession;
        Ok(has_several.then_some(last.TrackData[0].TrackNumber))
    }

    /// The texts that the disc has beside its songs. Most have none, and not every drive knows them.
    pub(crate) fn texts(&self) -> io::Result<Texts> {
        let question = CDROM_READ_TOC_EX {
            _bitfield: CD_TEXT,
            ..CDROM_READ_TOC_EX::default()
        };
        let mut answer = vec![0; TEXTS];
        let read = self.ask(
            IOCTL_CDROM_READ_TOC_EX,
            Some(&question),
            answer.as_mut_ptr().cast(),
            TEXTS,
        )?;
        // Before the packs, the answer says how long it is.
        Ok(Texts::read(answer.get(4..read).unwrap_or_default()))
    }

    pub(super) fn read(&self, start: u32, sound: &mut [Frame]) -> io::Result<()> {
        self.read_as(CDDA, start, sound.as_flattened_mut())
    }

    /// Whether the drive says that it can mark the sound that it could not correct.
    pub(super) fn says_marks(&self) -> bool {
        let question = Configuration {
            feature: READING.into(),
            kind: 2,
            reserved: [ptr::null(); 2],
        };
        let mut answer = [0_u8; 16];
        let read = self.ask(
            IOCTL_CDROM_GET_CONFIGURATION,
            Some(&question),
            answer.as_mut_ptr().cast(),
            answer.len(),
        );
        read.is_ok_and(|read| has_marks(&answer[..read]))
    }

    pub(super) fn read_with_marks(
        &self,
        start: u32,
        sound: &mut [Frame],
        marks: &mut [bool],
    ) -> io::Result<()> {
        let sectors = sound.len() / FRAMES as usize;
        let mut answer = vec![0; sectors * MARKED];
        self.read_as(RawWithC2, start, &mut answer)?;
        split(&answer, sound, marks);
        Ok(())
    }

    /// Fill `answer` with sectors from `start` on that have what `mode` says.
    fn read_as(&self, mode: TRACK_MODE_TYPE, start: u32, answer: &mut [u8]) -> io::Result<()> {
        let size = if mode == RawWithC2 {
            MARKED
        } else {
            size_of::<[Frame; FRAMES as usize]>()
        };
        let place = RAW_READ_INFO {
            DiskOffset: i64::from(start) * COUNTED,
            SectorCount: u32::try_from(answer.len() / size).map_err(io::Error::other)?,
            TrackMode: mode,
        };
        let size = answer.len();
        let read = self.ask(
            IOCTL_CDROM_RAW_READ,
            Some(&place),
            answer.as_mut_ptr().cast(),
            size,
        )?;
        if read == size {
            Ok(())
        } else {
            Err(io::ErrorKind::UnexpectedEof.into())
        }
    }

    /// Ask the drive, and return how many bytes the answer has.
    #[expect(unsafe_code, reason = "the standard library has no call for this")]
    fn ask<T>(
        &self,
        request: u32,
        question: Option<&T>,
        answer: *mut c_void,
        size: usize,
    ) -> io::Result<usize> {
        let mut read = 0;
        let asked = question.map_or(0, |_| size_of::<T>());
        // SAFETY: Only this module calls this, and each request with the structures that it takes and
        // gives, of which those of the answer can have any bytes. The answer has room for `size` of
        // them and is borrowed meanwhile.
        unsafe {
            DeviceIoControl(
                HANDLE(self.device.as_raw_handle()),
                request,
                question.map(|question| (&raw const *question).cast()),
                u32::try_from(asked).map_err(io::Error::other)?,
                Some(answer),
                u32::try_from(size).map_err(io::Error::other)?,
                Some(&raw mut read),
                None,
            )
        }?;
        Ok(read as usize)
    }
}
