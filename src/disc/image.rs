//! The images of discs, as far as it takes to tell what is on them.
//!
//! DVDs have the file system of CDs, ISO 9660, beside a newer one, UDF. Blu-ray discs mostly have
//! only the latter, which the player reads.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

use super::{BLU_RAY, DVD, Disc, NO_TEXT};
use crate::{player, tags::Container};

pub(super) const SECTOR: u64 = 2048;

/// Where the list of file systems starts, and how long it is at most.
const SYSTEMS: u64 = 16;
const MOST_SYSTEMS: usize = 16;

/// More than a folder on a disc has, so that a damaged image cannot take all memory.
const MOST: u64 = 1 << 20;

/// A part of an image, in bytes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Extent {
    pub start: u64,
    pub length: u64,
}

pub(super) struct Item {
    pub name: String,
    pub extent: Extent,
    folder: bool,
}

/// An image with the file system of CDs.
pub(super) struct Image {
    pub file: File,
    top: Extent,
}

/// The number that starts here.
fn number(bytes: &[u8], at: usize) -> Option<u64> {
    let bytes = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes).into())
}

pub(super) fn sectors(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes.chunks(usize::try_from(SECTOR).expect("it is small"))
}

pub(super) fn read(file: &mut File, extent: Extent) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(extent.start))?;
    file.take(extent.length).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The item of a folder that these bytes start with, and the bytes after it. A damaged one has none.
fn item(bytes: &[u8]) -> Option<(Item, &[u8])> {
    let (bytes, rest) = bytes.split_at_checked(usize::from(*bytes.first()?))?;
    let length = usize::from(*bytes.get(32)?);
    let name = String::from_utf8_lossy(bytes.get(33..33 + length)?);
    let item = Item {
        // A version follows, which is always the first.
        name: name.split(';').next().unwrap_or_default().to_owned(),
        extent: Extent {
            start: number(bytes, 2)? * SECTOR,
            length: number(bytes, 10)?,
        },
        folder: bytes.get(25)? & 2 != 0,
    };
    Some((item, rest))
}

impl Image {
    pub fn open(path: &Path) -> io::Result<Option<Self>> {
        let mut file = File::open(path)?;
        let (top, _) = systems(&mut file)?;
        Ok(top.map(|top| Self { file, top }))
    }

    /// The items of a folder at the top, or none if there is no such folder.
    pub fn items(&mut self, folder: &str) -> io::Result<Vec<Item>> {
        let mut top = self.list(self.top)?.into_iter();
        let found = top.find(|item| item.folder && item.name.eq_ignore_ascii_case(folder));
        found.map_or(Ok(Vec::new()), |folder| self.list(folder.extent))
    }

    fn list(&mut self, folder: Extent) -> io::Result<Vec<Item>> {
        let length = folder.length.min(MOST);
        let bytes = read(&mut self.file, Extent { length, ..folder })?;
        let mut items = Vec::new();
        // No item goes from one sector into the next.
        for mut sector in sectors(&bytes) {
            while let Some((found, rest)) = item(sector) {
                items.push(found);
                sector = rest;
            }
        }
        Ok(items)
    }
}

/// The folder at the top of the file system of CDs, if the image has that, and whether it has the
/// newer one.
fn systems(file: &mut File) -> io::Result<(Option<Extent>, bool)> {
    let bytes = read(
        file,
        Extent {
            start: SYSTEMS * SECTOR,
            length: MOST_SYSTEMS as u64 * SECTOR,
        },
    )?;
    let mut top = None;
    let mut newer = false;
    for system in sectors(&bytes) {
        if system.starts_with(b"\x01CD001") {
            top = system.get(156..).and_then(item).map(|(top, _)| top.extent);
        }
        newer |= system.get(1..5) == Some(b"NSR0");
    }
    Ok((top, newer))
}

/// Whether the image has ISO 9660 alone. The scanner can read that, but the DVD player needs UDF.
pub(super) fn iso_only(path: &Path) -> bool {
    let found = File::open(path).and_then(|mut file| systems(&mut file));
    matches!(found, Ok((Some(_), false)))
}

/// The kind of disc that an image has.
pub(super) fn kind(path: &Path) -> io::Result<Option<Container>> {
    let (top, newer) = systems(&mut File::open(path)?)?;
    if let Some(top) = top {
        let file = File::open(path)?;
        let mut image = Image { file, top };
        for (kind, (folder, index)) in [(Container::Dvd, DVD), (Container::BluRay, BLU_RAY)] {
            // Extensions can have only three letters in this file system.
            let names = [index, &index[..index.len() - 1]];
            let is_index = |item: &Item| {
                let mut names = names.into_iter();
                names.any(|name| name.eq_ignore_ascii_case(&item.name))
            };
            if image.items(folder)?.iter().any(is_index) {
                return Ok(Some(kind));
            }
        }
    }
    if !newer {
        return Ok(None);
    }
    let place = std::path::absolute(path)?;
    if place.to_str().is_none() {
        return Err(io::Error::new(io::ErrorKind::InvalidFilename, NO_TEXT));
    }
    let mut kinds = [Container::BluRay, Container::Dvd].into_iter();
    Ok(kinds.find(|kind| {
        let disc = Disc {
            kind: *kind,
            place: place.clone(),
        };
        player::opens(&disc)
    }))
}
