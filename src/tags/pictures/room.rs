//! How large a picture is once it is unpacked, by what it says at its start. A small file can have a
//! picture that takes more memory than there is.

use super::Encoding;

/// The most pixels that a picture can have. The scan of an LP cover with 600 dots per inch has half as
/// many. Unpacked, they take 400 to 800 MB.
const MOST: u64 = 100_000_000;

/// Whether a picture can be unpacked, as the libraries for that have no limit. Pictures in the formats
/// `WebP`, which has a limit of its own, and those that the app does not know can always be tried.
#[must_use]
pub fn has_room(bytes: &[u8]) -> bool {
    let is_unknown = matches!(Encoding::of(bytes), Encoding::WebP | Encoding::Unknown);
    let mut size = size(bytes).into_iter();
    is_unknown || size.any(|[width, height]| u64::from(width) * u64::from(height) <= MOST)
}

/// The width and the height, if the picture is not damaged.
fn size(bytes: &[u8]) -> Option<[u32; 2]> {
    match Encoding::of(bytes) {
        Encoding::Jpeg => jpeg(bytes),
        Encoding::Png => sides([16, 20].map(|at| number(bytes, at, 4, false))),
        Encoding::Gif => sides([6, 8].map(|at| number(bytes, at, 2, true))),
        Encoding::Bmp => bmp(bytes),
        Encoding::Tiff => tiff(bytes),
        Encoding::WebP | Encoding::Unknown => None,
    }
}

fn sides([width, height]: [Option<u32>; 2]) -> Option<[u32; 2]> {
    Some([width?, height?])
}

/// The number that is at this place in so many bytes, which can start with the smallest one.
fn number(bytes: &[u8], at: usize, length: usize, little: bool) -> Option<u32> {
    let mut number = [0; 4];
    let bytes = bytes.get(at..)?.get(..length)?;
    number[..length].copy_from_slice(bytes);
    if little {
        Some(u32::from_le_bytes(number))
    } else {
        number.rotate_right(4 - length);
        Some(u32::from_be_bytes(number))
    }
}

/// The part of a JPEG picture that starts a frame has its size.
fn jpeg(mut rest: &[u8]) -> Option<[u32; 2]> {
    loop {
        // Like the library, pass over anything that is between two parts.
        let mut pairs = rest.array_windows();
        let next = pairs.position(|[mark, kind]| *mark == 0xff && !matches!(kind, 0 | 0xff))?;
        let kind = rest[next + 1];
        rest = &rest[next + 2..];
        match kind {
            // These are for tables.
            0xc4 | 0xc8 | 0xcc => {}
            0xc0..=0xcf => return sides([5, 3].map(|at| number(rest, at, 2, false))),
            // These have no content.
            0x01 | 0xd0..=0xd9 => continue,
            _ => {}
        }
        rest = rest.get(number(rest, 0, 2, false)? as usize..)?;
    }
}

fn bmp(bytes: &[u8]) -> Option<[u32; 2]> {
    // The oldest kind has a short header.
    if number(bytes, 14, 4, true)? == 12 {
        return sides([18, 20].map(|at| number(bytes, at, 2, true)));
    }
    let [width, height] = sides([18, 22].map(|at| number(bytes, at, 4, true)))?;
    // The rows can start at the top, which a negative height says.
    Some([width, height.cast_signed().unsigned_abs()])
}

/// A TIFF picture has a list of numbered items somewhere.
fn tiff(bytes: &[u8]) -> Option<[u32; 2]> {
    let number = |at, length| number(bytes, at, length, bytes.starts_with(b"II"));
    let list = number(4, 4)? as usize;
    let items = 0..number(list, 2)? as usize;
    let side = |wanted| {
        let mut items = items.clone().map(|item| list + 2 + 12 * item);
        let item = items.find(|item| number(*item, 2) == Some(wanted))?;
        match number(item + 2, 2)? {
            3 => number(item + 8, 2),
            4 => number(item + 8, 4),
            _ => None,
        }
    };
    sides([256, 257].map(side))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::{gdk, glib, prelude::*};

    /// The start of a picture in each format, with this width and height.
    fn starts(width: u32, height: u32) -> [Vec<u8>; 7] {
        let [little, big] = [
            [width.to_le_bytes(), height.to_le_bytes()],
            [width.to_be_bytes(), height.to_be_bytes()],
        ];
        // Those that can only have two bytes
        let little_short = little.map(|side| [side[0], side[1]]).concat();
        let [short_width, short_height] = big.map(|side| [side[2], side[3]]);
        let frame = [&[0, 11, 8][..], &short_height, &short_width].concat();
        let up = [little[0], (-height.cast_signed()).to_le_bytes()].concat();
        let item = |tag: u8, side: [u8; 4]| [&[tag, 1, 4, 0, 1, 0, 0, 0][..], &side].concat();
        let items = [item(0, little[0]), item(1, little[1])].concat();
        [
            [b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR", &big.concat()[..]].concat(),
            [b"GIF89a", &little_short[..]].concat(),
            [b"BM\0\0\0\0\0\0\0\0\0\0\0\0\x0c\0\0\0", &little_short[..]].concat(),
            [b"BM\0\0\0\0\0\0\0\0\0\0\0\0\x28\0\0\0", &up[..]].concat(),
            [b"\xff\xd8\xff\xe0\0\x04\xff\xc0\xff\xff\xc2", &frame[..]].concat(),
            [b"\xff\xd8\0\xff\xc4\0\x02\xff\xc1", &frame[..]].concat(),
            [b"II*\0\x08\0\0\0\x02\0", &items[..]].concat(),
        ]
    }

    #[test]
    fn the_start_of_a_picture_says_its_size() {
        for (width, height, fits) in [
            (300, 200, true),
            (10_000, 10_000, true),
            (10_001, 10_000, false),
        ] {
            for start in starts(width, height) {
                assert_eq!(size(&start), Some([width, height]), "{start:x?}");
                assert_eq!(has_room(&start), fits, "{start:x?}");
                assert!(!has_room(&start[..start.len() - 1]), "it is damaged");
            }
        }
        assert!(has_room(b"RIFF\0\0\0\0WEBP") && has_room(b"something else"));
    }

    #[test]
    fn real_pictures_have_room() {
        let pixels = glib::Bytes::from_owned(vec![0; 30 * 20 * 3]);
        let format = gdk::MemoryFormat::R8g8b8;
        let texture = gdk::MemoryTexture::new(30, 20, format, &pixels, 30 * 3);
        for bytes in [texture.save_to_png_bytes(), texture.save_to_tiff_bytes()] {
            assert_eq!(size(&bytes), Some([30, 20]));
        }
    }
}
