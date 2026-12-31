//! The items of the metadata in a file, as stored.

use std::{borrow::Cow, fmt, iter};

use super::{Location, TagKind};

/// Every item of a native tag by its native key, with values in stored order.
///
/// The key names the item the way its format does:
///
/// - ID3: the frame ID, such as `TIT2`. A frame with a description adds it after a colon, as
///   in `TXXX:BARCODE`. A comment without a description is `COMM`. An item of `TMCL` is a musician:
///   the instrument and the name with a NUL character between them.
/// - Vorbis comments: the field name in upper case, as names differing only in case are the
///   same field.
/// - APE: the item key as stored.
/// - Windows Media: the name of a fixed field or a file-level attribute.
/// - Matroska: the tag name with its level and language, `INFO:TITLE` or `ATTACHMENTS:PICTURE`.
/// - MP4: the four-character atom, such as `©nam`, or `----:mean:name` for a freeform atom.
///   Track and disc atoms hold `number/total`, with an unset half left empty.
/// - RIFF INFO: the four-character ID as stored.
/// - AIFF and DSDIFF: the text chunk ID.
/// - Lyrics3: the field ID, such as `EAL`, or `LYR` for the lyrics of the older version.
/// - `ID3v1`: the name of the field, such as `Title`.
///
/// Named ID3 frames have the owner after a colon. Descriptions of binary content are
/// available for display but kept separate from values a tag can take.
///
/// An index keeps these for every file, so they are packed closely.
#[derive(Clone, Default, Eq, PartialEq)]
pub struct Items {
    /// Each key followed by its value, in key order. A key with several values is there as often.
    text: Box<str>,
    /// Where the key and the value of each item end in the text.
    ends: Box<[[u32; 2]]>,
    /// Positions of descriptions, usually empty.
    descriptions: Box<[usize]>,
}

/// Only a value can supply a tag. Both kinds can be displayed in a list of items.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    Value,
    Description,
}

impl Items {
    /// The values stored under exactly this key.
    #[must_use]
    pub fn get(&self, key: &str) -> Vec<&str> {
        let values = self.pairs(self.first(key));
        values
            .map_while(|(stored, value)| (stored == key).then_some(value))
            .collect()
    }

    /// The items of this key that a tag can read.
    pub(super) fn values(&self, key: &str) -> Vec<&str> {
        let start = self.first(key);
        self.pairs(start)
            .take_while(|(k, _)| *k == key)
            .enumerate()
            .filter_map(|(i, (_, value))| {
                (!self.descriptions.contains(&(start + i))).then_some(value)
            })
            .collect()
    }

    /// Whether a field in this sample holds only data that has no readable value.
    #[must_use]
    pub fn only_data(&self, location: Location, key: &str) -> bool {
        !self.descriptions(location, key).is_empty()
            && !self.entries().any(|(stored, _, kind)| {
                kind == Content::Value && super::keys::same_key(location, stored, key)
            })
    }

    pub(super) fn descriptions(&self, location: Location, key: &str) -> Vec<&str> {
        self.descriptions
            .iter()
            .filter_map(|&i| {
                let (stored, value) = self.pairs(i).next()?;
                super::keys::same_key(location, stored, key).then_some(value)
            })
            .collect()
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&str, &str, Content)> {
        self.pairs(0).enumerate().map(|(i, (key, value))| {
            let kind = if self.descriptions.contains(&i) {
                Content::Description
            } else {
                Content::Value
            };
            (key, value, kind)
        })
    }

    /// The position of the first item whose key does not come before this one.
    fn first(&self, key: &str) -> usize {
        let (mut first, mut end) = (0, self.ends.len());
        while first < end {
            let middle = first.midpoint(end);
            let text = self.start(middle)..self.ends[middle][0] as usize;
            if self.text.as_bytes()[text] < *key.as_bytes() {
                first = middle + 1;
            } else {
                end = middle;
            }
        }
        first
    }

    /// Where the key of the item at a position starts in the text.
    fn start(&self, position: usize) -> usize {
        position
            .checked_sub(1)
            .map_or(0, |before| self.ends[before][1] as usize)
    }

    /// Whether a key is stored, even with only empty values.
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        let mut pairs = self.pairs(self.first(key));
        pairs.next().is_some_and(|(stored, _)| stored == key)
    }

    /// Each stored key once, without collecting its values.
    pub(crate) fn keys(&self) -> impl Iterator<Item = &str> {
        let mut previous = None;
        self.pairs(0)
            .filter_map(move |(key, _)| (previous.replace(key) != Some(key)).then_some(key))
    }

    /// Each key with its values, in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, Vec<&str>)> {
        let mut pairs = self.pairs(0).peekable();
        iter::from_fn(move || {
            let (key, first) = pairs.next()?;
            let mut values = vec![first];
            while let Some((_, value)) = pairs.next_if(|(next, _)| *next == key) {
                values.push(value);
            }
            Some((key, values))
        })
    }

    /// Whether the tag has no text items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// The same items and one more.
    #[cfg(test)]
    pub(crate) fn with(&self, key: &str, value: &str) -> Self {
        self.pairs(0).chain([(key, value)]).collect()
    }

    /// Each value from a position on with its key, in key order.
    fn pairs(&self, first: usize) -> impl Iterator<Item = (&str, &str)> {
        let mut start = self.start(first);
        self.ends[first..].iter().map(move |end| {
            let [key, value] = end.map(|end| end as usize);
            let pair = (&self.text[start..key], &self.text[key..value]);
            start = value;
            pair
        })
    }
}

impl fmt::Debug for Items {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

/// Values of the same key keep the order in which they are given.
impl<K: AsRef<str>, V: AsRef<str>> FromIterator<(K, V)> for Items {
    fn from_iter<T: IntoIterator<Item = (K, V)>>(pairs: T) -> Self {
        pairs
            .into_iter()
            .map(|(k, v)| (k, v, Content::Value))
            .collect()
    }
}

impl<K: AsRef<str>, V: AsRef<str>> FromIterator<(K, V, Content)> for Items {
    fn from_iter<T: IntoIterator<Item = (K, V, Content)>>(pairs: T) -> Self {
        let mut pairs: Vec<_> = pairs.into_iter().collect();
        pairs.sort_by(|(a, ..), (b, ..)| a.as_ref().cmp(b.as_ref()));
        let mut packer = Packer::default();
        for (key, value, kind) in &pairs {
            packer.push_item(key.as_ref(), value.as_ref(), *kind);
        }
        packer.finish()
    }
}

/// The items of every kind of metadata that a file has.
#[derive(Clone, Debug, Default, Eq)]
pub struct Tags {
    items: Box<[(TagKind, Items)]>,
    /// Chapters outside the text fields. Nothing in Tag Mapping refers to them.
    pub(crate) chapters: Option<std::sync::Arc<crate::subtracks::chapters::Binary>>,
    /// Only a fresh read sets this for the Subtrack Editor. It is not metadata in the index.
    pub(crate) mp4_layout_blocks_chapters: bool,
    /// File names, IDs and links for edits. An audio-only `WebM` file also needs its header here.
    pub(super) attached: Option<std::sync::Arc<super::matroska::Attached>>,
}

impl PartialEq for Tags {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items && self.chapters == other.chapters
    }
}

impl Tags {
    /// The label of the first embedded picture, followed by the number of others.
    pub(crate) fn picture_text(&self) -> Cow<'_, str> {
        let mut names = self.iter().flat_map(|(kind, items)| {
            items.descriptions.iter().filter_map(move |&i| {
                let (key, name) = items.pairs(i).next()?;
                let picture = match kind.location() {
                    Location::Id3 => matches!(key, "APIC" | "PIC"),
                    Location::Vorbis => key == super::text::PICTURE,
                    Location::Ape
                    | Location::Asf
                    | Location::Mp4
                    | Location::MatroskaAudio
                    | Location::MatroskaVideo => super::keys::binary(kind.location(), key),
                    _ => false,
                };
                picture.then_some(name)
            })
        });
        let Some(first) = names.next() else {
            return "".into();
        };
        match names.count() {
            0 => first.into(),
            more => format!("{first} (+{more})").into(),
        }
    }

    /// What the file has of one kind of metadata, with its version.
    #[must_use]
    pub fn get(&self, location: Location) -> Option<(TagKind, &Items)> {
        self.iter().find(|(kind, _)| kind.location() == location)
    }

    /// Each kind of metadata with its items, in the order of [`Location::ALL`].
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (TagKind, &Items)> {
        self.items.iter().map(|(kind, items)| (*kind, items))
    }

    /// Whether the file has no metadata of any kind.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.chapters.is_none()
    }

    /// Set the items of a kind of metadata that the file has.
    pub(crate) fn fill(&mut self, location: Location, items: Items) {
        let mut tags = self.items.iter_mut();
        if let Some((_, found)) = tags.find(|(kind, _)| kind.location() == location) {
            *found = items;
        }
    }

    /// Whether both have the same items, where no items are as good as no tag.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        // Descriptions can change when a frame is converted (LINK gains a byte).
        // Verify each item's presence, and compare only actual values.
        fn contents(tags: &Tags) -> impl Iterator<Item = (TagKind, &str, Option<&str>)> {
            tags.iter().flat_map(|(tag, items)| {
                items.entries().map(move |(key, text, kind)| {
                    (tag, key, (kind == Content::Value).then_some(text))
                })
            })
        }
        self.chapters == other.chapters && contents(self).eq(contents(other))
    }
}

/// Only the first of several tags of one kind counts.
impl FromIterator<(TagKind, Items)> for Tags {
    fn from_iter<T: IntoIterator<Item = (TagKind, Items)>>(tags: T) -> Self {
        let mut tags: Vec<_> = tags.into_iter().collect();
        tags.sort_by_key(|(kind, _)| kind.location());
        tags.dedup_by_key(|(kind, _)| kind.location());
        Self {
            items: tags.into(),
            ..Self::default()
        }
    }
}

/// Packs items that come in key order. It can be used again for those of another tag.
#[derive(Default)]
pub(crate) struct Packer {
    text: String,
    ends: Vec<[u32; 2]>,
    descriptions: Vec<usize>,
}

impl Packer {
    pub(crate) fn push_item(&mut self, key: &str, text: &str, kind: Content) {
        if kind == Content::Description {
            self.descriptions.push(self.ends.len());
        }
        self.push(key, text);
    }

    /// Add a value. Its key must not come before the last one.
    pub(crate) fn push(&mut self, key: &str, value: &str) {
        let mut add = |text| {
            self.text.push_str(text);
            u32::try_from(self.text.len()).expect("the text of a tag is far smaller than 4 GiB")
        };
        let ends = [add(key), add(value)];
        self.ends.push(ends);
    }

    /// Return the items added since the last time.
    pub(crate) fn finish(&mut self) -> Items {
        let items = Items {
            text: self.text.as_str().into(),
            ends: self.ends.as_slice().into(),
            descriptions: std::mem::take(&mut self.descriptions).into(),
        };
        self.text.clear();
        self.ends.clear();
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_found_by_their_key() {
        let items: Items = [
            ("TITLE", "Two"),
            ("ARTIST", "A"),
            ("Title", ""),
            ("TITLE", "Öne"),
            ("", "no key"),
        ]
        .into_iter()
        .collect();
        assert_eq!(items.get("TITLE"), ["Two", "Öne"], "in the order given");
        assert_eq!(items.get("Title"), [""]);
        assert_eq!(items.get(""), ["no key"]);
        assert_eq!(items.get("TIT"), [""; 0]);
        assert_eq!(items.get("title"), [""; 0]);
        assert!(items.contains("Title") && !items.contains("title"));
        let keys: Vec<_> = items.iter().collect();
        assert_eq!(
            keys,
            [
                ("", vec!["no key"]),
                ("ARTIST", vec!["A"]),
                ("TITLE", vec!["Two", "Öne"]),
                ("Title", vec![""]),
            ]
        );
        assert!(!items.is_empty() && Items::default().is_empty());
    }

    #[test]
    fn items_are_equal_by_what_they_hold() {
        let items = |pairs: &[(&str, &str)]| pairs.iter().copied().collect::<Items>();
        assert_eq!(
            items(&[("B", "2"), ("A", "1")]),
            items(&[("A", "1"), ("B", "2")])
        );
        assert_ne!(items(&[("A", "BC")]), items(&[("AB", "C")]));
        assert_ne!(
            items(&[("A", "1"), ("A", "2")]),
            items(&[("A", "2"), ("A", "1")])
        );
    }

    #[test]
    fn a_packer_starts_again_with_each_tag() {
        let mut packer = Packer::default();
        packer.push("A", "1");
        packer.push("B", "2");
        assert_eq!(
            packer.finish(),
            [("A", "1"), ("B", "2")].into_iter().collect()
        );
        assert!(packer.finish().is_empty());
        packer.push("C", "3");
        assert_eq!(packer.finish().get("C"), ["3"]);
    }
}
