//! The encodings of text files that say nothing about theirs, such as CUE sheets and lyrics.

/// How the text of a file is stored.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Encoding {
    Utf8,
    /// Two bytes for each character, with a mark at the start that says which comes first.
    Utf16 {
        big: bool,
    },
    /// What Windows programs write in Western Europe, for text that is not UTF-8.
    Windows,
}

/// The characters of Windows-1252 from 0x80 to 0x9F. Those it leaves open are as in Latin-1.
const WINDOWS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// The text of a file and how it is stored. A mark at its start stays in it.
pub(crate) fn decode(file: &[u8]) -> (Encoding, String) {
    let wide = |big: bool| {
        let (units, _) = file.as_chunks::<2>();
        let units = units.iter().map(|&unit| {
            if big {
                u16::from_be_bytes(unit)
            } else {
                u16::from_le_bytes(unit)
            }
        });
        String::from_utf16(&units.collect::<Vec<_>>()).ok()
    };
    let big = match file {
        [0xfe, 0xff, ..] => Some(true),
        [0xff, 0xfe, ..] => Some(false),
        _ => None,
    };
    if let Some(big) = big
        && file.len().is_multiple_of(2)
        && let Some(text) = wide(big)
    {
        return (Encoding::Utf16 { big }, text);
    }
    match str::from_utf8(file) {
        Ok(text) => (Encoding::Utf8, text.to_owned()),
        Err(_) => (
            Encoding::Windows,
            file.iter().copied().map(from_windows).collect(),
        ),
    }
}

fn from_windows(byte: u8) -> char {
    match byte {
        0x80..=0x9f => WINDOWS[usize::from(byte - 0x80)],
        _ => byte.into(),
    }
}

fn to_windows(character: char) -> Option<u8> {
    if let Some(index) = WINDOWS.iter().position(|known| *known == character) {
        return u8::try_from(index + 0x80).ok();
    }
    let byte = u8::try_from(character).ok()?;
    (!(0x80..=0x9f).contains(&byte)).then_some(byte)
}

impl Encoding {
    /// Whether it has every character of a text.
    pub(crate) fn has(self, text: &str) -> bool {
        self != Self::Windows
            || text
                .chars()
                .all(|character| to_windows(character).is_some())
    }

    pub(crate) fn encode(self, text: &str) -> Vec<u8> {
        match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Windows => text.chars().filter_map(to_windows).collect(),
            Self::Utf16 { big } => {
                let bytes = text.encode_utf16().flat_map(|unit| {
                    if big {
                        unit.to_be_bytes()
                    } else {
                        unit.to_le_bytes()
                    }
                });
                bytes.collect()
            }
        }
    }
}
