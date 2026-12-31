//! Read audio properties and edit the tags of a file without a display.
//!
//! A file can have several kinds of metadata, such as `ID3v2` and `ID3v1` ([`Location`]). A read
//! gives every text item of each by its native key ([`Tags`]). What these mean is up to the
//! definitions in [`Custom`]: every [`Field`] has one list of keys over all kinds of metadata, and
//! the first one with a value gives the field its value ([`InFile`]). The built-in lists follow
//! [MusicBrainz Picard's mapping](https://picard-docs.musicbrainz.org/en/latest/appendices/tag_mapping.html)
//! and know where other programs store the same. A custom tag ([`CustomTag`]) is a field whose keys
//! the user chose. As the items outlive the read, the values can be found again for other
//! definitions without the file.
//!
//! Each kind of metadata in each format, and each key of a field, has a [`Use`]: whether the app
//! reads it, writes it or takes it out of the file. From those, the edits and the values that only
//! the library has, a [`Plan`] works out what a save changes in a file. [`save::Change`] does that
//! in a copy, reads it back, and puts it in the place of the file if it is as planned.

mod aac;
mod asf;
mod avi;
mod binary;
mod carry;
mod cd;
mod custom;
mod date;
mod dsd;
mod error;
mod field;
mod format;
mod genre;
mod id3;
mod id3v1;
mod items;
mod kept;
mod keys;
mod lyrics3;
mod matroska;
mod mp4;
mod musepack;
mod musicians;
mod native;
pub mod pictures;
mod plan;
mod position;
mod preview;
mod rating;
pub mod release;
mod rf64;
pub mod save;
mod split;
mod tak;
mod text;
mod tta;
mod values;
mod video;
pub(crate) use carry::{Original, Parts, carry};
#[cfg(windows)]
pub(crate) use cd::is_disc_drive;
pub(crate) use cd::unlisted_on_cd;
pub use cd::{is_cd, is_on_cd, may_be_cd, number_on_cd};
pub use custom::{Custom, CustomId, CustomTag, Invalid, NativeKey, Part, Rules};
pub use date::DatePart;
pub(crate) use date::{iso as iso_date, replace as replace_date, shown as shown_date};
pub(crate) use dsd::is_dsd;
pub use error::Error;
pub(crate) use error::{display_reason, read_problem};
pub use field::{Field, TagGroup};
pub use format::{Format, Id3Version, Location, TagKind, Use};
pub(crate) use id3::{frame_len, to_frame_len};
pub(crate) use items::{Content as ItemContent, Packer};
pub use items::{Items, Tags};
pub use kept::{Kept, KeptChanges, KeptValue};
pub(crate) use kept::{only_kept, remark_on_edit};
pub(crate) use keys::{barred, release_key};
use matroska::Matroska;
pub(crate) use musicians::{musician, musician_text, musicians_in};
use native::Native;
use pictures::Picture;
use plan::Step;
pub(crate) use plan::pictures_refusal;
pub use plan::{Found, Plan, Stuck, plan, refusal, replaces};
pub(crate) use plan::{Others, mistakes, plan_with};
pub use preview::{LibraryValue, Preview, SaveChange, ValueChange};
pub(crate) use rating::{enter as enter_rating, stars};
pub use rating::{half_stars, of_half_stars};
pub use split::{Split, locate, split_of};
pub(crate) use text::{decibels, r128_gain};
pub use values::{InFile, Stored};
pub use video::Container;
pub(crate) use video::{is_unclear, is_video};

use lofty::{
    ape::{ApeFile, ApeTag},
    config::{ParseOptions, ParsingMode},
    file::{AudioFile, FileType},
    flac::FlacFile,
    id3::v2::Id3v2Tag,
    iff::{aiff::AiffFile, wav::WavFile},
    mp4::{Mp4Codec, Mp4File},
    mpeg::{Layer, MpegFile},
    ogg::{OggFlacFile, OggPictureStorage, OpusFile, SpeexFile, VorbisFile},
    picture::PictureType,
    probe::Probe,
    properties::FileProperties,
    wavpack::WavPackFile,
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    time::Duration,
};

use crate::{disc, player, stat::Stat, tr_mark};

/// The value of [`Field::Favorite`] for a favorite. Other songs have none.
pub const FAVORITE: &str = "1";

/// Separates several values where they are shown as one text.
pub const SEPARATOR: &str = "; ";

/// Ordered values per field. Missing keys mean absent on read and unchanged on write.
pub type Fields = BTreeMap<Field, Vec<String>>;

/// Metadata and properties from the same open file.
#[derive(Clone, Debug)]
pub struct Metadata {
    /// The format, as the content of the file shows it.
    pub format: Format,
    /// Duration, bitrate, sample rate and channel count where available.
    pub properties: FileProperties,
    /// The width and height of a video in pixels.
    pub resolution: Option<(u32, u32)>,
    /// How many bytes it has. For a disc, those are not only the ones of its index.
    pub size: u64,
    /// The file as it was then.
    pub version: Version,
    /// The values of the standard fields and of the custom tags in `custom`.
    pub fields: Fields,
    /// Every text item of the metadata, from which `fields` derive.
    pub tags: Tags,
    /// The definitions that `fields` derive with.
    pub custom: Custom,
    /// Its pictures, if a save could move some of them to another kind of metadata.
    pub(crate) pictures: Option<Vec<(Location, Picture)>>,
}

/// What tells whether a file is still the one that was read.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Version {
    /// Device and inode of the file, or on Windows the serial number of its volume and its number
    /// there.
    pub file_id: (u64, u64),
    /// File length in bytes, including metadata.
    pub size: u64,
    /// When it was last written, in seconds since the Unix epoch, and the nanoseconds.
    pub modified: (i64, i64),
}

impl Version {
    /// The version that is at `path` now.
    ///
    /// # Errors
    /// Returns an error if the file cannot be found or reached.
    pub fn at(path: &Path) -> io::Result<Self> {
        Stat::at(path).map(|stat| Self::of(&stat))
    }

    fn of(stat: &Stat) -> Self {
        Self {
            file_id: stat.id,
            size: stat.size,
            modified: stat.modified,
        }
    }

    /// Whether this and `other` were the same file, if both were at the same path.
    ///
    /// The number tells that also after a change. But Linux makes the numbers up for network shares
    /// that have none and for drives with FAT, so that a file can have another one at any time. Its
    /// size and time are still the same then.
    #[must_use]
    pub fn is_same_file(&self, other: &Self) -> bool {
        self.file_id == other.file_id || (self.size, self.modified) == (other.size, other.modified)
    }
}

impl Metadata {
    /// The metadata with the definitions that say what it means.
    #[must_use]
    pub fn in_file(&self) -> InFile<'_> {
        InFile {
            format: self.format,
            tags: &self.tags,
            custom: &self.custom,
        }
    }

    /// Find the values again with other definitions, without reading the file.
    pub fn set_custom(&mut self, custom: &Custom) {
        if self.custom != *custom {
            self.custom = custom.clone();
            self.fields = self.in_file().fields();
        }
    }
}

/// How long the sound of a file is, where the player goes by the size of the file instead or leaves
/// out the end. That is so in a DSD, Musepack or raw AAC file. Of the last one, this reads all.
///
/// `container` is `FFmpeg`'s name of it.
pub(crate) fn stated_length(path: &Path, container: &str) -> Option<Duration> {
    let file = File::open(path).ok()?;
    let properties = match container {
        "dsf" | "iff" => dsd::sound(&file)?,
        "aac" => aac::properties(file).ok()?,
        "mpc" | "mpc8" => {
            let mut reader = BufReader::new(file);
            let start = id3::front(&mut reader).ok()?;
            reader.seek(SeekFrom::Start(start)).ok()?;
            musepack::properties(reader, 0).ok()?
        }
        _ => return None,
    };
    Some(properties.duration()).filter(|length| !length.is_zero())
}

/// Where the sound of a file starts, if `FFmpeg` does not find it behind the tags at the start.
/// That is so in Musepack and TAK files.
pub(crate) fn hidden_start(path: &Path) -> Option<u64> {
    if !musepack::is_named(path)
        && !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tak"))
    {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let start = id3::front(&mut file).ok()?;
    (start > 0).then_some(start)
}

type Result<T> = std::result::Result<T, Error>;

/// Inspect the file without writing it. `custom` has the tags to show values of.
///
/// # Errors
/// Returns an error for I/O failures, unsupported containers or invalid files.
pub fn read(path: &Path, custom: &Custom) -> Result<Metadata> {
    let mut data = open(path, false)?.metadata(custom);
    if pictures::can_move(data.in_file()) {
        // Without them, a save leaves all pictures where they are.
        let opened = open(path, true).ok();
        let opened = opened.filter(|opened| Version::of(&opened.stat) == data.version);
        data.pictures = opened.map(|opened| opened.pictures());
    }
    Ok(data)
}

/// Inspect a sample for Edit Tag, including picture details when readable.
///
/// # Errors
/// Returns an error if the metadata cannot be read even with artwork skipped.
pub fn sample(path: &Path) -> Result<(Format, Tags)> {
    let opened = open(path, true).or_else(|_| open(path, false))?;
    Ok((opened.format, opened.tags()))
}

/// The picture shown in the Pictures column, in the same tag and key order as the index, with its
/// bytes.
///
/// # Errors
/// Returns an error if the metadata cannot be read with its pictures.
pub fn first_picture(path: &Path) -> Result<Option<(Picture, Vec<u8>)>> {
    let mut opened = open(path, true)?;
    opened.natives.sort_by_key(|tag| tag.kind().location());
    for tag in &opened.natives {
        if let Some(pic) = tag.first_picture() {
            return Ok(Some((tag.describe(0, &pic), pic.data().to_vec())));
        }
    }
    Ok(None)
}

/// The picture of a file as it is stored, such as a JPEG image: the front cover, or else the first
/// one. `None` if the file has none.
///
/// # Errors
/// Returns an error if the metadata cannot be read together with its pictures.
pub fn picture(path: &Path) -> Result<Option<Vec<u8>>> {
    if disc::is_image(path) || disc::index(path).is_some() {
        return Ok(None);
    }
    let opened = open(path, true)?;
    let mut pictures: Vec<_> = opened.natives.iter().flat_map(Native::pictures).collect();
    let front = pictures
        .iter()
        .position(|picture| picture.pic_type() == PictureType::CoverFront);
    let picture = (!pictures.is_empty()).then(|| pictures.swap_remove(front.unwrap_or(0)));
    Ok(picture.map(|picture| picture.data().to_vec()))
}

/// Look at each picture in a file, with the kind of metadata that it is in and its bytes. Only those of
/// this file are in memory.
///
/// # Errors
/// Returns an error if the metadata cannot be read together with its pictures.
pub fn each_picture(path: &Path, mut look: impl FnMut(Location, Picture, &[u8])) -> Result<()> {
    let mut opened = open(path, true)?;
    opened.natives.sort_by_key(|tag| tag.kind().location());
    for native in &opened.natives {
        let location = native.kind().location();
        if pictures::holds(location) {
            for (index, picture) in native.pictures().into_iter().enumerate() {
                look(location, native.describe(index, &picture), picture.data());
            }
        }
    }
    Ok(())
}

/// Whether the sound of a file is lossless, where its format alone does not tell. MP4, Matroska, Windows
/// Media and `WavPack` files can be either. `None` if the file does not say.
///
/// # Errors
/// Returns an error if the file cannot be read.
pub(crate) fn has_lossless_sound(path: &Path, format: Format) -> Result<Option<bool>> {
    if matches!(format, Format::Wma | Format::Video(Container::Asf)) {
        return asf::has_lossless_sound(path);
    }
    if let Format::MatroskaAudio | Format::Video(Container::Matroska | Container::WebM) = format {
        return Ok(matroska::has_lossless_sound(path)?);
    }
    let mut reader = BufReader::new(File::open(path)?);
    let options = options(format.file_type(), false).read_tags(false);
    Ok(match format {
        Format::M4a => {
            let codec = Mp4File::read_from(&mut reader, options)?
                .properties()
                .codec();
            codec.map(|codec| matches!(codec, Mp4Codec::ALAC | Mp4Codec::FLAC))
        }
        Format::WavPack => {
            let file = WavPackFile::read_from(&mut reader, options)?;
            Some(file.properties().is_lossless())
        }
        _ => None,
    })
}

/// The bits of each sample in a file whose [`Summary`] does not have them, as far as it says so.
///
/// # Errors
/// Returns an error if the file cannot be read.
pub(crate) fn other_bits(path: &Path, format: Format) -> Result<Option<u8>> {
    Ok(match format {
        Format::MatroskaAudio => matroska::bits(path)?,
        _ => None,
    })
}

/// What a library keeps of a file.
pub(crate) struct Summary {
    pub(crate) format: Format,
    pub(crate) properties: FileProperties,
    pub(crate) resolution: Option<(u32, u32)>,
    pub(crate) size: u64,
    pub(crate) tags: Tags,
}

/// Read only what a library keeps of a file.
pub(crate) fn summary(path: &Path) -> Result<Summary> {
    let opened = open(path, false)?;
    Ok(Summary {
        format: opened.format,
        size: opened.size,
        tags: opened.tags(),
        properties: opened.properties,
        resolution: opened.resolution,
    })
}

struct Opened {
    format: Format,
    properties: FileProperties,
    resolution: Option<(u32, u32)>,
    stat: Stat,
    /// How many bytes it has. For a disc, those are not only the ones of its index.
    size: u64,
    natives: Vec<Native>,
    chapters: mp4::chapters::Chapters,
}

impl Opened {
    fn tags(&self) -> Tags {
        self.tags_with(binary::picture)
    }

    fn tags_with(&self, describe: fn(&lofty::picture::Picture) -> String) -> Tags {
        let natives = self.natives.iter();
        let mut tags: Tags = natives
            .map(|tag| (tag.kind(), tag.items_with(describe)))
            .collect();
        tags.attached = self.natives.iter().find_map(|tag| match tag {
            Native::Matroska(tag) => Some(std::sync::Arc::new(*tag.attached.clone())),
            _ => None,
        });
        tags.mp4_layout_blocks_chapters = self.chapters.blocked;
        tags.chapters = self.chapters.list.clone().or_else(|| {
            self.natives.iter().find_map(|tag| match tag {
                Native::Id3(tag) => id3::chapters::read(tag).map(Into::into),
                _ => None,
            })
        });
        tags
    }

    fn metadata(&self, custom: &Custom) -> Metadata {
        let mut metadata = Metadata {
            format: self.format,
            properties: self.properties.clone(),
            resolution: self.resolution,
            size: self.size,
            version: Version::of(&self.stat),
            fields: Fields::new(),
            tags: self.tags_with(binary::name),
            custom: custom.clone(),
            pictures: None,
        };
        metadata.fields = metadata.in_file().fields();
        metadata
    }

    /// The same with the pictures, if a save could move some. This has to be opened with them.
    fn with_pictures(&self, custom: &Custom) -> Metadata {
        let mut metadata = self.metadata(custom);
        if pictures::can_move(metadata.in_file()) {
            metadata.pictures = Some(self.pictures());
        }
        metadata
    }

    /// The pictures with the kind of metadata that has each.
    fn pictures(&self) -> Vec<(Location, Picture)> {
        let natives = self.natives.iter();
        let natives = natives.map(|tag| (tag.kind().location(), tag));
        let natives = natives.filter(|(location, _)| pictures::holds(*location));
        let pictures = natives.flat_map(|(location, tag)| {
            let own = tag.listed().into_iter();
            own.map(move |picture| (location, picture))
        });
        pictures.collect()
    }

    /// The pictures in one kind of metadata.
    fn pictures_in(&self, location: Location) -> Vec<Picture> {
        let mut natives = self.natives.iter();
        let native = natives.find(|tag| tag.kind().location() == location);
        native.map_or_else(Vec::new, Native::listed)
    }

    /// Give the pictures that come from another kind of metadata their bytes, as that can be gone
    /// before they are written. So can the same picture that their new metadata already had.
    fn fill(&self, steps: &mut [Step]) {
        for list in steps.iter_mut().filter_map(|step| step.pictures.as_mut()) {
            for picture in &mut list.after {
                if picture.is_new() || list.before.contains(picture) {
                    continue;
                }
                let digest = picture.digest();
                let mut all = self.natives.iter().flat_map(Native::pictures);
                if let Some(stored) = all.find(|stored| Picture::of(stored).digest() == digest) {
                    picture.fill(stored.data());
                }
            }
        }
    }

    /// Do what a plan says in the file that this was read from or in a copy of it.
    fn save(self, path: &Path, steps: &[Step]) -> Result<()> {
        let format = self.format.file_type();
        let mut steps = steps.to_vec();
        self.fill(&mut steps);
        let mut natives = self.natives;
        for step in &steps {
            let location = step.kind.location();
            let mut found = natives.iter();
            let found = found.position(|tag| tag.kind().location() == location);
            let native = found.map(|found| natives.swap_remove(found));
            let native = native.unwrap_or_else(|| Native::empty(step.kind));
            match &step.edits {
                Some(edits) => native.save(path, format, step, edits)?,
                None => native.remove(path, format, step.pictures.as_ref())?,
            }
        }
        Ok(())
    }
}

/// Save edits directly in the file, as if no library had it. The app saves through [`save::Change`]
/// instead, which changes a copy and checks it first. An empty list clears a field.
///
/// # Errors
/// Fails for values that the file cannot hold, parsing errors and write failures. An I/O failure
/// can leave a partial write.
pub fn write(path: &Path, edits: &Fields, custom: &Custom) -> Result<()> {
    let opened = open(path, true)?;
    let plan = plan(&opened.with_pictures(custom), edits, None)?;
    opened.save(path, &plan.steps)
}

/// How to read a file of this format.
fn options(format: FileType, read_art: bool) -> ParseOptions {
    // Show what is readable in an imperfect tag of MPEG, AAC, TTA or DSD files. A save keeps the
    // other frames, and Strict would also reject a blank year in a secondary ID3v1 tag.
    let mode = if matches!(
        format,
        FileType::Mpeg | aac::AAC | tta::TTA | dsd::DSF | dsd::DSDIFF
    ) {
        ParsingMode::Relaxed
    } else {
        ParsingMode::Strict
    };
    // Keep TYER and gnre upgrades, but never normalize Vorbis number strings.
    ParseOptions::new()
        .read_cover_art(read_art)
        .parsing_mode(mode)
        .implicit_conversions(!matches!(
            format,
            FileType::Flac
                | FileType::OggFlac
                | FileType::Vorbis
                | FileType::Opus
                | FileType::Speex
        ))
}

/// Find the format of a file by its content and go back to its start. Only the old versions of
/// Musepack also need its name.
fn probe(reader: &mut BufReader<File>, path: &Path) -> Result<Format> {
    match reader.fill_buf()?.get(..4) {
        Some(b"RF64") => return Ok(Format::Rf64),
        Some(b"BW64") => return Ok(Format::Bw64),
        _ => {}
    }
    let sound = id3::front(reader)?;
    reader.seek(SeekFrom::Start(sound))?;
    let has_aac = aac::has_frames(reader.fill_buf()?);
    let mut start = [0; 4];
    let short = reader.read_exact(&mut start).is_err();
    reader.rewind()?;
    if &start == b"tBaK" {
        return Ok(Format::Tak);
    }
    if &start == b"TTA1" {
        return Ok(Format::Tta);
    }
    if musepack::starts(start) {
        return Ok(Format::Musepack);
    }
    if !short && musepack::is_old(path, start) {
        return Err(Error::UnsupportedFormat(tr_mark!(
            "Musepack from before version 7 is not supported"
        )));
    }
    let format = Probe::new(&mut *reader).guess_file_type()?.file_type();
    reader.rewind()?;
    // The probe can take another Ogg codec for MPEG audio when later bytes look like a frame.
    if !matches!(
        format,
        Some(FileType::OggFlac | FileType::Vorbis | FileType::Opus | FileType::Speex)
    ) && &start == b"OggS"
        && reader.fill_buf()?.len() >= 36
    {
        return Err(Error::UnsupportedFormat(tr_mark!(
            "This kind of Ogg file is not supported"
        )));
    }
    let format = match format {
        // Behind the part of a frame that a recording starts with, whose bytes can look like MPEG.
        Some(FileType::Mpeg) if has_aac => Format::Aac,
        Some(FileType::Mpeg) if !id3::is_audio([start[0], start[1]]) && aac::is_aac(reader)? => {
            Format::Aac
        }
        Some(format) => Format::of(format).ok_or(Error::UnsupportedFormat(tr_mark!(
            "This audio format is not supported"
        )))?,
        None if id3::precedes_audio(reader)? => Format::Mp3,
        None if aac::is_aac(reader)? => Format::Aac,
        None => return Err(Error::Unreadable(lofty::error::UnknownFormatError.into())),
    };
    reader.rewind()?;
    Ok(format)
}

/// The CRC-32 used by Matroska and True Audio.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
            sum >> 1 ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
        })
    })
}

/// The average bitrate in kbit/s of a file with so many bytes.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "it is rounded, and never less than zero"
)]
fn bitrate(size: u64, length: Duration) -> u32 {
    (size as f64 * 8.0 / 1000.0 / length.as_secs_f64()).round() as u32
}

/// The properties of a song in many fragments. The start of the file does not say how long all of
/// them are together, but the player finds it out.
fn fragmented(path: &Path, size: u64, known: &FileProperties) -> Result<FileProperties> {
    let song = player::probe(&std::path::absolute(path)?);
    let length = song.ok().and_then(|song| song.length).unwrap_or_default();
    Ok(FileProperties::new(
        length,
        (!length.is_zero()).then(|| bitrate(size, length)),
        None,
        known.sample_rate(),
        known.bit_depth(),
        known.channels(),
        known.channel_mask(),
    ))
}

/// The properties of a song whose frames have only half of the sound that comes out of them, as
/// they mostly do for radio stations (HE-AAC). The player knows how much that is.
fn decoded(path: &Path, known: &FileProperties) -> Result<FileProperties> {
    let song = player::probe(&std::path::absolute(path)?).unwrap_or_default();
    Ok(FileProperties::new(
        known.duration(),
        known.overall_bitrate(),
        known.audio_bitrate(),
        song.rate.or(known.sample_rate()),
        known.bit_depth(),
        song.channels.or(known.channels()),
        known.channel_mask(),
    ))
}

/// Open a video or a song whose properties come from the player.
fn open_video(path: &Path, mut format: Format, read_art: bool) -> Result<Opened> {
    let stat = Stat::at(path)?;
    let absolute = std::path::absolute(path)?;
    let windows = if format == Format::Video(Container::Asf) {
        let (kind, tag) = asf::read(path, read_art)?;
        format = kind;
        tag.map(Native::Asf)
    } else {
        None
    };
    let video = player::probe(&absolute).map_err(Error::NotPlayable)?;
    let length = video.length.unwrap_or_default();
    // A disc has more than the video whose length this is.
    let disc = matches!(format, Format::Video(container) if container.is_disc());
    let rate = (!length.is_zero() && !disc).then(|| bitrate(stat.size, length));
    let matroska =
        |kind| Matroska::read(path, kind, read_art).map(|tags| tags.map(Native::Matroska));
    let natives = match format {
        Format::Video(Container::Mp4 | Container::QuickTime) => {
            let mut reader = BufReader::new(File::open(path)?);
            let options = options(FileType::Mp4, read_art).read_properties(false);
            self::natives(&mut reader, &mut format, options)?.1
        }
        Format::Video(Container::Avi) => {
            let list = avi::read(&File::open(path)?, options(avi::AVI, read_art))?;
            list.map(Native::Riff).into_iter().collect()
        }
        Format::Wma | Format::Video(Container::Asf) => windows.into_iter().collect(),
        Format::MatroskaAudio => matroska(TagKind::MatroskaAudio)?.into_iter().collect(),
        Format::Video(Container::Matroska | Container::WebM) => {
            matroska(TagKind::MatroskaVideo)?.into_iter().collect()
        }
        _ => Vec::new(),
    };
    Ok(Opened {
        format,
        properties: FileProperties::new(length, rate, None, video.rate, None, video.channels, None),
        resolution: video.resolution,
        chapters: mp4::chapters::Chapters::default(),
        size: disc::size(path, stat.size),
        stat,
        natives,
    })
}

/// A song of a CD, which has this in place of a tag. A drive takes more than a second to get to the
/// start of a song, and much longer while it plays another one, so nothing of the sound is read.
fn song_of_cd(stat: Stat, tag: Id3v2Tag) -> Opened {
    Opened {
        format: Format::Cd,
        properties: cd::properties(stat.size),
        resolution: None,
        size: stat.size,
        stat,
        chapters: mp4::chapters::Chapters::default(),
        natives: vec![Native::Id3(tag)],
    }
}

fn open_dsd(file: &File, stat: Stat, format: Format, read_art: bool) -> Result<Opened> {
    let options = options(format.file_type(), read_art);
    let mut natives = Vec::new();
    let properties = if format == Format::Dsf {
        let header = dsd::Dsf::read(file)?;
        // Without a place for one, the file has no tag, but it can still be played.
        let tag = header.tag(stat.size).ok();
        let tag = tag
            .map(|start| dsd::id3(file, start, options))
            .transpose()?;
        natives.extend(tag.flatten().map(Native::Id3));
        header.properties()
    } else {
        let outline = dsd::Dsdiff::read(file)?;
        // Those of several songs say nothing about the whole file.
        let mut tag: Option<Id3v2Tag> = None;
        for chunk in outline.id3().unwrap_or_default() {
            let Some(next) = dsd::id3(file, chunk.content().start, options)? else {
                continue;
            };
            match &mut tag {
                Some(tag) => tag.fill_in(next),
                None => tag = Some(next),
            }
        }
        natives.extend(tag.map(Native::Id3));
        natives.extend(dsd::Text::read(file, &outline)?.map(Native::Dsdiff));
        outline.sound(file)?
    };
    Ok(Opened {
        format,
        properties,
        resolution: None,
        size: stat.size,
        stat,
        natives,
        chapters: mp4::chapters::Chapters::default(),
    })
}

fn open(path: &Path, read_art: bool) -> Result<Opened> {
    if let Some(song) = cd::song(path) {
        let (stat, tag) = song?;
        return Ok(song_of_cd(stat, tag));
    }
    let inspected = video::inspect(path)?;
    if let Some(format) = inspected.format {
        return open_video(path, format, read_art);
    }
    let (file, movie) = match inspected.audio {
        Some((file, movie)) => (file, Some(movie)),
        None => (File::open(path)?, None),
    };
    let stat = Stat::of(&file)?;
    let mut reader = BufReader::new(file);
    if let Some(format) = dsd::format(reader.fill_buf()?) {
        return open_dsd(reader.get_ref(), stat, format, read_art);
    }
    let mut format = probe(&mut reader, path)?;
    let options = options(format.file_type(), read_art);
    let (mut properties, mut natives) = natives(&mut reader, &mut format, options)?;
    if format == Format::M4a && properties.duration().is_zero() {
        properties = fragmented(path, stat.size, &properties)?;
    }
    if format == Format::Aac {
        properties = decoded(path, &properties)?;
    }
    // Programs add the older tags at the end of most files. WAV, AIFF and MP4 files have a size that
    // leaves no place for them.
    if !matches!(
        format,
        Format::Wav | Format::Rf64 | Format::Bw64 | Format::Aiff | Format::M4a
    ) && let Some(legacy) = id3v1::Tag::read(&mut reader)?
    {
        natives.extend(lyrics3::read(&mut reader)?.map(Native::Lyrics3));
        natives.push(Native::Id3v1(legacy));
    }
    let chapters = if format == Format::M4a {
        mp4::chapters::read(reader.get_ref(), movie)?
    } else {
        mp4::chapters::Chapters::default()
    };
    Ok(Opened {
        format,
        properties,
        resolution: None,
        size: stat.size,
        stat,
        natives,
        chapters,
    })
}

/// The Vorbis comment writer of a plain FLAC file replaces its separate picture blocks too.
fn flac(mut file: FlacFile) -> Result<(FileProperties, Vec<Native>)> {
    let mut comments = file.remove_vorbis_comments();
    if !file.skipped_pictures().is_empty() {
        comments
            .get_or_insert_default()
            .skipped_pictures
            .extend_from_slice(file.skipped_pictures());
    }
    for (picture, info) in file.pictures() {
        let comments = comments.get_or_insert_default();
        comments
            .insert_picture(picture.clone(), Some(*info))
            .map_err(|e| Error::Unreadable(e.into()))?;
    }
    let id3 = file.remove_id3v2().map(Native::Id3);
    let comments = comments.map(Native::Vorbis);
    let natives = id3.into_iter().chain(comments).collect();
    Ok(((*file.properties()).into(), natives))
}

/// Read the metadata that Lofty knows in files of this format, and which layer MPEG audio has.
fn natives(
    reader: &mut BufReader<File>,
    format: &mut Format,
    options: ParseOptions,
) -> Result<(FileProperties, Vec<Native>)> {
    Ok(match format {
        Format::Mp3 | Format::Mp2 => {
            let mut file = MpegFile::read_from(reader, options)?;
            if matches!(file.properties().layer(), Layer::Layer2) {
                *format = Format::Mp2;
            }
            let id3 = file.remove_id3v2().map(Native::Id3);
            let ape = file.remove_ape().map(Native::Ape);
            let natives = id3.into_iter().chain(ape).collect();
            ((*file.properties()).into(), natives)
        }
        Format::Flac => flac(FlacFile::read_from(reader, options)?)?,
        Format::OggFlac => {
            let file = OggFlacFile::read_from(reader, options)?;
            let comments = Native::Vorbis(file.vorbis_comments().clone());
            (file.properties().clone(), vec![comments])
        }
        Format::OggVorbis => {
            let file = VorbisFile::read_from(reader, options)?;
            let comments = Native::Vorbis(file.vorbis_comments().clone());
            ((*file.properties()).into(), vec![comments])
        }
        Format::Opus => {
            let file = OpusFile::read_from(reader, options)?;
            let comments = Native::Vorbis(file.vorbis_comments().clone());
            ((*file.properties()).into(), vec![comments])
        }
        Format::Speex => {
            let file = SpeexFile::read_from(reader, options)?;
            let comments = Native::Vorbis(file.vorbis_comments().clone());
            ((*file.properties()).into(), vec![comments])
        }
        Format::M4a | Format::Video(_) => {
            let mut file = Mp4File::read_from(reader, options)?;
            let items = file.remove_ilst().map(Native::Mp4);
            let natives = items.into_iter().collect();
            (file.properties().clone().into(), natives)
        }
        Format::WavPack => {
            let mut file = WavPackFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let ape = file.remove_ape().map(Native::Ape);
            let natives = id3.into_iter().chain(ape).collect();
            ((*file.properties()).into(), natives)
        }
        Format::MonkeysAudio => {
            let mut file = ApeFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let ape = file.remove_ape().map(Native::Ape);
            let natives = id3.into_iter().chain(ape).collect();
            (file.properties().clone().into(), natives)
        }
        Format::Aac | Format::Musepack | Format::Tak | Format::Tta => {
            let (id3, start) = id3::read_front(reader, options)?;
            let (ape, end) = ApeTag::read_at_end(reader, options)?;
            reader.seek(SeekFrom::Start(start))?;
            let size = end.saturating_sub(start);
            let sound = reader.take(size);
            let properties = match format {
                Format::Aac => aac::properties(sound)?,
                Format::Tak => tak::properties(sound, size)?,
                Format::Tta => tta::properties(sound, size)?,
                _ => musepack::properties(sound, size)?,
            };
            let id3 = id3.map(Native::Id3);
            let natives = id3.into_iter().chain(ape.map(Native::Ape)).collect();
            (properties, natives)
        }
        Format::Rf64 | Format::Bw64 => rf64::read(reader.get_ref(), options)?,
        Format::Wav | Format::Cd => {
            let mut file = WavFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let riff = file.remove_riff_info().map(Native::Riff);
            let natives = id3.into_iter().chain(riff).collect();
            ((*file.properties()).into(), natives)
        }
        Format::Aiff => {
            let mut file = AiffFile::read_from(reader, options)?;
            let id3 = file.remove_id3v2().map(Native::Id3);
            let text = file.remove_text_chunks().map(Native::Aiff);
            let natives = id3.into_iter().chain(text).collect();
            (file.properties().clone().into(), natives)
        }
        Format::Wma | Format::MatroskaAudio | Format::Dsf | Format::Dsdiff => {
            unreachable!("Lofty knows none of these")
        }
    })
}

#[cfg(test)]
mod tests;
