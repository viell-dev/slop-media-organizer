//! The texts that some CDs have beside their songs, which are called CD-Text.

use std::collections::HashMap;

use crate::encoding;

/// How long each pack of the texts is, and where its share of a text is in there.
const PACK: usize = 18;
const SHARE: std::ops::Range<usize> = 4..16;

/// The texts of a CD.
#[derive(Debug, Default, Eq, PartialEq)]
pub(crate) struct Texts {
    /// Those of the songs by their number, and those of the album by 0.
    pub(crate) titles: HashMap<u8, String>,
    pub(crate) artists: HashMap<u8, String>,
}

impl Texts {
    /// The texts in the packs that a drive gives.
    pub(super) fn read(packs: &[u8]) -> Self {
        let (packs, _) = packs.as_chunks();
        Self {
            titles: texts(packs, 0x80),
            artists: texts(packs, 0x81),
        }
    }
}

/// The texts of this kind in the first of up to eight languages. Those with two bytes for each character
/// are left out, which are Japanese and come after the English ones.
fn texts(packs: &[[u8; PACK]], kind: u8) -> HashMap<u8, String> {
    let is_wanted = |pack: &&[u8; PACK]| pack[0] == kind && pack[3] & 0xf0 == 0;
    let packs = packs.iter().filter(is_wanted);
    // Each text ends with a zero, and the next one starts right there.
    let first = packs.clone().next().map_or(0, |pack| pack[1]);
    let bytes: Vec<u8> = packs.flat_map(|pack| &pack[SHARE]).copied().collect();
    let mut texts = HashMap::new();
    let mut last = String::new();
    for (number, text) in (first..=99).zip(bytes.split(|byte| *byte == 0)) {
        // This stands for the text of the song before.
        if text != b"\t" {
            // Some discs have a space where a name is missing.
            encoding::decode(text).1.trim().clone_into(&mut last);
        }
        if !last.is_empty() {
            texts.insert(number, last.clone());
        }
    }
    texts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The packs for texts of this kind, whose first one is that of the album.
    fn packs(kind: u8, language: u8, texts: &[&[u8]]) -> Vec<u8> {
        let mut text: Vec<(usize, u8)> = Vec::new();
        for (number, own) in texts.iter().enumerate() {
            text.extend(own.iter().chain([&0]).map(|byte| (number, *byte)));
        }
        let shares = text.chunks(SHARE.len());
        let packs = shares.flat_map(|share| {
            let number = u8::try_from(share[0].0).unwrap();
            let mut pack = vec![kind, number, 0, language << 4];
            pack.extend(share.iter().map(|(_, byte)| byte));
            pack.resize(PACK, 0);
            pack
        });
        packs.collect()
    }

    #[test]
    fn the_album_and_the_songs_have_texts() {
        let titles: [&[u8]; 4] = [
            b"Paper Lanterns",
            b"Slow Tide",
            b"",
            b"Caf\xe9 at the Harbor",
        ];
        let artists: [&[u8]; 4] = [b"Ada Fern ", b"\t", b"Ada Fern & Nora Vale", b"\t"];
        let other: [&[u8]; 2] = [b"Papierlaternen", b"Langsame Flut"];
        let all = [
            packs(0x80, 0, &titles),
            packs(0x81, 0, &artists),
            packs(0x80, 1, &other),
            packs(0x8f, 0, &[b"\x01\x01\x03"]),
        ];
        let texts = Texts::read(&all.concat());
        let expected = |texts: &[(u8, &str)]| -> HashMap<u8, String> {
            let texts = texts.iter();
            texts
                .map(|(number, text)| (*number, (*text).to_owned()))
                .collect()
        };
        let titles = [
            (0, "Paper Lanterns"),
            (1, "Slow Tide"),
            (3, "Café at the Harbor"),
        ];
        assert_eq!(texts.titles, expected(&titles));
        let both = "Ada Fern & Nora Vale";
        let artists = [(0, "Ada Fern"), (1, "Ada Fern"), (2, both), (3, both)];
        assert_eq!(texts.artists, expected(&artists));
        assert_eq!(
            Texts::read(&packs(0x81, 0, &[b" ", b" ", b"\t"])),
            Texts::default()
        );
        assert_eq!(Texts::read(&[]), Texts::default());
        assert_eq!(Texts::read(&all[0][..PACK - 1]), Texts::default());
    }
}
