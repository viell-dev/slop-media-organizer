//! Read audio properties and edit one native tag per file without a display.
//!
//! MPEG, WAV and AIFF prefer an existing `ID3v2` tag. Otherwise MPEG uses
//! an existing APE tag or creates `ID3v2`. WAV and AIFF use native text.
//! Other containers use their native tag. Secondary tags are never merged.

mod native;
use native::Native;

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
use std::{collections::BTreeMap, fs::File, io::BufReader, path::Path};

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

/// Ordered values per field. Missing keys mean absent on read and unchanged on write.
pub type Fields = BTreeMap<Field, Vec<String>>;

/// Metadata and properties from the same open file.
#[derive(Debug)]
pub struct Metadata {
    /// Audio container identified by probing the stream.
    pub format: FileType,
    /// Duration, bitrate, sample rate and channel count where available.
    pub properties: FileProperties,
    /// File length in bytes, including metadata.
    pub size: u64,
    /// Values from the selected tag.
    pub fields: Fields,
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Inspect the file without writing it.
///
/// # Errors
/// Returns an error for I/O failures, unsupported containers or invalid files.
pub fn read(path: &Path) -> Result<Metadata> {
    let (format, properties, size, tag) = open(path)?;
    Ok(Metadata {
        format,
        properties,
        size,
        fields: tag.fields(),
    })
}

/// Replace only the supplied fields. Use an empty list to delete a field.
/// Dates use YYYY, YYYY-MM or YYYY-MM-DD. `ID3v2.3` requires a year or full date.
/// Combined text pairs require a number when setting a total.
///
/// # Errors
/// Fails for unsupported fields or values, parsing errors and write failures.
/// Writes directly to the given path. An I/O failure can leave a partial write.
pub fn write(path: &Path, changes: &Fields) -> Result<()> {
    let (_, _, _, mut tag) = open(path)?;
    if changes.is_empty() {
        return Ok(());
    }
    tag.apply(changes)?;
    tag.save(path)
}

fn open(path: &Path) -> Result<(FileType, FileProperties, u64, Native)> {
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut reader = BufReader::new(file);
    let format = Probe::new(&mut reader)
        .guess_file_type()?
        .file_type()
        .ok_or("Unknown audio format")?;
    let options = ParseOptions::new().parsing_mode(ParsingMode::Strict);
    let (properties, tag) = match format {
        FileType::Mpeg => {
            // Strict mode rejects a blank year even in a secondary ID3v1 tag.
            let mut file = MpegFile::read_from(&mut reader, ParseOptions::new())?;
            let tag = match (file.remove_id3v2(), file.remove_ape()) {
                (Some(tag), _) => Native::Id3(tag),
                (_, Some(tag)) => Native::Ape(tag),
                _ => Native::Id3(lofty::id3::v2::Id3v2Tag::new()),
            };
            ((*file.properties()).into(), tag)
        }
        FileType::Flac => {
            let mut file = FlacFile::read_from(&mut reader, options)?;
            let mut tag = file.remove_vorbis_comments().unwrap_or_default();
            // The comments writer replaces FLAC picture blocks too.
            for (picture, info) in file.pictures() {
                tag.insert_picture(picture.clone(), Some(*info))?;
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
        _ => return Err(format!("Unsupported audio format {format:?}").into()),
    };
    Ok((format, properties, size, tag))
}

#[cfg(test)]
mod tests;
