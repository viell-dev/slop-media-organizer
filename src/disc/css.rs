//! The copy protection of DVDs, which is called CSS. Players only read it with a library that the app
//! cannot come with. Without it, what is protected is noise.

#[cfg_attr(windows, path = "css/windows.rs")]
#[cfg_attr(not(windows), path = "css/unix.rs")]
mod system;

use std::{
    cmp::Reverse,
    fs::{self, File},
    io,
};

use super::{
    DVD, Disc,
    image::{Extent, Image, SECTOR, read, sectors},
};

/// How many title sets are looked at, the largest first, and how much of each at its start and in its
/// middle. That takes a drive about a second.
const SETS: usize = 3;
const SAMPLE: u64 = 128 * SECTOR;

/// Whether the player can read protected discs.
pub(super) fn is_there() -> bool {
    system::has_library()
}

/// Whether a DVD looks protected. A drive reads nothing at all then until it is asked as the library
/// does it.
pub(super) fn is_needed(disc: &Disc) -> bool {
    let sets = if disc.place.is_dir() {
        in_folder(disc)
    } else {
        in_image(disc)
    };
    let mut sets = sets.unwrap_or_default();
    sets.sort_by_key(|(_, set)| Reverse(set.length));
    sets.into_iter().take(SETS).any(|(mut file, set)| {
        let middle = set.length / 2 / SECTOR * SECTOR;
        [0, middle].into_iter().any(|start| {
            let length = SAMPLE.min(set.length - start);
            let start = set.start + start;
            match read(&mut file, Extent { start, length }) {
                Ok(bytes) => sectors(&bytes).any(is_scrambled),
                Err(error) => error.kind() != io::ErrorKind::PermissionDenied,
            }
        })
    })
}

/// Whether a name is that of the first file with the video of a title set.
fn starts_set(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("VTS_") && name.ends_with("_1.VOB")
}

fn in_folder(disc: &Disc) -> io::Result<Vec<(File, Extent)>> {
    let mut sets = Vec::new();
    for inner in fs::read_dir(&disc.place)?.flatten() {
        // The files can also be in the folder itself.
        let files = if super::is(Some(&inner.file_name()), DVD.0) {
            fs::read_dir(inner.path())?.flatten().collect()
        } else {
            vec![inner]
        };
        for file in files {
            if starts_set(&file.file_name().to_string_lossy()) {
                let length = file.metadata()?.len();
                let whole = Extent { start: 0, length };
                sets.push((File::open(file.path())?, whole));
            }
        }
    }
    Ok(sets)
}

fn in_image(disc: &Disc) -> io::Result<Vec<(File, Extent)>> {
    let Some(mut image) = Image::open(&disc.place)? else {
        return Ok(Vec::new());
    };
    let items = image.items(DVD.0)?.into_iter();
    let sets = items.filter(|item| starts_set(&item.name));
    sets.map(|set| Ok((image.file.try_clone()?, set.extent)))
        .collect()
}

/// Whether a sector has a packet of sound or video that says that it is scrambled.
fn is_scrambled(sector: &[u8]) -> bool {
    let packet = sector
        .get(14..21)
        .filter(|_| sector.starts_with(b"\0\0\x01\xba"));
    packet.is_some_and(|packet| {
        packet.starts_with(b"\0\0\x01")
            && matches!(packet[3], 0xbd | 0xc0..=0xef)
            && packet[6] & 0x30 != 0
    })
}
