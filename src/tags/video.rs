//! Tell which files are videos, and what kind of file each is.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use super::mp4::tracks;

/// How many bytes at the start of a file tell its kind.
const START: u64 = 1024;

/// A kind of file with a video.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Container {
    /// MP4, also with the extension of iTunes.
    Mp4,
    /// `QuickTime`, from which MP4 comes.
    QuickTime,
    /// Matroska.
    Matroska,
    /// `WebM`, a kind of Matroska.
    WebM,
    /// AVI.
    Avi,
    /// An MPEG transport stream, as broadcasts and Blu-ray discs have it.
    MpegTs,
    /// An MPEG program stream, as Video CDs and DVDs have it.
    MpegPs,
    /// ASF, the container of Windows Media.
    Asf,
    /// Flash Video.
    Flash,
    /// Ogg with a video, such as Theora.
    Ogg,
}

impl Container {
    /// Every kind.
    pub const ALL: [Self; 10] = [
        Self::Mp4,
        Self::QuickTime,
        Self::Matroska,
        Self::WebM,
        Self::Avi,
        Self::MpegTs,
        Self::MpegPs,
        Self::Asf,
        Self::Flash,
        Self::Ogg,
    ];

    /// What the kind is called.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4 video",
            Self::QuickTime => "QuickTime",
            Self::Matroska => "Matroska",
            Self::WebM => "WebM",
            Self::Avi => "AVI",
            Self::MpegTs => "MPEG transport stream",
            Self::MpegPs => "MPEG program stream",
            Self::Asf => "Windows Media",
            Self::Flash => "Flash Video",
            Self::Ogg => "Ogg video",
        }
    }

    /// The extensions of such files in capitals, with the usual one first.
    #[must_use]
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Mp4 => &["MP4", "M4V"],
            Self::QuickTime => &["MOV"],
            Self::Matroska => &["MKV"],
            Self::WebM => &["WebM"],
            Self::Avi => &["AVI"],
            Self::MpegTs => &["TS", "M2TS", "MTS"],
            Self::MpegPs => &["MPG", "MPEG"],
            Self::Asf => &["WMV", "ASF"],
            Self::Flash => &["FLV"],
            Self::Ogg => &["OGV"],
        }
    }

    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4-video",
            Self::QuickTime => "quicktime",
            Self::Matroska => "matroska",
            Self::WebM => "webm",
            Self::Avi => "avi",
            Self::MpegTs => "mpeg-ts",
            Self::MpegPs => "mpeg-ps",
            Self::Asf => "asf",
            Self::Flash => "flv",
            Self::Ogg => "ogg-video",
        }
    }

    /// The kind that a file is named like. An `.mp4` file can also be a song.
    pub(crate) fn named(path: &Path) -> Option<Self> {
        let own = path.extension()?;
        let is = |known: &&str| own.eq_ignore_ascii_case(known);
        let mut all = Self::ALL.into_iter();
        all.find(|kind| kind.extensions().iter().any(is))
    }

    /// The kind that a file starts like.
    fn of(start: &[u8]) -> Option<Self> {
        const ASF: &[u8] = b"\x30\x26\xb2\x75\x8e\x66\xcf\x11";
        let at = |place: usize, sign: &[u8]| {
            let rest = start.get(place..);
            rest.is_some_and(|rest| rest.starts_with(sign))
        };
        if at(0, b"\x1a\x45\xdf\xa3") {
            // The name of the kind follows its ID and its length.
            let webm = b"\x42\x82\x84webm";
            let webm = start.windows(webm.len()).any(|part| part == webm);
            return Some(if webm { Self::WebM } else { Self::Matroska });
        }
        // Older files of QuickTime start with one of these.
        let atoms: [&[u8]; 6] = [b"ftypqt  ", b"moov", b"mdat", b"wide", b"free", b"skip"];
        Some(if atoms.into_iter().any(|atom| at(4, atom)) {
            Self::QuickTime
        } else if at(4, b"ftyp") {
            Self::Mp4
        } else if at(0, b"RIFF") && at(8, b"AVI ") {
            Self::Avi
        } else if at(0, b"\0\0\x01\xba") {
            Self::MpegPs
        } else if at(0, ASF) {
            Self::Asf
        } else if at(0, b"FLV") {
            Self::Flash
        } else if at(0, b"OggS") {
            Self::Ogg
        } else if has_packets(start) {
            Self::MpegTs
        } else {
            return None;
        })
    }
}

/// Whether there are packets of a transport stream, each of which has the same byte at its start. A
/// recording can begin in the middle of one. On discs, four bytes more are before each.
fn has_packets(start: &[u8]) -> bool {
    [188, 192].into_iter().any(|size| {
        let mut first = 0..size;
        first.any(|first| (0..4).all(|packet| start.get(first + packet * size) == Some(&b'G')))
    })
}

fn start_of(path: &Path) -> io::Result<Vec<u8>> {
    let mut start = Vec::new();
    File::open(path)?.take(START).read_to_end(&mut start)?;
    Ok(start)
}

/// Whether a file is named like a transport stream and can still be source code.
pub(crate) fn can_be_code(path: &Path) -> bool {
    let extension = path.extension();
    extension.is_some_and(|own| own.eq_ignore_ascii_case("ts"))
}

/// Whether a file is a transport stream, as far as its first bytes tell.
pub(crate) fn is_stream(path: &Path) -> io::Result<bool> {
    Ok(Container::of(&start_of(path)?) == Some(Container::MpegTs))
}

/// The kind of video that a file is, or `None` for other files. One that starts in an unknown way
/// counts as what it is named like, as recordings can have a damaged start.
///
/// Songs and videos can both be in MP4 files, so there the tracks tell, whatever the name is. A
/// video that is named like a song would be saved as one otherwise.
pub(crate) fn container(path: &Path) -> io::Result<Option<Container>> {
    let named = Container::named(path);
    let found = Container::of(&start_of(path)?);
    let either = path
        .extension()
        .is_some_and(|own| own.eq_ignore_ascii_case("mp4"));
    let mp4 = match found {
        Some(kind) => matches!(kind, Container::Mp4 | Container::QuickTime),
        None => either,
    };
    if mp4 && (either || named.is_none()) {
        let tracks = tracks(path)?;
        // Without a list of its tracks, the name is all there is.
        let video = tracks.video || either && !tracks.sound;
        return Ok(found.or(named).filter(|_| video));
    }
    Ok(named.map(|named| found.unwrap_or(named)))
}
