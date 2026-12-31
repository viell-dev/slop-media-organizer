//! What a music CD says about its songs. A CD has no files with tags, but some have texts beside the
//! songs.

#[cfg_attr(windows, path = "cd/windows.rs")]
#[cfg_attr(not(windows), path = "cd/unix.rs")]
mod system;

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use lofty::{
    TextEncoding,
    id3::v2::{Frame, FrameId, Id3v2Tag, TextInformationFrame},
    properties::FileProperties,
    tag::Accessor,
};

use crate::stat::Stat;
#[cfg(windows)]
pub(crate) use system::is_disc_drive;

/// The texts for a song. Most CDs have none.
#[derive(Default)]
struct Texts {
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    album_artist: Option<String>,
}

/// Whether a folder is a music CD, which is asked of its drive on Windows. The CD that is in the drive
/// next has the same folder.
#[must_use]
pub fn is_cd(folder: &Path) -> bool {
    system::is_cd(folder)
}

/// Whether a folder can be a [CD](is_cd), without asking the drive. On Windows, that is so for every
/// drive for discs.
#[must_use]
pub fn may_be_cd(folder: &Path) -> bool {
    #[cfg(windows)]
    return is_disc_drive(folder);
    #[cfg(not(windows))]
    is_cd(folder)
}

/// Whether a file is a song of a [CD](is_cd). Its path says so, and no drive is asked.
#[must_use]
pub fn is_on_cd(file: &Path) -> bool {
    system::is_song(file)
}

/// The number of a [song on a CD](is_on_cd), which its name ends with, such as `Track 1.wav` or
/// `Track01.cda`.
#[must_use]
pub fn number_on_cd(song: &Path) -> Option<u8> {
    let name = song.file_stem()?.to_str()?;
    let number = name.trim_start_matches(|character: char| !character.is_ascii_digit());
    number.parse().ok()
}

/// The names of the songs of the CD in a folder, if that is one and the system does not list them all
/// there.
pub(crate) fn unlisted_on_cd(folder: &Path) -> Vec<PathBuf> {
    system::unlisted(folder)
}

/// How a song of this size sounds, which is the same on every CD.
pub(super) fn properties(size: u64) -> FileProperties {
    const RATE: u32 = 44_100;
    const BITS: u8 = 16;
    const CHANNELS: u8 = 2;
    let bits = RATE * u32::from(BITS) * u32::from(CHANNELS);
    // The header in front of the sound is not even a thousandth of a second long.
    let length = Duration::from_millis(size * 8 * 1000 / u64::from(bits));
    FileProperties::new(
        length,
        None,
        Some(bits / 1000),
        Some(RATE),
        Some(BITS),
        Some(CHANNELS),
        None,
    )
}

/// What a song of a CD has in place of a tag, with its size as a WAV file, or `None` for any other
/// file.
pub(super) fn song(path: &Path) -> Option<io::Result<(Stat, Id3v2Tag)>> {
    let number = number_on_cd(path).filter(|_| is_on_cd(path))?;
    let found = system::look_up(path, number);
    Some(found.map(|(stat, texts)| (stat, tag(number, texts))))
}

fn tag(number: u8, texts: Texts) -> Id3v2Tag {
    let mut tag = Id3v2Tag::new();
    if let Some(title) = texts.title {
        tag.set_title(title);
    }
    if let Some(artist) = texts.artist {
        tag.set_artist(artist);
    }
    if let Some(album) = texts.album {
        tag.set_album(album);
    }
    if let Some(artist) = texts.album_artist {
        let id = FrameId::Valid("TPE2".into());
        let frame = TextInformationFrame::new(id, TextEncoding::UTF8, artist);
        tag.insert(Frame::Text(frame));
    }
    tag.set_track(number.into());
    tag
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::native::Native;

    #[test]
    fn the_name_of_a_song_ends_with_its_number() {
        for (name, expected) in [
            ("Track 1.wav", Some(1)),
            ("Track 12.wav", Some(12)),
            ("Track01.cda", Some(1)),
            ("TRACK12.CDA", Some(12)),
            ("Track.cda", None),
            ("Track 1a.wav", None),
            ("Track 300.wav", None),
        ] {
            assert_eq!(number_on_cd(Path::new(name)), expected, "{name}");
        }
    }

    #[test]
    fn the_texts_of_a_cd_are_the_tag_of_its_songs() {
        let values = |texts| -> Vec<String> {
            let items = Native::Id3(tag(12, texts)).items();
            let items = items
                .iter()
                .map(|(key, values)| format!("{key} {}", values.concat()));
            items.collect()
        };
        let text = |text: &str| Some(text.to_owned());
        let all = Texts {
            title: text("Slow Tide"),
            artist: text("Ada Fern & Nora Vale"),
            album: text("Paper Lanterns"),
            album_artist: text("Ada Fern"),
        };
        let expected = [
            "TALB Paper Lanterns",
            "TIT2 Slow Tide",
            "TPE1 Ada Fern & Nora Vale",
            "TPE2 Ada Fern",
            "TRCK 12",
        ];
        assert_eq!(values(all), expected);
        // Without texts, the place on the CD is still known.
        assert_eq!(values(Texts::default()), ["TRCK 12"]);
    }
}
