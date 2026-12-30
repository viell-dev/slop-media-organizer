//! What a file has that its name can be made of.

use std::{borrow::Cow, path::Path};

use crate::{
    disc,
    folder::{Column, resolution},
    library::Entry,
    tags::{Custom, DatePart, Field, Format, SEPARATOR},
};

/// A tag of a file, or something else that is known of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    /// The values of a tag. A sort order that is missing is the name that it belongs to.
    Tag(Field),
    /// A part of the date in a tag, if it is known.
    DatePart(Field, DatePart),
    /// The file name without its extension.
    FileName,
    /// The usual extension for what the file is.
    Format,
    /// Whether the sound is as it was before it was compressed.
    Quality,
    /// The bitrate in kilobits per second, as a number.
    Bitrate,
    /// The sample rate in hertz, as a number.
    SampleRate,
    /// The number of channels.
    Channels,
    /// The width and height of a video in pixels.
    Resolution,
}

/// What the options of a value depend on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// A text, which can be written with other capitals.
    Text,
    /// A number, which can have zeros in front.
    Number,
    /// A date, whose parts can be written in other ways.
    Date,
}

/// What of a file no tag says.
const ABOUT: [Value; 7] = [
    Value::FileName,
    Value::Format,
    Value::Quality,
    Value::Bitrate,
    Value::SampleRate,
    Value::Channels,
    Value::Resolution,
];

impl Value {
    /// The tags that a name can have, in the order in which the user has them, without the hidden
    /// ones. The parts of a date follow it.
    #[must_use]
    pub fn tags(custom: &Custom) -> Vec<Self> {
        let values = custom.text_columns().flat_map(|field| {
            let parts = DatePart::ALL.map(|part| Self::DatePart(field, part));
            let parts = parts.into_iter().filter(move |_| field.is_date());
            std::iter::once(Self::Tag(field)).chain(parts)
        });
        values.collect()
    }

    /// What a name can have besides the tags.
    #[must_use]
    pub const fn about_the_file() -> &'static [Self] {
        &ABOUT
    }

    /// The column with the same, if there is one.
    const fn column(self) -> Option<Column> {
        Some(match self {
            Self::Tag(field) => Column::Tag(field),
            Self::DatePart(date, part) => Column::DatePart(date, part),
            Self::FileName => Column::FileName,
            Self::Format => Column::Format,
            Self::Bitrate => Column::Bitrate,
            Self::SampleRate => Column::SampleRate,
            Self::Channels => Column::Channels,
            Self::Resolution => Column::Resolution,
            Self::Quality => return None,
        })
    }

    /// A stable name for a stored template.
    #[must_use]
    pub fn key(self) -> Cow<'static, str> {
        self.column().map_or("quality".into(), Column::key)
    }

    /// The value with this [`key`](Self::key). That of a custom tag is known whether or not the tag
    /// still exists.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        if let Some(value) = ABOUT.into_iter().find(|value| value.key() == key) {
            return Some(value);
        }
        if let Some(field) = Field::from_key(key) {
            return Some(Self::Tag(field));
        }
        let dates = Field::ALL.into_iter().filter(|field| field.is_date());
        let mut parts = dates.flat_map(|date| DatePart::ALL.map(|part| Self::DatePart(date, part)));
        parts.find(|value| value.key() == key)
    }

    /// What the column with the same is called. A custom tag that was removed since has no name.
    #[must_use]
    pub fn title(self, custom: &Custom) -> Cow<'_, str> {
        match self {
            Self::Tag(field) => match custom.name(field) {
                "" => "Removed tag".into(),
                name => name.into(),
            },
            Self::DatePart(date, part) => date.part_title(part).into(),
            Self::FileName => "File name".into(),
            Self::Format => "File format".into(),
            Self::Quality => "Lossless or lossy".into(),
            Self::Bitrate => "Bitrate".into(),
            Self::SampleRate => "Sample rate".into(),
            Self::Channels => "Channels".into(),
            Self::Resolution => "Resolution".into(),
        }
    }

    /// Which options it has.
    #[must_use]
    pub fn kind(self) -> Kind {
        match self {
            Self::Tag(field) if field.is_date() => Kind::Date,
            Self::Tag(
                Field::TrackNumber
                | Field::TrackTotal
                | Field::DiscNumber
                | Field::DiscTotal
                | Field::MovementNumber
                | Field::MovementTotal
                | Field::Bpm
                | Field::PlayCount,
            )
            | Self::DatePart(..)
            | Self::Bitrate
            | Self::SampleRate
            | Self::Channels => Kind::Number,
            Self::Tag(_) | Self::FileName | Self::Format | Self::Quality | Self::Resolution => {
                Kind::Text
            }
        }
    }

    /// How many digits a number has at least until the user chooses otherwise.
    #[must_use]
    pub const fn usual_digits(self) -> u8 {
        match self {
            Self::Tag(Field::TrackNumber) | Self::DatePart(_, DatePart::Month | DatePart::Day) => 2,
            _ => 1,
        }
    }

    /// The tag that takes the place of this one if a file does not have it.
    #[must_use]
    pub const fn stand_in(self) -> Option<Self> {
        Some(Self::Tag(match self {
            Self::Tag(Field::TitleSort) => Field::Title,
            Self::Tag(Field::ArtistSort) => Field::Artist,
            Self::Tag(Field::AlbumSort) => Field::Album,
            Self::Tag(Field::AlbumArtistSort) => Field::AlbumArtist,
            Self::Tag(Field::ComposerSort) => Field::Composer,
            _ => return None,
        }))
    }

    /// The value as a file has it, empty if it has none. `lossless` is whether the sound of the file
    /// is, if that is known.
    #[must_use]
    pub fn of(self, entry: &Entry, lossless: Option<bool>, custom: &Custom) -> String {
        let info = entry.content.info();
        let number = |number: Option<u32>| number.map_or_else(String::new, |n| n.to_string());
        match self {
            Self::Tag(field) => {
                let values = entry.values(field, custom).join(SEPARATOR);
                match self.stand_in() {
                    Some(name) if values.is_empty() => name.of(entry, lossless, custom),
                    _ => values,
                }
            }
            Self::DatePart(date, part) => {
                let dates = entry.values(date, custom);
                let known = dates.first().and_then(|date| part.read()(date));
                known.unwrap_or_default().to_owned()
            }
            // A disc in a folder goes by that folder, whose name has no extension.
            Self::FileName => {
                let folder = disc::folder(&entry.path).and_then(Path::file_name);
                let name = folder
                    .or_else(|| entry.path.file_stem())
                    .unwrap_or_default();
                name.to_string_lossy().into_owned()
            }
            Self::Format => info.map_or("", |info| info.format.label()).to_owned(),
            Self::Quality => match lossless {
                Some(true) => "Lossless".to_owned(),
                Some(false) => "Lossy".to_owned(),
                None => String::new(),
            },
            Self::Bitrate => number(info.and_then(|info| info.bitrate_kbps)),
            Self::SampleRate => number(info.and_then(|info| info.sample_rate)),
            Self::Channels => number(info.and_then(|info| info.channels).map(u32::from)),
            Self::Resolution => resolution(info.and_then(|info| info.resolution)),
        }
    }
}

/// Whether the sound in such files is lossless, or `None` if that takes a look into the file.
#[must_use]
pub const fn is_lossless(format: Format) -> Option<bool> {
    match format {
        Format::Flac
        | Format::OggFlac
        | Format::Tak
        | Format::Tta
        | Format::MonkeysAudio
        | Format::Wav
        | Format::Rf64
        | Format::Bw64
        | Format::Aiff
        | Format::Dsf
        | Format::Dsdiff
        | Format::Cd => Some(true),
        Format::Mp3
        | Format::Mp2
        | Format::Aac
        | Format::OggVorbis
        | Format::Opus
        | Format::Speex
        | Format::Musepack => Some(false),
        Format::M4a | Format::Wma | Format::WavPack | Format::MatroskaAudio | Format::Video(_) => {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_series_are_available_when_shown() {
        let mut custom = Custom::default();
        let initial = Value::tags(&custom);
        for field in [
            Field::RecordingWebsite,
            Field::SourceWebsite,
            Field::LabelWebsite,
            Field::RadioWebsite,
            Field::PurchaseInfo,
            Field::PaymentWebsite,
            Field::ReleaseSeries,
        ] {
            let value = Value::Tag(field);
            assert!(!initial.contains(&value));
            custom.set_hidden(field, false);
            assert!(Value::tags(&custom).contains(&value));
            assert_eq!(Value::from_key(&value.key()), Some(value));
        }
    }

    #[test]
    fn every_value_is_found_by_its_key() {
        let custom = Custom::default();
        let tags = Value::tags(&custom);
        assert!(tags.contains(&Value::Tag(Field::AlbumVersion)));
        assert!(tags.contains(&Value::DatePart(Field::OriginalDate, DatePart::Year)));
        for value in tags.iter().chain(Value::about_the_file()) {
            assert_eq!(Value::from_key(&value.key()), Some(*value), "{value:?}");
            assert!(!value.title(&custom).is_empty());
        }
        assert_eq!(Value::from_key("no-such-tag"), None);
    }
}
