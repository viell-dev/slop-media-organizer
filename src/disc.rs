//! DVDs and Blu-ray discs, as folders and as images.
//!
//! A folder with a disc in it goes by the file that says what the disc has, its index. So a disc is
//! one file for the library as well, which finds it again, and has it in playlists, like any other.

mod aacs;
mod css;
mod image;

use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

#[cfg(windows)]
use crate::tags;
use crate::{tags::Container, tr_mark};
pub(crate) use aacs::cause;

/// The folders in which discs have their videos, and the index in each.
const DVD: (&str, &str) = ("VIDEO_TS", "VIDEO_TS.IFO");
const BLU_RAY: (&str, &str) = ("BDMV", "index.bdmv");

/// The other folders that a disc can have beside that one.
const BESIDE: [(&str, Container); 5] = [
    ("AUDIO_TS", Container::Dvd),
    ("JACKET_P", Container::Dvd),
    ("CERTIFICATE", Container::BluRay),
    ("AACS", Container::BluRay),
    ("BDSVM", Container::BluRay),
];

/// The libraries for discs do not take other paths.
const NO_TEXT: &str = tr_mark!(
    // Translators: A reason why a disc image cannot be opened.
    "its path is not valid text"
);

/// A disc that can be opened.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Disc {
    /// [`Container::Dvd`] or [`Container::BluRay`].
    pub kind: Container,
    /// The image, or the folder that has the folder with the videos.
    pub place: PathBuf,
}

impl Disc {
    /// The disc that a file is or is the index of, or `None` for any other file.
    pub(crate) fn at(path: &Path) -> io::Result<Option<Self>> {
        let place = folder(path).unwrap_or(path);
        let disc = |kind| Self {
            kind,
            place: place.to_owned(),
        };
        Ok(kind(path)?.map(disc))
    }

    /// The path of the place for the library that reads the disc.
    pub(crate) fn device(&self) -> Cow<'_, Path> {
        #[cfg(windows)]
        if self.kind == Container::Dvd && self.place.parent().is_none() {
            // libdvdread does not find the folder `E:\`, as it looks for `E:`. It then takes the path
            // for an image, which works for a drive with libdvdcss, and only that way it asks the
            // drive for the keys. Without libdvdcss, this is a name for the folder that it does find.
            let has_keys = tags::is_disc_drive(&self.place) && css::is_there();
            if !has_keys {
                return self.place.join(".").into();
            }
        }
        self.place.as_path().into()
    }

    /// Why the disc cannot be played here, as far as that is known beforehand. The player shows the end
    /// of a long message and not its middle, so what is missing comes last in all of these.
    pub(crate) fn obstacle(&self) -> Option<&'static str> {
        let scrambled = self.kind == Container::Dvd && !css::is_there() && css::is_needed(self);
        scrambled.then_some(tr_mark!(
            // Translators: In “The file cannot be played: {reason}”. “It” is the DVD.
            "it seems to be copy-protected, which needs the library libdvdcss"
        ))
    }

    /// Why the player could not open it, with the [`cause`] if that is known.
    pub(crate) fn failure(&self, cause: Option<&'static str>) -> &'static str {
        let inside = |path: &str| self.place.join(path);
        // The libraries for discs only look for these names. That for DVDs takes any for the files.
        let blu_ray = self.kind == Container::BluRay;
        let known = if blu_ray {
            inside("BDMV/index.bdmv").is_file()
        } else {
            let known = inside("VIDEO_TS").is_dir() || inside("video_ts").is_dir();
            let flat = matches!(file_in(&self.place, DVD.1), Ok(Some(_)));
            known || flat
        };
        if self.place.to_str().is_none() {
            tr_mark!(
                // Translators: A reason in “The file cannot be played: {reason}”.
                "the disc could not be opened, as its path is not valid text"
            )
        } else if self.place.is_dir() && !known {
            if blu_ray {
                tr_mark!(
                    // Translators: A reason why a Blu-ray disc cannot be played. Keep BDMV and index.bdmv.
                    "the disc could not be opened. It needs the names BDMV and index.bdmv, with \
                     the same capital letters"
                )
            } else {
                tr_mark!(
                    // Translators: A reason why a DVD cannot be played. Keep VIDEO_TS.
                    "the disc could not be opened. It needs the name VIDEO_TS, with the same \
                     capital letters"
                )
            }
        } else if let Some(cause) = cause {
            aacs::narrowed(cause, &self.place)
        } else if blu_ray {
            tr_mark!(
                // Translators: A reason why a Blu-ray disc cannot be played.
                "the disc could not be opened. If it is copy-protected, it needs the library \
                 libaacs and a key"
            )
        } else if is_image(&self.place) && image::iso_only(&self.place) {
            tr_mark!(
                // Translators: A reason why a DVD cannot be played. Keep VIDEO_TS.
                "this DVD image has no UDF file system. Unpack it and open the VIDEO_TS folder"
            )
        } else {
            tr_mark!(
                // Translators: A reason in “The file cannot be played: {reason}”.
                "the disc could not be opened"
            )
        }
    }
}

fn is(name: Option<&OsStr>, known: &str) -> bool {
    name.is_some_and(|name| name.eq_ignore_ascii_case(known))
}

/// The kind of disc that a file is the index of. A Blu-ray disc has a copy of it in another folder,
/// which does not count.
pub(crate) fn index(path: &Path) -> Option<Container> {
    let folder = path.parent().and_then(Path::file_name);
    if is(path.file_name(), DVD.1) {
        Some(Container::Dvd)
    } else if is(path.file_name(), BLU_RAY.1) && is(folder, BLU_RAY.0) {
        Some(Container::BluRay)
    } else {
        None
    }
}

/// The name of the index in a folder of this name, if it has one. The recordings of some cameras are
/// in a folder like that of a Blu-ray disc, but without the index.
pub(crate) fn index_in(folder: &Path) -> Option<OsString> {
    find_index(folder).ok()?
}

fn find_index(folder: &Path) -> io::Result<Option<OsString>> {
    let mut known = [DVD, BLU_RAY].into_iter();
    let inner = known.find(|(name, _)| is(folder.file_name(), name));
    inner.map_or(Ok(None), |(_, index)| file_in(folder, index))
}

/// The name of a file in a folder, given in any case.
fn file_in(folder: &Path, name: &str) -> io::Result<Option<OsString>> {
    for file in fs::read_dir(folder)? {
        let file = file?;
        if is(Some(&file.file_name()), name) && fs::metadata(file.path())?.is_file() {
            return Ok(Some(file.file_name()));
        }
    }
    Ok(None)
}

/// Whether a file is named like one of those that a DVD consists of.
pub(crate) fn is_of_dvd(path: &Path) -> bool {
    let stem = path.file_stem().map(OsStr::to_string_lossy);
    let numbers = |stem: &str| {
        let numbers = stem.get(4..).unwrap_or_default().split('_');
        let numbers: Vec<_> = numbers.map(str::len).collect();
        stem[..4].eq_ignore_ascii_case("VTS_") && numbers == [2, 1]
    };
    let mut kinds = ["VOB", "IFO", "BUP"].into_iter();
    kinds.any(|kind| is(path.extension(), kind))
        && stem.is_some_and(|stem| {
            stem.eq_ignore_ascii_case(DVD.0) || stem.is_char_boundary(4) && numbers(&stem)
        })
}

/// Whether a file has a part of the videos of a DVD whose index is beside it.
pub(crate) fn is_part(path: &Path) -> bool {
    is(path.extension(), "VOB") && is_of_dvd(path)
}

/// The folder of the disc that a file or folder is a part of, if it is one of a disc in a folder.
pub(crate) fn around(path: &Path) -> Option<&Path> {
    path.ancestors().find_map(directly_around)
}

/// The same for what is directly in the folder of the disc. If the folders cannot be read, a name like
/// that of a part has to do, as a disc does not work without one.
pub(crate) fn directly_around(path: &Path) -> Option<&Path> {
    let folder = path.parent()?;
    let is_part = is_part_in(folder, path).unwrap_or_else(|error| {
        !matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
    });
    is_part.then_some(folder)
}

fn is_part_in(folder: &Path, path: &Path) -> io::Result<bool> {
    if beside(path).is_some() {
        for other in fs::read_dir(folder)? {
            if find_index(&other?.path())?.is_some() {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    let index = if is_of_dvd(path) {
        file_in(folder, DVD.1)?
    } else {
        find_index(path)?
    };
    Ok(index.is_some())
}

/// The folder that a disc goes by, if the file is its index. That is the one with the folder that the
/// index is in, or that of the index itself if someone left the folder of a DVD out.
#[must_use]
pub fn folder(path: &Path) -> Option<&Path> {
    index(path)?;
    let folder = path.parent()?;
    if is_inner(folder) {
        folder.parent()
    } else {
        Some(folder)
    }
}

/// Whether a folder is named like the one that a disc has its videos in.
fn is_inner(folder: &Path) -> bool {
    let mut known = [DVD, BLU_RAY].into_iter();
    known.any(|(name, _)| is(folder.file_name(), name))
}

/// The kind of disc that has a folder of this name beside the one with its videos.
fn beside(folder: &Path) -> Option<Container> {
    let mut known = BESIDE.into_iter();
    known.find_map(|(name, kind)| is(folder.file_name(), name).then_some(kind))
}

/// The folder that a disc [goes by](folder), given its index, with the files and folders in there
/// that the disc consists of, and whether these are all that it has.
pub(crate) fn parts(index: &Path) -> io::Result<(PathBuf, Vec<PathBuf>, bool)> {
    let place = folder(index).ok_or(ErrorKind::NotFound)?;
    let kind = self::index(index);
    let inner = index.parent().filter(|inner| *inner != place);
    let mut parts = Vec::new();
    let mut whole = true;
    for file in fs::read_dir(place)? {
        let path = file?.path();
        let own = match inner {
            Some(inner) => path == inner || kind.is_some() && beside(&path) == kind,
            None => is_of_dvd(&path),
        };
        if own {
            parts.push(path);
        } else {
            whole = false;
        }
    }
    Ok((place.to_owned(), parts, whole))
}

/// What a file goes by where it has no title: its name, or that of the folder of a disc.
#[must_use]
pub fn name(path: &Path) -> &OsStr {
    let folder = folder(path).and_then(Path::file_name);
    folder.or(path.file_name()).unwrap_or_default()
}

/// Whether a file is named like the image of a disc. It can still be one of anything else, such as
/// the installer of a program.
pub(crate) fn is_image(path: &Path) -> bool {
    is(path.extension(), "iso")
}

/// The kind of disc that a file is or is the index of.
pub(crate) fn kind(path: &Path) -> io::Result<Option<Container>> {
    if is_image(path) {
        image::kind(path)
    } else {
        Ok(index(path))
    }
}

/// How many bytes a disc has, given the size of its index or image.
pub(crate) fn size(path: &Path, own: u64) -> u64 {
    let Some(folder) = path.parent().filter(|_| index(path).is_some()) else {
        return own;
    };
    let whole = is_inner(folder);
    let mut size = 0;
    let mut pending = vec![folder.to_owned()];
    while let Some(folder) = pending.pop() {
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            match file.metadata() {
                Ok(stat) if stat.is_dir() && whole => pending.push(file.path()),
                // Without a folder of its own, there can be anything beside the files of a DVD.
                Ok(stat) if stat.is_file() && (whole || is_of_dvd(&file.path())) => {
                    size += stat.len();
                }
                _ => {}
            }
        }
    }
    size.max(own)
}

#[cfg(test)]
pub(crate) mod tests;
