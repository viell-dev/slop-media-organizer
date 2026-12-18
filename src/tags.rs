//! Read audio properties and edit one native tag per file without a display.
//!
//! MPEG, WAV and AIFF prefer an existing `ID3v2` tag. Otherwise MPEG uses
//! an existing APE tag or seeds a new `ID3v2.4` tag from any `ID3v1` data.
//! Edits to `ID3v2.3` and `ID3v2.4` tags in MPEG files keep all other frames as stored.
//! Existing `ID3v2.2` tags are written as `ID3v2.4`. WAV and AIFF use native text.
//! Other containers use their native tag. Secondary tags are never merged.

mod error;
pub mod save;
pub use error::Error;
mod id3;
mod native;
use native::Native;
pub use native::TagKind;

use lofty::{
    ape::ApeFile,
    config::{ParseOptions, ParsingMode},
    file::{AudioFile, FileType},
    flac::FlacFile,
    iff::{aiff::AiffFile, wav::WavFile},
    mp4::Mp4File,
    mpeg::MpegFile,
    ogg::{OggPictureStorage, OpusFile, VorbisFile},
    probe::Probe,
    properties::FileProperties,
    wavpack::WavPackFile,
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{BufReader, Seek},
    os::unix::fs::MetadataExt,
    path::Path,
};

/// An editable metadata field.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Field {
    /// Track title.
    Title,
    /// Track performers.
    Artist,
    /// Release title.
    Album,
    /// Release performers.
    AlbumArtist,
    /// Position on the disc.
    TrackNumber,
    /// Tracks on the disc.
    TrackTotal,
    /// Disc position in the release.
    DiscNumber,
    /// Discs in the release.
    DiscTotal,
    /// Release date, retaining the supplied precision.
    Date,
    /// Musical genre.
    Genre,
    /// Composers.
    Composer,
    /// General comment.
    Comment,
    /// Sort key for the title.
    TitleSort,
    /// Sort key for the track artist.
    ArtistSort,
    /// Sort key for the album.
    AlbumSort,
    /// Sort key for the album artist.
    AlbumArtistSort,
    /// Sort key for the composer.
    ComposerSort,
}

impl Field {
    /// Every field recognized by the tag editor.
    pub const ALL: [Self; 17] = [
        Self::Title,
        Self::Artist,
        Self::Album,
        Self::AlbumArtist,
        Self::TrackNumber,
        Self::TrackTotal,
        Self::DiscNumber,
        Self::DiscTotal,
        Self::Date,
        Self::Genre,
        Self::Composer,
        Self::Comment,
        Self::TitleSort,
        Self::ArtistSort,
        Self::AlbumSort,
        Self::AlbumArtistSort,
        Self::ComposerSort,
    ];

    /// The stable key used in column settings and the library index.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Album => "album",
            Self::AlbumArtist => "album-artist",
            Self::TrackNumber => "track-number",
            Self::TrackTotal => "track-total",
            Self::DiscNumber => "disc-number",
            Self::DiscTotal => "disc-total",
            Self::Date => "date",
            Self::Genre => "genre",
            Self::Composer => "composer",
            Self::Comment => "comment",
            Self::TitleSort => "title-sort",
            Self::ArtistSort => "artist-sort",
            Self::AlbumSort => "album-sort",
            Self::AlbumArtistSort => "album-artist-sort",
            Self::ComposerSort => "composer-sort",
        }
    }

    /// The field with this stable key, if recognized.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.key() == key)
    }
}

/// Ordered values per field. Missing keys mean absent on read and unchanged on write.
pub type Fields = BTreeMap<Field, Vec<String>>;

/// Metadata and properties from the same open file.
#[derive(Debug)]
pub struct Metadata {
    /// Audio container identified by probing the stream.
    pub format: FileType,
    /// Duration, bitrate, sample rate and channel count where available.
    pub properties: FileProperties,
    /// Device and inode of the file that supplied the displayed tag.
    pub file_id: (u64, u64),
    /// File length in bytes, including metadata.
    pub size: u64,
    /// Values from the selected tag.
    pub fields: Fields,
    /// Selected native tag, including the version before any edit.
    pub tag: TagKind,
}

impl Metadata {
    /// Whether the selected tag can store this field. Individual values, read-only
    /// flags and conflicts with existing frames are checked at write time.
    #[must_use]
    pub fn supports(&self, field: Field) -> bool {
        // Sort frames postdate ID3v2.3 but are common in its tags. Lofty, which writes
        // the tags in other containers, would drop them.
        self.tag.supports(field) || (self.format == FileType::Mpeg && self.tag == TagKind::Id3v23)
    }
}

type Result<T> = std::result::Result<T, Error>;

/// Inspect the file without writing it.
///
/// # Errors
/// Returns an error for I/O failures, unsupported containers or invalid files.
pub fn read(path: &Path) -> Result<Metadata> {
    Ok(open(path, false)?.metadata())
}

struct Opened {
    format: FileType,
    properties: FileProperties,
    stat: std::fs::Metadata,
    tag: Native,
}

impl Opened {
    fn metadata(&self) -> Metadata {
        Metadata {
            format: self.format,
            properties: self.properties.clone(),
            size: self.stat.len(),
            file_id: (self.stat.dev(), self.stat.ino()),
            fields: self.tag.fields(),
            tag: self.tag.kind(),
        }
    }

    /// Write the edits to the file this was read from or to a copy of it.
    fn save(mut self, path: &Path, changes: &Fields) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        self.tag.apply(changes)?;
        if self.format == FileType::Mpeg
            && let Some(edits) = self.tag.id3_edits(changes)
            && id3::save(path, &edits)?
        {
            return Ok(());
        }
        self.tag.save(path)
    }
}

/// Replace only the supplied fields. Use an empty list to delete a field.
/// Only ID3 validates date syntax (YYYY, YYYY-MM or YYYY-MM-DD).
/// Other tags store dates as text. `ID3v2.3` requires a year or full date.
/// Combined text pairs require a number when setting a total.
///
/// # Errors
/// Fails for unsupported fields or values, parsing errors and write failures.
/// Writes directly to the given path. An I/O failure can leave a partial write.
pub fn write(path: &Path, changes: &Fields) -> Result<()> {
    open(path, true)?.save(path, changes)
}

fn open(path: &Path, read_art: bool) -> Result<Opened> {
    let file = File::open(path)?;
    let stat = file.metadata()?;
    let mut reader = BufReader::new(file);
    let format = match Probe::new(&mut reader).guess_file_type()?.file_type() {
        Some(format) => format,
        None if id3::precedes_audio(&mut reader)? => FileType::Mpeg,
        None => return Err(Error::Unreadable(lofty::error::UnknownFormatError.into())),
    };
    reader.rewind()?;
    // Show what is readable in an imperfect MPEG tag. Saving keeps the other frames, and
    // Strict would also reject a blank year in a secondary ID3v1 tag.
    let mode = if format == FileType::Mpeg {
        ParsingMode::Relaxed
    } else {
        ParsingMode::Strict
    };
    // Keep TYER and gnre upgrades, but never normalize Vorbis number strings.
    let options = ParseOptions::new()
        .read_cover_art(read_art)
        .parsing_mode(mode)
        .implicit_conversions(!matches!(
            format,
            FileType::Flac | FileType::Vorbis | FileType::Opus
        ));
    let (properties, tag) = match format {
        FileType::Mpeg => {
            let mut file = MpegFile::read_from(&mut reader, options)?;
            let tag = match (file.remove_id3v2(), file.remove_ape()) {
                (Some(tag), _) => Native::Id3(tag),
                (_, Some(tag)) => Native::Ape(tag),
                _ => native::from_legacy(file.remove_id3v1()),
            };
            ((*file.properties()).into(), tag)
        }
        FileType::Flac => {
            let mut file = FlacFile::read_from(&mut reader, options)?;
            let mut tag = file.remove_vorbis_comments().unwrap_or_default();
            // The comments writer replaces FLAC picture blocks too.
            for (picture, info) in file.pictures() {
                tag.insert_picture(picture.clone(), Some(*info))
                    .map_err(|e| Error::Unreadable(e.into()))?;
            }
            ((*file.properties()).into(), Native::Vorbis(tag))
        }
        FileType::Vorbis => {
            let file = VorbisFile::read_from(&mut reader, options)?;
            (
                (*file.properties()).into(),
                Native::Vorbis(file.vorbis_comments().clone()),
            )
        }
        FileType::Opus => {
            let file = OpusFile::read_from(&mut reader, options)?;
            (
                (*file.properties()).into(),
                Native::Vorbis(file.vorbis_comments().clone()),
            )
        }
        FileType::Mp4 => {
            let mut file = Mp4File::read_from(&mut reader, options)?;
            (
                file.properties().clone().into(),
                Native::Mp4(file.remove_ilst().unwrap_or_default()),
            )
        }
        FileType::WavPack => {
            let mut file = WavPackFile::read_from(&mut reader, options)?;
            (
                (*file.properties()).into(),
                Native::Ape(file.remove_ape().unwrap_or_default()),
            )
        }
        FileType::Ape => {
            let mut file = ApeFile::read_from(&mut reader, options)?;
            (
                file.properties().clone().into(),
                Native::Ape(file.remove_ape().unwrap_or_default()),
            )
        }
        FileType::Wav => {
            let mut file = WavFile::read_from(&mut reader, options)?;
            let tag = file.remove_id3v2().map_or_else(
                || Native::Riff(file.remove_riff_info().unwrap_or_default()),
                Native::Id3,
            );
            ((*file.properties()).into(), tag)
        }
        FileType::Aiff => {
            let mut file = AiffFile::read_from(&mut reader, options)?;
            let tag = file.remove_id3v2().map_or_else(
                || Native::Aiff(file.remove_text_chunks().unwrap_or_default()),
                Native::Id3,
            );
            (file.properties().clone().into(), tag)
        }
        _ => return Err(Error::UnsupportedFormat(format)),
    };
    Ok(Opened {
        format,
        properties,
        stat,
        tag,
    })
}

#[cfg(test)]
mod tests;
