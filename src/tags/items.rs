//! The text items of one native tag, as stored.

use std::collections::BTreeMap;

/// Every text item of a native tag by its native key, with values in stored order.
///
/// The key names the item the way its format does:
///
/// - ID3: the frame ID, such as `TIT2`. A frame with a description adds it after a colon, as
///   in `TXXX:BARCODE`. A comment without a description is `COMM`.
/// - Vorbis comments: the field name in upper case, as names differing only in case are the
///   same field.
/// - APE: the item key as stored. Look it up with [`get_ignoring_case`](Self::get_ignoring_case).
/// - MP4: the four-character atom, such as `©nam`, or `----:mean:name` for a freeform atom.
///   Track and disc atoms hold `number/total`, with an unset half left empty.
/// - RIFF INFO: the four-character ID as stored. Look it up with
///   [`get_ignoring_case`](Self::get_ignoring_case).
/// - AIFF: the text chunk ID.
///
/// Binary items such as pictures are left out.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Items(BTreeMap<String, Vec<String>>);

impl Items {
    /// The values stored under exactly this key.
    #[must_use]
    pub fn get(&self, key: &str) -> &[String] {
        self.0.get(key).map_or(&[], Vec::as_slice)
    }

    /// The values of the first key equal to this one apart from ASCII case.
    #[must_use]
    pub fn get_ignoring_case(&self, key: &str) -> &[String] {
        self.0
            .iter()
            .find(|(stored, _)| stored.eq_ignore_ascii_case(key))
            .map_or(&[], |(_, values)| values.as_slice())
    }

    /// Whether a key is stored, even with only empty values.
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// Add a value after those already stored under the key.
    pub fn push(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.0.entry(key.into()).or_default().push(value.into());
    }

    /// Each key with its values, in key order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &[String])> {
        self.0
            .iter()
            .map(|(key, values)| (key.as_str(), values.as_slice()))
    }

    /// Whether the tag has no text items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<K: Into<String>, V: Into<String>> FromIterator<(K, V)> for Items {
    fn from_iter<T: IntoIterator<Item = (K, V)>>(pairs: T) -> Self {
        let mut items = Self::default();
        for (key, value) in pairs {
            items.push(key, value);
        }
        items
    }
}
