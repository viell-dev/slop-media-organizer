//! File formats, the kinds of metadata in them, and what the app does with those.

use lofty::file::FileType;

use super::{Container, aac, avi, dsd, musepack, rf64, tta};
use crate::{tr, tr_in, tr_mark_in, translation};

/// A format of files that the app can read, and write unless they are on a CD or have no
/// [metadata](Self::metadata).
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Format {
    /// MPEG audio, layer III.
    Mp3,
    /// MPEG audio, layer II. It has the [settings](Self::settings) of the other layer.
    Mp2,
    /// Raw AAC, without MP4 around it.
    Aac,
    /// FLAC.
    Flac,
    /// FLAC in an Ogg file.
    OggFlac,
    /// Vorbis in an Ogg file.
    OggVorbis,
    /// Opus in an Ogg file.
    Opus,
    /// Speex in an Ogg file.
    Speex,
    /// MP4 audio.
    M4a,
    /// Windows Media audio.
    Wma,
    /// `WavPack`.
    WavPack,
    /// Monkey's Audio.
    MonkeysAudio,
    /// Musepack.
    Musepack,
    /// TAK.
    Tak,
    /// True Audio.
    Tta,
    /// WAV.
    Wav,
    /// WAV with 64-bit sizes.
    Rf64,
    /// Broadcast WAV with 64-bit sizes. It has the settings of RF64.
    Bw64,
    /// AIFF.
    Aiff,
    /// DSD in a DSF file.
    Dsf,
    /// DSD in a DSDIFF file.
    Dsdiff,
    /// Matroska or `WebM` with nothing but sound.
    MatroskaAudio,
    /// A song on a music CD, which only looks like a WAV file. It has no settings, as nothing can be
    /// saved on a CD.
    Cd,
    /// A video. Only containers with editable tags have settings.
    Video(Container),
}

impl Format {
    /// Every format with settings of its own, in the order that they list them.
    pub const ALL: [Self; 26] = [
        Self::Mp3,
        Self::Aac,
        Self::Flac,
        Self::OggFlac,
        Self::OggVorbis,
        Self::Opus,
        Self::Speex,
        Self::M4a,
        Self::Video(Container::Mp4),
        Self::Video(Container::QuickTime),
        Self::WavPack,
        Self::MonkeysAudio,
        Self::Musepack,
        Self::Tak,
        Self::Tta,
        Self::Wav,
        Self::Rf64,
        Self::Aiff,
        Self::Dsf,
        Self::Dsdiff,
        Self::MatroskaAudio,
        Self::Video(Container::Matroska),
        Self::Video(Container::WebM),
        Self::Wma,
        Self::Video(Container::Asf),
        Self::Video(Container::Avi),
    ];

    /// The format name for display. Use [`Self::label`] in a file name or column.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Mp3 | Self::Mp2 => tr_in!("file format", "MPEG audio"),
            Self::Aac => tr_in!("file format", "Raw AAC"),
            Self::Flac => "FLAC",
            Self::OggFlac | Self::Cd => self.label(),
            Self::OggVorbis => "Ogg Vorbis",
            Self::Opus => "Opus",
            Self::Speex => "Speex",
            Self::M4a => tr_in!("file format", "MP4 audio"),
            Self::Wma => tr_in!("file format", "Windows Media audio"),
            Self::WavPack => "WavPack",
            Self::MonkeysAudio => "Monkey's Audio",
            Self::Musepack => "Musepack",
            Self::Tak => "TAK",
            Self::Tta => "True Audio",
            Self::Wav => "WAV",
            Self::Rf64 | Self::Bw64 => tr_in!("file format", "RF64 and BW64"),
            Self::Aiff => "AIFF",
            Self::Dsf => "DSF",
            Self::Dsdiff => "DSDIFF",
            Self::MatroskaAudio => tr_in!("file format", "Matroska audio"),
            Self::Video(container) => container.title(),
        }
    }

    /// What tells files of this format from others at a glance: their [extension](Self::extension), or
    /// what kind of disc they are on. These values also go into file names, in any language.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Video(Container::Dvd) => "DVD",
            Self::Video(Container::BluRay) => "Blu-ray",
            Self::Cd => "CD",
            Self::OggFlac => "Ogg FLAC",
            Self::Rf64 => "RF64",
            Self::Bw64 => "BW64",
            _ => self.extension(),
        }
    }

    /// The usual extension of such files, with capitals as in the name of the format. The media type
    /// of Ogg has `.ogg` for files with nothing but Vorbis, and `.opus` for those with Opus.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Video(container) => container.extensions()[0],
            Self::Mp3 => "MP3",
            Self::Mp2 => "MP2",
            Self::Aac => "AAC",
            Self::Flac => "FLAC",
            Self::OggFlac => "OGA",
            Self::OggVorbis => "Ogg",
            Self::Opus => "Opus",
            Self::Speex => "SPX",
            Self::M4a => "M4A",
            Self::Wma => "WMA",
            Self::WavPack => "WV",
            Self::MonkeysAudio => "APE",
            Self::Musepack => musepack::EXTENSIONS[0],
            Self::Tak => "TAK",
            Self::Tta => "TTA",
            Self::Wav | Self::Rf64 | Self::Bw64 | Self::Cd => "WAV",
            Self::Aiff => "AIFF",
            Self::Dsf => "DSF",
            Self::Dsdiff => "DFF",
            Self::MatroskaAudio => "MKA",
        }
    }

    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Mp3 => "mp3",
            Self::Mp2 => "mp2",
            Self::Aac => "aac",
            Self::Flac => "flac",
            Self::OggFlac => "ogg-flac",
            Self::OggVorbis => "ogg-vorbis",
            Self::Opus => "opus",
            Self::Speex => "speex",
            Self::M4a => "m4a",
            Self::Wma => "wma",
            Self::WavPack => "wavpack",
            Self::MonkeysAudio => "monkeys-audio",
            Self::Musepack => "musepack",
            Self::Tak => "tak",
            Self::Tta => "tta",
            Self::Wav => "wav",
            Self::Rf64 => "rf64",
            Self::Bw64 => "bw64",
            Self::Aiff => "aiff",
            Self::Dsf => "dsf",
            Self::Dsdiff => "dsdiff",
            Self::MatroskaAudio => "matroska-audio",
            Self::Cd => "cd",
            Self::Video(container) => container.code(),
        }
    }

    /// Whether players know such files by this extension as well as by the [usual
    /// one](Self::extension), so that a new name keeps it.
    #[must_use]
    pub fn goes_by(self, extension: &str) -> bool {
        let known = match self {
            // An audiobook.
            Self::M4a => &["M4A", "M4B"][..],
            Self::Wma => &["WMA", "ASF"],
            Self::Musepack => &musepack::EXTENSIONS,
            Self::OggFlac => &["Ogg"],
            Self::Rf64 => &["RF64"],
            Self::Bw64 => &["BW64"],
            Self::MatroskaAudio => &["MKA", "WebM"],
            Self::Video(container) => container.extensions(),
            _ => return false,
        };
        known
            .iter()
            .any(|known| known.eq_ignore_ascii_case(extension))
    }

    /// The format with this [`code`](Self::code).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        let videos = Container::ALL.map(Self::Video);
        let mut formats = Self::ALL
            .into_iter()
            .chain([Self::Mp2, Self::Bw64, Self::Cd])
            .chain(videos);
        formats.find(|format| format.code() == code)
    }

    /// The format whose settings files of this one follow.
    #[must_use]
    pub const fn settings(self) -> Self {
        match self {
            Self::Mp2 => Self::Mp3,
            Self::Bw64 => Self::Rf64,
            _ => self,
        }
    }

    pub(super) const fn of(file: FileType) -> Option<Self> {
        Some(match file {
            FileType::Mpeg => Self::Mp3,
            FileType::Flac => Self::Flac,
            FileType::OggFlac => Self::OggFlac,
            FileType::Vorbis => Self::OggVorbis,
            FileType::Opus => Self::Opus,
            FileType::Speex => Self::Speex,
            FileType::Mp4 => Self::M4a,
            FileType::WavPack => Self::WavPack,
            FileType::Ape => Self::MonkeysAudio,
            FileType::Wav => Self::Wav,
            FileType::Aiff => Self::Aiff,
            _ => return None,
        })
    }

    pub(super) const fn file_type(self) -> FileType {
        match self {
            Self::Mp3 | Self::Mp2 => FileType::Mpeg,
            Self::Aac => aac::AAC,
            Self::Tta => tta::TTA,
            Self::Flac => FileType::Flac,
            Self::OggFlac => FileType::OggFlac,
            Self::OggVorbis => FileType::Vorbis,
            Self::Opus => FileType::Opus,
            Self::Speex => FileType::Speex,
            Self::M4a | Self::Video(Container::Mp4 | Container::QuickTime) => FileType::Mp4,
            Self::WavPack => FileType::WavPack,
            // Lofty does not know Musepack or TAK, but writes the same tag in the same place.
            Self::MonkeysAudio | Self::Musepack | Self::Tak => FileType::Ape,
            Self::Wav | Self::Cd => FileType::Wav,
            Self::Rf64 | Self::Bw64 => rf64::RF64,
            Self::Aiff => FileType::Aiff,
            Self::Dsf => dsd::DSF,
            Self::Dsdiff => dsd::DSDIFF,
            Self::Video(Container::Avi) => avi::AVI,
            Self::Wma | Self::MatroskaAudio | Self::Video(_) => FileType::Custom("video"),
        }
    }

    /// The kinds of metadata that belong in such files, with what the app does with each until the
    /// user chooses otherwise.
    ///
    /// An `ID3v1` tag can also end a `WavPack`, Monkey's Audio, Musepack or TAK file, but then
    /// `FFmpeg` does not find the APE tag.
    #[must_use]
    pub const fn metadata(self) -> &'static [(Location, Use)] {
        match self {
            Self::Mp3 | Self::Mp2 | Self::Aac | Self::Tta => &[
                (Location::Id3, Use::Write),
                (Location::Ape, Use::Update),
                (Location::Id3v1, Use::Update),
                (Location::Lyrics3, Use::Read),
            ],
            Self::Flac | Self::OggFlac | Self::OggVorbis | Self::Opus | Self::Speex => {
                &[(Location::Vorbis, Use::Write)]
            }
            Self::M4a | Self::Video(Container::Mp4 | Container::QuickTime) => {
                &[(Location::Mp4, Use::Write)]
            }
            Self::WavPack | Self::MonkeysAudio | Self::Musepack | Self::Tak => {
                &[(Location::Ape, Use::Write), (Location::Id3v1, Use::Read)]
            }
            Self::Wav | Self::Rf64 | Self::Bw64 => {
                &[(Location::Id3, Use::Write), (Location::Riff, Use::Write)]
            }
            Self::Aiff => &[(Location::Id3, Use::Write), (Location::Aiff, Use::Update)],
            Self::Dsf => &[(Location::Id3, Use::Write)],
            Self::Dsdiff => &[(Location::Id3, Use::Write), (Location::Dsdiff, Use::Update)],
            Self::Wma | Self::Video(Container::Asf) => &[(Location::Asf, Use::Write)],
            Self::MatroskaAudio => &[(Location::MatroskaAudio, Use::Write)],
            Self::Video(Container::Matroska | Container::WebM) => {
                &[(Location::MatroskaVideo, Use::Write)]
            }
            Self::Video(Container::Avi) => &[(Location::Riff, Use::Read)],
            Self::Cd => &[(Location::Id3, Use::Read)],
            Self::Video(_) => &[],
        }
    }

    /// Whether a kind of metadata [belongs](Self::metadata) in such files.
    #[must_use]
    pub fn has(self, location: Location) -> bool {
        self.metadata().iter().any(|(own, _)| *own == location)
    }

    /// Whether a save can write a kind of metadata to such files. The rest can only be removed.
    #[must_use]
    pub fn writes(self, location: Location) -> bool {
        match location {
            _ if matches!(self, Self::Cd | Self::Video(Container::Avi)) => false,
            Location::Lyrics3 => false,
            Location::Id3v1 => matches!(self.settings(), Self::Mp3 | Self::Aac | Self::Tta),
            _ => self.has(location),
        }
    }
}

/// A kind of metadata that a file can have.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Location {
    /// `ID3v2`. A field is a frame: its ID, `TXXX:` and the description of a user text frame, or
    /// `TIPL:` and the role of the people in the list of credits.
    Id3,
    /// Vorbis comments in FLAC, Ogg FLAC, Ogg Vorbis, Opus and Speex files.
    Vorbis,
    /// MP4. A field is an atom, written as its four characters, or as `----:`, its namespace, a
    /// colon and its name.
    Mp4,
    /// Windows Media. A field is an attribute of the whole file.
    Asf,
    /// The tags of a Matroska or `WebM` file with nothing but sound. A field is the level and the name
    /// of a tag about the whole file, with a colon between them, or only a name. The title of the file
    /// itself is `INFO:TITLE`.
    MatroskaAudio,
    /// The same of a video, in which other levels are usual.
    MatroskaVideo,
    /// An APE tag. A field is an item.
    Ape,
    /// RIFF INFO. A field is the ID of a chunk.
    Riff,
    /// The text chunks of an AIFF file.
    Aiff,
    /// The title and the artist in the fields of a DSDIFF file itself.
    Dsdiff,
    /// Lyrics3, which comes right before an `ID3v1` tag.
    Lyrics3,
    /// `ID3v1`.
    Id3v1,
}

impl Location {
    /// Whether it is that of a Matroska file, with or without a video.
    #[must_use]
    pub const fn is_matroska(self) -> bool {
        matches!(self, Self::MatroskaAudio | Self::MatroskaVideo)
    }

    /// Earlier lists cannot express a preference for a file format the app did not support.
    pub(crate) const fn defaults_for_old_lists(self) -> bool {
        matches!(self, Self::Asf | Self::MatroskaAudio | Self::MatroskaVideo)
    }

    /// Every kind, in the order that a save writes them. `ID3v1` is last in a file too.
    pub const ALL: [Self; 12] = [
        Self::Id3,
        Self::Vorbis,
        Self::Mp4,
        Self::Asf,
        Self::MatroskaAudio,
        Self::MatroskaVideo,
        Self::Ape,
        Self::Riff,
        Self::Aiff,
        Self::Dsdiff,
        Self::Lyrics3,
        Self::Id3v1,
    ];

    /// The label in the settings.
    #[must_use]
    pub fn title(self) -> &'static str {
        translation::find_in(self.title_context(), self.english_title())
    }

    /// Matroska has the same titles here as in the list of file formats.
    const fn title_context(self) -> &'static str {
        if self.is_matroska() {
            "file format"
        } else {
            "metadata"
        }
    }

    const fn english_title(self) -> &'static str {
        match self {
            Self::Id3 => "ID3v2",
            Self::Vorbis => tr_mark_in!("metadata", "Vorbis comment"),
            Self::Mp4 => "MP4",
            Self::Asf => "Windows Media",
            Self::MatroskaAudio => tr_mark_in!("file format", "Matroska audio"),
            Self::MatroskaVideo => tr_mark_in!("file format", "Matroska video"),
            Self::Ape => "APEv2",
            Self::Riff => "RIFF INFO",
            Self::Aiff => tr_mark_in!("metadata", "AIFF text"),
            Self::Dsdiff => tr_mark_in!("metadata", "DSDIFF text"),
            Self::Lyrics3 => "Lyrics3",
            Self::Id3v1 => "ID3v1",
        }
    }

    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Id3 => "id3",
            Self::Vorbis => "vorbis",
            Self::Mp4 => "mp4",
            Self::Asf => "asf",
            Self::MatroskaAudio => "matroska-audio",
            Self::MatroskaVideo => "matroska-video",
            Self::Ape => "ape",
            Self::Riff => "riff",
            Self::Aiff => "aiff",
            Self::Dsdiff => "dsdiff",
            Self::Lyrics3 => "lyrics3",
            Self::Id3v1 => "id3v1",
        }
    }

    /// The kind with this [`code`](Self::code).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|location| location.code() == code)
    }
}

/// The metadata of one kind that a file has, with its version.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TagKind {
    /// `ID3v2.2`, which can only be read.
    Id3v22,
    /// `ID3v2.3`.
    Id3v23,
    /// `ID3v2.4`.
    Id3v24,
    /// Vorbis comments with text that is not UTF-8.
    VorbisLegacy,
    /// Vorbis comments in FLAC, Ogg FLAC, Vorbis, Opus or Speex.
    Vorbis,
    /// MP4 item list read with a numbered genre.
    Mp4Gnre,
    /// An `APEv1` tag.
    ApeV1,
    /// MP4 item list.
    Mp4,
    /// Windows Media. A field is an attribute of the whole file.
    Asf,
    /// Tags of a Matroska file with nothing but sound.
    MatroskaAudio,
    /// Tags of a Matroska video.
    MatroskaVideo,
    /// APE items.
    Ape,
    /// RIFF INFO.
    Riff,
    /// AIFF text chunks.
    Aiff,
    /// The fields of DSDIFF itself.
    Dsdiff,
    /// Lyrics3.
    Lyrics3,
    /// `ID3v1`.
    Id3v1,
}

impl TagKind {
    const ALL: [Self; 17] = [
        Self::VorbisLegacy,
        Self::Mp4Gnre,
        Self::ApeV1,
        Self::Id3v22,
        Self::Id3v23,
        Self::Id3v24,
        Self::Vorbis,
        Self::Mp4,
        Self::Asf,
        Self::MatroskaAudio,
        Self::MatroskaVideo,
        Self::Ape,
        Self::Riff,
        Self::Aiff,
        Self::Dsdiff,
        Self::Lyrics3,
        Self::Id3v1,
    ];

    /// The kind of metadata without its version.
    #[must_use]
    pub const fn location(self) -> Location {
        match self {
            Self::Id3v22 | Self::Id3v23 | Self::Id3v24 => Location::Id3,
            Self::VorbisLegacy | Self::Vorbis => Location::Vorbis,
            Self::Mp4Gnre | Self::Mp4 => Location::Mp4,
            Self::Asf => Location::Asf,
            Self::MatroskaAudio => Location::MatroskaAudio,
            Self::MatroskaVideo => Location::MatroskaVideo,
            Self::ApeV1 | Self::Ape => Location::Ape,
            Self::Riff => Location::Riff,
            Self::Aiff => Location::Aiff,
            Self::Dsdiff => Location::Dsdiff,
            Self::Lyrics3 => Location::Lyrics3,
            Self::Id3v1 => Location::Id3v1,
        }
    }

    /// The name for display. Keep the English name in diagnostics.
    #[must_use]
    pub fn name(self) -> &'static str {
        translation::find_in(self.location().title_context(), self.english_name())
    }

    pub(super) const fn english_name(self) -> &'static str {
        match self {
            Self::Id3v22 => "ID3v2.2",
            Self::Id3v23 => "ID3v2.3",
            Self::Id3v24 => "ID3v2.4",
            Self::VorbisLegacy => tr_mark_in!("metadata", "Vorbis comment (not UTF-8)"),
            Self::Mp4Gnre => "MP4 (gnre)",
            Self::ApeV1 => "APEv1",
            _ => self.location().english_title(),
        }
    }

    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Id3v22 => "id3v2.2",
            Self::Id3v23 => "id3v2.3",
            Self::Id3v24 => "id3v2.4",
            Self::VorbisLegacy => "vorbis-legacy",
            Self::Mp4Gnre => "mp4-gnre",
            Self::ApeV1 => "apev1",
            _ => self.location().code(),
        }
    }

    /// The kind with this [`code`](Self::code).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.code() == code)
    }
}

/// What the app does with a kind of metadata, or with a field of a tag.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Use {
    /// It gives the tag a value. A save stores the value of the tag in it, and adds it if it is
    /// missing.
    Write,
    /// It gives the tag a value. A save stores the value of the tag in it if the file has it.
    Update,
    /// It gives the tag a value, and a save leaves it as it is.
    Read,
    /// It gives the tag a value, and a save takes it out of the file.
    Take,
    /// A save takes it out of the file.
    Remove,
    /// The app does nothing with it.
    Ignore,
}

impl Use {
    /// Every use, in the order that the app offers them.
    pub const ALL: [Self; 6] = [
        Self::Write,
        Self::Update,
        Self::Read,
        Self::Take,
        Self::Remove,
        Self::Ignore,
    ];

    /// Setting every alias to write or update could put the same value in many fields.
    /// Writing is chosen one field at a time.
    pub const BULK: [Self; 4] = [Self::Read, Self::Take, Self::Remove, Self::Ignore];

    /// The label in Tag Mapping. Store [`Self::code`] in the library.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Write => tr_in!("use of a metadata field", "Read and write"),
            Self::Update => tr_in!("use of a metadata field", "Read and update"),
            Self::Read => tr_in!("use of a metadata field", "Read only"),
            Self::Take => tr_in!("use of a metadata field", "Read and remove"),
            Self::Remove => tr_in!("use of a metadata field", "Remove"),
            Self::Ignore => tr_in!("use of a metadata field", "Ignore"),
        }
    }

    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Update => "update",
            Self::Read => "read",
            Self::Take => "take",
            Self::Remove => "remove",
            Self::Ignore => "ignore",
        }
    }

    /// The use with this [`code`](Self::code).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|usage| usage.code() == code)
    }

    /// Whether it gives the tag a value.
    #[must_use]
    pub const fn reads(self) -> bool {
        matches!(self, Self::Write | Self::Update | Self::Read | Self::Take)
    }

    /// Whether a save stores values in it.
    #[must_use]
    pub const fn writes(self) -> bool {
        matches!(self, Self::Write | Self::Update)
    }

    /// Whether a save takes it out of the file.
    #[must_use]
    pub const fn removes(self) -> bool {
        matches!(self, Self::Take | Self::Remove)
    }
}

/// The version of `ID3v2` that a save writes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Id3Version {
    /// `ID3v2.4`, also for a file with an older one.
    #[default]
    V4,
    /// `ID3v2.3`, also for a file with another one.
    V3,
    /// The one that the file has. That is `ID3v2.4` for a new tag and for `ID3v2.2`, which no
    /// program writes any more.
    Same,
}

impl Id3Version {
    /// Every choice, in the order that the app offers them.
    pub const ALL: [Self; 3] = [Self::V4, Self::V3, Self::Same];

    /// The label in the metadata settings. Store [`Self::code`] in the library.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::V4 => "ID3v2.4",
            Self::V3 => "ID3v2.3",
            Self::Same => tr!("The version that the file has"),
        }
    }

    /// A stable name for the library index.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::V4 => "2.4",
            Self::V3 => "2.3",
            Self::Same => "same",
        }
    }

    /// The choice with this [`code`](Self::code).
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|version| version.code() == code)
    }

    /// The kind of tag that a file gets if it has this one.
    pub(super) const fn of(self, before: Option<TagKind>) -> TagKind {
        match (self, before) {
            (Self::V3, _) | (Self::Same, Some(TagKind::Id3v23)) => TagKind::Id3v23,
            _ => TagKind::Id3v24,
        }
    }
}
