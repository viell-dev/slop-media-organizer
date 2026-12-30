//! Generated tag-like records for the grid prototype.

use std::borrow::Cow;

use crate::grid::{FieldId, RecordId, Source};

/// Field titles of the synthetic records, indexed by field ID.
pub const FIELDS: [&str; 15] = [
    "File name",
    "Title",
    "Artist",
    "Album",
    "Album artist",
    "Track",
    "Disc",
    "Year",
    "Genre",
    "Composer",
    "Comment",
    "File format",
    "Duration",
    "Bitrate",
    "Folder",
];

/// A fixed number of records whose values are computed on demand.
#[derive(Clone, Copy, Debug)]
pub struct Synthetic {
    records: u32,
}

impl Synthetic {
    /// Create a source with the given number of records.
    #[must_use]
    pub const fn new(records: u32) -> Self {
        Self { records }
    }
}

impl Source for Synthetic {
    fn records(&self) -> u32 {
        self.records
    }

    fn tag_field(&self, field: FieldId) -> bool {
        (1..=10).contains(&field.0)
    }

    fn fields(&self) -> usize {
        FIELDS.len()
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        FIELDS[field.0].into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        text(record.0, field.0)
    }
}

/// Generate the value of a field from its stable record and field indices.
#[must_use]
pub fn text(record: u32, field: usize) -> Cow<'static, str> {
    let n = u64::from(record) + 1;
    match field {
        0 => format!("track-{n:06}.flac").into(),
        1 => format!("Track {n:06}").into(),
        2 | 4 => format!("Artist {:03}", n % 400).into(),
        3 => format!("Album {:04}", n % 2000).into(),
        5 => format!("{:02}", (n - 1) % 12 + 1).into(),
        6 => "01".into(),
        7 => (1980 + n % 47).to_string().into(),
        8 => ["Ambient", "Classical", "Electronic", "Jazz", "Rock"][record as usize % 5].into(),
        9 | 10 => "".into(),
        11 => "FLAC".into(),
        12 => format!("{}:{:02}", 2 + n % 5, n % 60).into(),
        13 => format!("{} kbit/s", 850 + n % 151).into(),
        _ => format!("Music / {:03}", n % 400).into(),
    }
}
