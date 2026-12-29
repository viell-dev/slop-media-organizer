//! Values encoded in non-text fields. A description is for display alone.

use lofty::{
    config::WriteOptions,
    id3::v2::{ChannelType, Frame, Id3v2Version},
    picture::{Picture, PictureType},
};

use super::{
    ItemContent::{self, Description, Value},
    Location,
};

pub(super) const RATING: &str = "POPM";
pub(super) const MUSICBRAINZ: &str = "UFID:http://musicbrainz.org";
pub(super) const FAMILIES: [&str; 4] = ["PRIV", "UFID", RATING, "RVA2"];

pub(super) fn family(key: &str) -> Option<&str> {
    let (id, _) = key.split_once(':')?;
    FAMILIES.contains(&id).then_some(id)
}

/// Binary keys that can supply a value.
pub(super) fn readable(location: Location, key: &str) -> bool {
    match location {
        Location::Id3 => family(key).is_some() || key == "PCNT",
        Location::Mp4 => matches!(key, "plID" | "pgap"),
        _ => false,
    }
}

fn size(n: usize) -> String {
    let mut digits = n.to_string();
    for at in (1..digits.len()).rev().skip(2).step_by(3) {
        digits.insert(at, ',');
    }
    format!("{digits} {}", if n == 1 { "byte" } else { "bytes" })
}

pub(super) fn data(n: usize) -> String {
    format!("Binary data, {}", size(n))
}

/// The name shown beside the icon. Never use a name from a tag as a path.
pub(super) fn caption(kind: PictureType, name: &str) -> String {
    let name = name.trim();
    if !name.is_empty() {
        return name.to_owned();
    }
    match kind {
        PictureType::CoverFront => "Cover (front)",
        PictureType::CoverBack => "Cover (back)",
        PictureType::Other => "Image",
        _ => kind
            .as_ape_key()
            .and_then(|key| key.strip_prefix("Cover Art (")?.strip_suffix(')'))
            .unwrap_or("Image"),
    }
    .into()
}

pub(super) fn name(pic: &Picture) -> String {
    caption(pic.pic_type(), pic.description().unwrap_or_default())
}

pub(super) fn picture(pic: &Picture) -> String {
    let kind = pic.pic_type();
    let kind = kind.as_ape_key().unwrap_or("Picture");
    let mime = pic
        .mime_type()
        .map_or("unknown format", lofty::picture::MimeType::as_str);
    format!("{kind}, {mime}, {}", size(pic.data().len()))
}

fn printable(bytes: &[u8]) -> Option<String> {
    (!bytes.is_empty() && bytes.iter().all(|b| (32..=126).contains(b)))
        .then(|| String::from_utf8_lossy(bytes).into_owned())
}

fn private(owner: &str, bytes: &[u8]) -> Option<String> {
    match owner {
        "PeakValue" | "AverageLevel" => {
            Some(u32::from_le_bytes(bytes.try_into().ok()?).to_string())
        }
        "WM/MediaClassPrimaryID"
        | "WM/MediaClassSecondaryID"
        | "WM/WMContentID"
        | "WM/WMCollectionID"
        | "WM/WMCollectionGroupID" => {
            let mut id: [u8; 16] = bytes.try_into().ok()?;
            id[..4].reverse();
            id[4..6].reverse();
            id[6..8].reverse();
            let id = u128::from_be_bytes(id);
            let hex = format!("{id:032x}");
            Some(format!(
                "{}-{}-{}-{}-{}",
                &hex[..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..]
            ))
        }
        "WM/Provider" | "WM/UniqueFileIdentifier" => {
            let (units, tail) = bytes.as_chunks::<2>();
            if !tail.is_empty() {
                return None;
            }
            let mut words = units
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect::<Vec<_>>();
            while words.last() == Some(&0) {
                words.pop();
            }
            let text = String::from_utf16(words.strip_prefix(&[0xfeff]).unwrap_or(&words)).ok()?;
            (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
        }
        _ => printable(bytes),
    }
}

fn count(bytes: &[u8]) -> Option<String> {
    if let Ok(four) = bytes.try_into() {
        return Some(
            u32::from_be_bytes(four)
                .min(u32::from_le_bytes(four))
                .to_string(),
        );
    }
    let mut number = 0_u128;
    for &byte in bytes {
        number = number.checked_mul(256)? + u128::from(byte);
    }
    (!bytes.is_empty()).then(|| number.to_string())
}

/// One ID3 item per owner. The unqualified frame ID in a mapping is the catch-all.
pub(super) fn frame(
    frame: &Frame<'_>,
    version: Id3v2Version,
    describe: fn(&Picture) -> String,
) -> (String, String, ItemContent) {
    let id = frame.id_str();
    let named = |owner: &str| format!("{id}:{owner}");
    let item = |key: String, value: Option<String>, size| match value {
        Some(text) => (key, text, Value),
        None => (key, data(size), Description),
    };
    match frame {
        Frame::Private(f) => item(
            named(&f.owner),
            private(&f.owner, &f.private_data),
            f.private_data.len(),
        ),
        Frame::UniqueFileIdentifier(f) => item(
            named(&f.owner),
            printable(&f.identifier),
            f.identifier.len(),
        ),
        Frame::Popularimeter(f) => {
            let mut text = f.rating.to_string();
            if f.has_counter {
                let noun = if f.counter == 1 { "play" } else { "plays" };
                text = format!("{text}, {} {noun}", f.counter);
            }
            (named(&f.email), text, Value)
        }
        Frame::RelativeVolumeAdjustment(f) => {
            let mut channels: Vec<_> = f.channels.values().collect();
            channels.sort_by_key(|c| c.channel_type);
            let texts: Vec<_> = channels
                .iter()
                .map(|c| {
                    let gain = super::text::decibels(f64::from(c.volume_adjustment) / 512.0);
                    let channel = match c.channel_type {
                        ChannelType::MasterVolume => return gain,
                        ChannelType::Other => "other",
                        ChannelType::FrontRight => "front right",
                        ChannelType::FrontLeft => "front left",
                        ChannelType::BackRight => "back right",
                        ChannelType::BackLeft => "back left",
                        ChannelType::FrontCentre => "front center",
                        ChannelType::BackCentre => "back center",
                        ChannelType::Subwoofer => "subwoofer",
                    };
                    format!("{channel} {gain}")
                })
                .collect();
            (named(&f.identification), texts.join(", "), Value)
        }
        Frame::Picture(f) => (id.into(), describe(&f.picture), Description),
        Frame::Binary(f) => {
            let value = if id == "PCNT" {
                count(&f.data)
            } else {
                printable(&f.data)
            };
            item(id.into(), value, f.data.len())
        }
        _ => {
            // Lofty has already unpacked these frames. Use their encoded length when
            // available, without interpreting the contents as a value.
            let options = WriteOptions::new();
            let bytes = match frame {
                Frame::Ownership(f) => f.as_bytes(options).ok(),
                Frame::EventTimingCodes(f) => f.as_bytes().ok(),
                Frame::Chapter(f) => f.as_bytes(version, options).ok(),
                Frame::TableOfContents(f) => f.as_bytes(version, options).ok(),
                _ => None,
            };
            let text = bytes.map_or_else(|| "Binary data".into(), |b| data(b.len()));
            (id.into(), text, Description)
        }
    }
}
