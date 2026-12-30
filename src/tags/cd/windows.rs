//! The songs that a drive tells about.

use std::{
    io,
    path::{Component, Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use windows::{
    Win32::{Storage::FileSystem::GetDriveTypeW, System::WindowsProgramming::DRIVE_CDROM},
    core::HSTRING,
};

use super::Texts;
use crate::{
    cd::{self, Contents, Drive},
    stat::Stat,
};

/// The texts of the CD that was looked at last. Some drives take long to find them, and a CD has many
/// songs. They are looked up again once the songs are [listed](unlisted) again, as the drive can fail
/// to find them.
static LAST: Mutex<Option<(Contents, cd::Texts)>> = Mutex::new(None);

fn last() -> MutexGuard<'static, Option<(Contents, cd::Texts)>> {
    LAST.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a folder is the top one of a drive for discs, such as `D:\`.
pub(crate) fn is_disc_drive(folder: &Path) -> bool {
    let mut parts = folder.components();
    let is_top = matches!(parts.next(), Some(Component::Prefix(_)))
        && matches!(parts.next(), Some(Component::RootDir))
        && parts.next().is_none();
    is_top && {
        #[expect(unsafe_code, reason = "the standard library has no call for this")]
        // SAFETY: The call only reads the text, which ends with a zero.
        let kind = unsafe { GetDriveTypeW(&HSTRING::from(folder)) };
        kind == DRIVE_CDROM
    }
}

pub(super) fn is_cd(folder: &Path) -> bool {
    !unlisted(folder).is_empty()
}

/// A CD can have other files as well.
pub(super) fn is_song(file: &Path) -> bool {
    let extension = file.extension();
    extension.is_some_and(|extension| extension.eq_ignore_ascii_case("cda"))
        && file.parent().is_some_and(is_disc_drive)
}

/// Windows only shows the songs of a disc without files, as files of 44 bytes that say where the song
/// is. This gives them the same names on every disc.
pub(super) fn unlisted(folder: &Path) -> Vec<PathBuf> {
    if !is_disc_drive(folder) {
        return Vec::new();
    }
    last().take();
    let contents = Drive::open(folder).and_then(|drive| drive.contents());
    let contents = contents.ok();
    let songs = contents.iter().flat_map(Contents::songs);
    let names = songs.map(|song| format!("Track{:02}.cda", song.number).into());
    names.collect()
}

pub(super) fn look_up(song: &Path, number: u8) -> io::Result<(Stat, Texts)> {
    let folder = song.parent().ok_or(io::ErrorKind::NotFound)?;
    let drive = Drive::open(folder)?;
    let contents = drive.contents()?;
    let track = contents.songs().find(|track| track.number == number);
    let track = track.ok_or(io::ErrorKind::NotFound)?;
    // Windows only has files for the songs of some CDs, and those say nothing of the sound.
    let stat = Stat {
        id: (0, number.into()),
        size: track.size(),
        modified: (0, 0),
        changed: (0, 0),
        links: 1,
    };
    let mut last = last();
    if last.as_ref().is_none_or(|(known, _)| *known != contents) {
        *last = Some((contents, drive.texts().unwrap_or_default()));
    }
    let (_, texts) = last.as_ref().expect("it was just looked up");
    let texts = Texts {
        title: texts.titles.get(&number).cloned(),
        artist: texts.artists.get(&number).cloned(),
        album: texts.titles.get(&0).cloned(),
        album_artist: texts.artists.get(&0).cloned(),
    };
    Ok((stat, texts))
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    #[test]
    fn only_a_drive_for_discs_can_have_a_cd() {
        let top = PathBuf::from(format!(r"{}\", env::var("SystemDrive").unwrap()));
        assert!(!is_cd(&top));
        for folder in [top, env::temp_dir(), r"\\nas\share".into(), "Music".into()] {
            assert!(!is_song(&folder.join("Track01.cda")), "{folder:?}");
        }
    }
}
