//! What a music CD says about its songs. A CD has no files. The desktop program gvfs has a folder for it
//! with each song as a `.wav` file, and tells the texts on the CD beside these.

use std::{path::Path, time::Duration};

use gtk::{gio, prelude::*};
use lofty::{
    TextEncoding,
    id3::v2::{Frame, FrameId, Id3v2Tag, TextInformationFrame},
    properties::FileProperties,
    tag::Accessor,
};

/// Where gvfs has the title and the artist, of the CD at its folder and of a song at its file.
const TITLE: &str = "xattr::org.gnome.audio.title";
const ARTIST: &str = "xattr::org.gnome.audio.artist";

/// Whether a folder is what gvfs shows of a CD, such as `/run/user/1000/gvfs/cdda:host=sr0`. The CD
/// that is in the drive next has the same folder.
#[must_use]
pub fn is_cd(folder: &Path) -> bool {
    fn name(path: &Path) -> &[u8] {
        path.file_name().unwrap_or_default().as_encoded_bytes()
    }
    // Without a runtime folder, it is in `.gvfs` in the home folder.
    let is_place = |folder| matches!(name(folder), b"gvfs" | b".gvfs");
    name(folder).starts_with(b"cdda:host=") && folder.parent().is_some_and(is_place)
}

/// The number of a song on a CD, given its file in the folder that [stands for the CD](is_cd).
#[must_use]
pub fn number_on_cd(song: &Path) -> Option<u8> {
    let name = song.file_stem()?.to_str()?;
    name.rsplit(' ').next()?.parse().ok()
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

/// What a song of a CD has in place of a tag, or `None` for any other file.
pub(super) fn tag(song: &Path) -> Option<Id3v2Tag> {
    let folder = song.parent().filter(|folder| is_cd(folder))?;
    let about = |path| {
        let wanted = format!("{TITLE},{ARTIST}");
        let flags = gio::FileQueryInfoFlags::NONE;
        let info = gio::File::for_path(path).query_info(&wanted, flags, gio::Cancellable::NONE);
        info.unwrap_or_default()
    };
    Some(texts(song, &about(folder), &about(song)))
}

/// The tag for a song, given what is known of the CD and of the song. Most CDs have no texts.
fn texts(song: &Path, cd: &gio::FileInfo, own: &gio::FileInfo) -> Id3v2Tag {
    let text = |info: &gio::FileInfo, key| {
        let text = info.attribute_string(key).map(String::from);
        text.filter(|text| !text.is_empty())
    };
    let mut tag = Id3v2Tag::new();
    if let Some(title) = text(own, TITLE) {
        tag.set_title(title);
    }
    if let Some(artist) = text(own, ARTIST) {
        tag.set_artist(artist);
    }
    if let Some(album) = text(cd, TITLE) {
        tag.set_album(album);
    }
    if let Some(artist) = text(cd, ARTIST) {
        let id = FrameId::Valid("TPE2".into());
        let frame = TextInformationFrame::new(id, TextEncoding::UTF8, artist);
        tag.insert(Frame::Text(frame));
    }
    if let Some(number) = number_on_cd(song) {
        tag.set_track(number.into());
    }
    tag
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::native::Native;

    #[test]
    fn the_texts_of_a_cd_are_the_tag_of_its_songs() {
        let info = |title: &str, artist: &str| {
            let info = gio::FileInfo::new();
            info.set_attribute_string(TITLE, title);
            info.set_attribute_string(ARTIST, artist);
            info
        };
        let song = Path::new("/run/user/1000/gvfs/cdda:host=sr0/Track 12.wav");
        let values = |tag| -> Vec<String> {
            let items = Native::Id3(tag).items();
            let items = items
                .iter()
                .map(|(key, values)| format!("{key} {}", values.concat()));
            items.collect()
        };
        let cd = info("Paper Lanterns", "Ada Fern");
        let expected = [
            "TALB Paper Lanterns",
            "TIT2 Slow Tide",
            "TPE1 Ada Fern & Nora Vale",
            "TPE2 Ada Fern",
            "TRCK 12",
        ];
        let own = info("Slow Tide", "Ada Fern & Nora Vale");
        assert_eq!(values(texts(song, &cd, &own)), expected);
        // Without texts, the place on the CD is still known.
        let none = texts(song, &info("", ""), &gio::FileInfo::new());
        assert_eq!(values(none), ["TRCK 12"]);
    }

    /// Windows has no such names, and shows a CD in another way.
    #[cfg(unix)]
    #[test]
    fn a_song_of_a_cd_can_only_be_read() {
        use crate::tags::{Custom, Error, Field, Fields, Format, read, refusal, write};

        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("gvfs/cdda:host=sr0");
        let song = folder.join("Track 3.wav");
        std::fs::create_dir_all(&folder).unwrap();
        // The sound is not read, as a drive takes long for that.
        let before = vec![0; 44 + 2 * 176_400];
        std::fs::write(&song, &before).unwrap();
        let custom = Custom::default();
        let data = read(&song, &custom).unwrap();
        assert_eq!((data.format, data.format.label()), (Format::Cd, "CD"));
        assert_eq!(data.fields[&Field::TrackNumber], ["3"]);
        let properties = &data.properties;
        assert_eq!(properties.duration().as_secs(), 2);
        assert_eq!(properties.audio_bitrate(), Some(1411));
        assert_eq!(properties.sample_rate(), Some(44_100));
        assert_eq!(properties.channels(), Some(2));
        let edits = Fields::from([(Field::Title, vec!["Slow Tide".to_owned()])]);
        let reason = "Nothing can be saved on a CD";
        assert_eq!(refusal(&data, &edits, false), Some(reason));
        assert!(matches!(
            write(&song, &edits, &custom),
            Err(Error::InvalidValue { .. })
        ));
        assert_eq!(std::fs::read(&song).unwrap(), before);
    }

    #[test]
    fn only_a_cd_that_gvfs_shows_is_one() {
        for (folder, expected) in [
            ("/run/user/1000/gvfs/cdda:host=sr0", true),
            ("/home/user/.gvfs/cdda:host=sr0", true),
            ("/run/user/1000/gvfs/smb-share:server=nas", false),
            // A copy of its folder.
            ("/music/cdda:host=sr0", false),
            ("cdda:host=sr0", false),
            ("/", false),
        ] {
            assert_eq!(is_cd(Path::new(folder)), expected, "{folder}");
        }
    }
}
