//! Tell which files are videos, and what kind of file each is.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use super::{Format, matroska, mp4};
use crate::{disc, tr_in};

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
    /// A DVD, as an image or by its [index](disc::folder).
    Dvd,
    /// A Blu-ray disc, likewise.
    BluRay,
}

impl Container {
    /// Every kind.
    pub const ALL: [Self; 12] = [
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
        Self::Dvd,
        Self::BluRay,
    ];

    /// What the kind is called.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Mp4 => tr_in!("file format", "MP4 video"),
            Self::QuickTime => "QuickTime",
            Self::Matroska => "Matroska",
            Self::WebM => "WebM",
            Self::Avi => "AVI",
            Self::MpegTs => tr_in!("file format", "MPEG transport stream"),
            Self::MpegPs => tr_in!("file format", "MPEG program stream"),
            Self::Asf => tr_in!("file format", "Windows Media video"),
            Self::Flash => "Flash Video",
            Self::Ogg => tr_in!("file format", "Ogg video"),
            Self::Dvd | Self::BluRay => Format::Video(self).label(),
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
            Self::MpegPs => &["MPG", "MPEG", "VOB"],
            Self::Asf => &["WMV", "ASF"],
            Self::Flash => &["FLV"],
            Self::Ogg => &["OGV"],
            Self::Dvd | Self::BluRay => &["ISO"],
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
            Self::Dvd => "dvd",
            Self::BluRay => "blu-ray",
        }
    }

    /// Whether it is a disc, whose files are not told apart by their extension.
    pub(crate) const fn is_disc(self) -> bool {
        matches!(self, Self::Dvd | Self::BluRay)
    }

    /// The kind that a file is named like. An `.mp4` file can also be a song, and an image can have
    /// either kind of disc or none.
    pub(crate) fn named(path: &Path) -> Option<Self> {
        if let Some(disc) = disc::index(path) {
            return Some(disc);
        }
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
            let webm = matroska::name(start).is_some_and(|name| name == "webm");
            return Some(if webm { Self::WebM } else { Self::Matroska });
        }
        // Older files of QuickTime start with one of these.
        let atoms: [&[u8]; 7] = [
            b"ftypqt  ",
            b"moov",
            b"mdat",
            b"wide",
            b"free",
            b"skip",
            b"pnot",
        ];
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

/// Whether a file is named like a video and can still be something else: source code in place of a
/// transport stream, or an image without a disc to play.
pub(crate) fn is_unclear(path: &Path) -> bool {
    let extension = path.extension();
    disc::is_image(path) || extension.is_some_and(|own| own.eq_ignore_ascii_case("ts"))
}

/// Whether a file with an [unclear](is_unclear) name is a video, as far as its start tells.
pub(crate) fn is_video(path: &Path) -> io::Result<bool> {
    if disc::is_image(path) {
        return Ok(disc::kind(path)?.is_some());
    }
    Ok(Container::of(&start_of(path)?) == Some(Container::MpegTs))
}

pub(super) struct Inspection {
    pub format: Option<Format>,
    pub audio: Option<(File, mp4::Movie)>,
}

/// The kind of video that a file is, or `None` for other files. One that starts in an unknown way
/// counts as what it is named like, as recordings can have a damaged start.
///
/// Songs and videos can both be in MP4 and Matroska files, so there the tracks tell, whatever the name
/// is. A video that is named like a song would be saved as one otherwise. Songs in Matroska files are
/// also found here, as only the player knows their length.
pub(super) fn inspect(path: &Path) -> io::Result<Inspection> {
    let video = |kind: Option<Container>| {
        Ok(Inspection {
            format: kind.map(Format::Video),
            audio: None,
        })
    };
    if disc::is_image(path) || disc::index(path).is_some() {
        return video(disc::kind(path)?);
    }
    let named = Container::named(path);
    let found = Container::of(&start_of(path)?);
    // The start tells enough, also in the copy that a save works on, which has no such name. The Windows
    // Media reader checks the streams and copy protection before playback.
    if let Some(Container::Asf | Container::Avi) = found {
        return video(found);
    }
    if let Some(Container::Matroska | Container::WebM) = found {
        let tracks = matroska::tracks(path)?;
        let song = path
            .extension()
            .is_some_and(|own| own.eq_ignore_ascii_case("mka"));
        // Without a list of its tracks, the name is all there is.
        return if !tracks.video && (tracks.sound || song) {
            Ok(Inspection {
                format: Some(Format::MatroskaAudio),
                audio: None,
            })
        } else {
            video(found)
        };
    }
    let either = path
        .extension()
        .is_some_and(|own| own.eq_ignore_ascii_case("mp4"));
    let mp4 = match found {
        Some(kind) => matches!(kind, Container::Mp4 | Container::QuickTime),
        None => either,
    };
    if mp4 && (either || named.is_none()) {
        let audio = mp4::inspect(path)?;
        let tracks = audio.as_ref().map_or_default(|(_, movie)| movie.tracks());
        // Without a list of its tracks, the name is all there is.
        if tracks.video || either && !tracks.sound {
            return video(found.or(named));
        }
        return Ok(Inspection {
            format: None,
            audio,
        });
    }
    video(named.map(|named| found.unwrap_or(named)))
}
