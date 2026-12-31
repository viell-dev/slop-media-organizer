//! The songs that the desktop program gvfs shows as files, whose texts it tells beside these.

use std::{
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use gtk::{gio, prelude::*};

use super::Texts;
use crate::stat::Stat;

/// Where gvfs has the title and the artist, of the CD at its folder and of a song at its file.
const TITLE: &str = "xattr::org.gnome.audio.title";
const ARTIST: &str = "xattr::org.gnome.audio.artist";

/// The folders of CDs are such as `/run/user/1000/gvfs/cdda:host=sr0`. Discs with files have other
/// ones.
pub(super) fn is_cd(folder: &Path) -> bool {
    fn name(path: &Path) -> &[u8] {
        path.file_name().unwrap_or_default().as_bytes()
    }
    // Without a runtime folder, it is in `.gvfs` in the home folder.
    let is_around = |folder| matches!(name(folder), b"gvfs" | b".gvfs");
    name(folder).starts_with(b"cdda:host=") && folder.parent().is_some_and(is_around)
}

/// There are no other files in the folder of a CD.
pub(super) fn is_song(file: &Path) -> bool {
    file.parent().is_some_and(is_cd)
}

pub(super) fn unlisted(_: &Path) -> Vec<PathBuf> {
    Vec::new()
}

pub(super) fn look_up(song: &Path, _: u8) -> io::Result<(Stat, Texts)> {
    let about = |path| {
        let wanted = format!("{TITLE},{ARTIST}");
        let flags = gio::FileQueryInfoFlags::NONE;
        let info = gio::File::for_path(path).query_info(&wanted, flags, gio::Cancellable::NONE);
        info.unwrap_or_default()
    };
    let folder = song.parent().ok_or(io::ErrorKind::NotFound)?;
    Ok((Stat::at(song)?, texts(&about(folder), &about(song))))
}

/// The texts for a song, given what is known of the CD and of the song.
fn texts(cd: &gio::FileInfo, own: &gio::FileInfo) -> Texts {
    let text = |info: &gio::FileInfo, key| {
        let text = info.attribute_string(key).map(String::from);
        // Some discs have a space where a name is missing.
        let text = text.map(|text| text.trim().to_owned());
        text.filter(|text| !text.is_empty())
    };
    Texts {
        title: text(own, TITLE),
        artist: text(own, ARTIST),
        album: text(cd, TITLE),
        album_artist: text(cd, ARTIST),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tags::{Custom, Error, Field, Fields, Format, read, refusal, write};

    #[test]
    fn the_texts_are_those_of_the_cd_and_of_the_song() {
        let info = |title: &str, artist: &str| {
            let info = gio::FileInfo::new();
            info.set_attribute_string(TITLE, title);
            info.set_attribute_string(ARTIST, artist);
            info
        };
        let cd = info("Paper Lanterns", "Ada Fern");
        let found = texts(&cd, &info("Slow Tide", "Ada Fern & Nora Vale"));
        assert_eq!(found.title.as_deref(), Some("Slow Tide"));
        assert_eq!(found.artist.as_deref(), Some("Ada Fern & Nora Vale"));
        assert_eq!(found.album.as_deref(), Some("Paper Lanterns"));
        assert_eq!(found.album_artist.as_deref(), Some("Ada Fern"));
        let none = texts(&info("", " "), &gio::FileInfo::new());
        assert!(none.title.is_none() && none.album.is_none());
        assert!(none.artist.is_none() && none.album_artist.is_none());
    }

    #[test]
    fn a_song_of_a_cd_can_only_be_read() {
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
        assert_eq!(refusal(&data, Field::Title, &edits, false), Some(reason));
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
            let folder = Path::new(folder);
            assert_eq!(is_cd(folder), expected, "{folder:?}");
            assert_eq!(is_song(&folder.join("Track 1.wav")), expected);
        }
    }
}
