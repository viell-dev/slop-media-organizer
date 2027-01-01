//! Recordings in each format that has a field for subtracks in its tags.

use std::iter;

use super::{
    edited_songs::{SHEET, recording},
    *,
};
use crate::tags::read;

/// The field of Helium for the songs of [`SHEET`].
pub(super) const HELIUM: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Tracks>\n\
    <Track>\n<Title>Tidewater</Title>\n<Artist>Nora&#32;Vale</Artist>\n<Rating>0</Rating>\n\
    <SongLength>60</SongLength>\n</Track>\n\
    <Track>\n<Title>Slow&#32;Signal</Title>\n<Artist></Artist>\n<Rating>0</Rating>\n\
    <SongLength>60</SongLength>\n</Track>\n</Tracks>";

/// A kind of metadata with the fields for subtracks, in a file that has it.
pub(super) struct Kind {
    pub(super) file: &'static str,
    pub(super) format: Format,
    pub(super) location: Location,
    pub(super) helium: &'static str,
    pub(super) sheet: Option<&'static str>,
}

pub(super) const KINDS: [Kind; 6] = [
    Kind {
        file: "a.flac",
        format: Format::Flac,
        location: Location::Vorbis,
        helium: "H2_SUBTRACKS",
        sheet: Some("CUESHEET"),
    },
    Kind {
        file: "a.mp3",
        format: Format::Mp3,
        location: Location::Id3,
        helium: "TXXX:#Helium2 MixTag",
        sheet: Some("TXXX:CUESHEET"),
    },
    Kind {
        file: "a.wv",
        format: Format::WavPack,
        location: Location::Ape,
        helium: "H2_Subtracks",
        sheet: Some("CUESHEET"),
    },
    Kind {
        file: "a.m4a",
        format: Format::M4a,
        location: Location::Mp4,
        helium: "sutr",
        sheet: Some("----:com.apple.iTunes:CUESHEET"),
    },
    Kind {
        file: "a.wma",
        format: Format::Wma,
        location: Location::Asf,
        helium: "H2/Subtracks",
        sheet: Some("CUESHEET"),
    },
    Kind {
        file: "a.wav",
        format: Format::Wav,
        location: Location::Riff,
        helium: "SBTR",
        sheet: None,
    },
];

impl Kind {
    /// Each of the fields, with a list for it.
    pub(super) fn fields(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        let sheet = self.sheet.map(|key| (key, SHEET));
        iter::once((self.helium, HELIUM)).chain(sheet)
    }

    /// Put a file that says it is two minutes long in a folder of its own, with these fields.
    pub(super) fn folder(&self, fields: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(self.file);
        fixture(&self.file.replace("a.", "tone."), &path);
        let mut bytes = fs::read(&path).unwrap();
        let after = |name: &[u8]| {
            let start = bytes.windows(name.len()).position(|part| part == name);
            start.unwrap() + name.len()
        };
        let (at, length) = match self.format {
            Format::Mp3 => (after(b"Info") + 4, 4594_u32.to_be_bytes().to_vec()),
            Format::WavPack => (12, 5_292_000_u32.to_le_bytes().to_vec()),
            Format::M4a => (after(b"mdhd") + 16, 5_292_000_u32.to_be_bytes().to_vec()),
            Format::Wma => (94, 1_231_000_000_u64.to_le_bytes().to_vec()),
            // It has as many samples, and plays them more slowly.
            Format::Wav => (
                after(b"fmt ") + 8,
                [25_u32, 50].map(u32::to_le_bytes).concat(),
            ),
            _ => (0, Vec::new()),
        };
        bytes[at..at + length.len()].copy_from_slice(&length);
        fs::write(&path, bytes).unwrap();
        if self.format == Format::Flac {
            recording(&path, &[]);
        }
        for (key, text) in fields {
            put(&path, self.location, key, text);
        }
        let length = read(&path, &Custom::default())
            .unwrap()
            .properties
            .duration();
        assert_eq!(length.as_secs() / 10, 12, "{}", self.file);
        dir
    }
}

/// Put a text into a field, whatever it is for.
pub(super) fn put(path: &Path, location: Location, key: &str, text: &str) {
    let mut custom = Custom::default();
    let tag = Field::Custom(CustomId(1));
    custom.insert(CustomTag::named(CustomId(1), "Any"));
    custom.choose(tag, Some(vec![NativeKey::new(location, key)]));
    let text = Fields::from([(tag, vec![text.to_owned()])]);
    crate::tags::write(path, &text, &custom).unwrap();
}

/// What a field has, as one text if there are several.
pub(super) fn stored(path: &Path, location: Location, key: &str) -> Option<String> {
    let data = read(path, &Custom::default()).unwrap();
    let (_, items) = data.tags.get(location)?;
    let mut items = items.iter();
    let (_, values) = items.find(|(name, _)| *name == key)?;
    (!values.is_empty()).then(|| values.join("\n"))
}

/// The choices at the start with these for a field of the tag in each kind of metadata.
pub(super) fn chosen(choices: &[(&str, Use)]) -> Custom {
    let mut custom = Custom::default();
    let keys = custom.keys(Field::Subtracks).map(|key| {
        let choice = choices.iter().find(|(name, _)| *name == key.name);
        let key = key.clone();
        choice.map_or(key.clone(), |(_, usage)| key.with(*usage))
    });
    let keys = keys.collect();
    custom.choose(Field::Subtracks, Some(keys));
    custom
}

/// A field that can have either kind of list.
pub(super) fn added(name: &str, usage: Use) -> Custom {
    let field = Field::Subtracks;
    let mut custom = Custom::default();
    let key = NativeKey::new(Location::Vorbis, name);
    let position = custom.add_key(field, &key).unwrap();
    let mut keys: Vec<_> = custom.keys(field).cloned().collect();
    keys[position] = key.with(usage);
    custom.choose(field, Some(keys));
    custom.checked(&Custom::default()).unwrap()
}
