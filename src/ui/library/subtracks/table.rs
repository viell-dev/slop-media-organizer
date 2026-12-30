//! The table of the songs in a recording.

use std::borrow::Cow;

use media_organizer::{
    grid::{CellId, FieldId, RecordId, Source},
    subtracks::{Draft, place_text, read_place},
    tags::Field,
    tr, tr_in,
};

/// The columns, in this order.
pub(super) const START: FieldId = FieldId(0);
const END: FieldId = FieldId(1);
const LENGTH: FieldId = FieldId(2);
pub(super) const TITLE: FieldId = FieldId(3);
const ARTIST: FieldId = FieldId(4);
const COLUMNS: usize = 5;

/// Why a start could not be taken.
pub(super) fn no_time() -> &'static str {
    tr!("Type a time such as 5:12.480")
}

/// The songs of a [`Draft`] as rows.
#[derive(Default)]
pub(super) struct Table {
    rows: Vec<[String; COLUMNS]>,
    /// The artist of the recording, which songs without one have.
    artist: String,
    /// The songs that have none all the same.
    without: Vec<bool>,
}

/// Which tag a column has, if it is one.
pub(super) const fn field(column: FieldId) -> Option<Field> {
    match column {
        TITLE => Some(Field::Title),
        ARTIST => Some(Field::Artist),
        _ => None,
    }
}

impl Table {
    pub(super) fn new(draft: &Draft, artist: &str) -> Self {
        let rows = (0..draft.count()).map(|song| {
            let (start, end) = (draft.start(song).time(), draft.end(song));
            let length = end.saturating_sub(start);
            let text = |field| draft.text(song, field);
            let [start, end, length]: [String; 3] = [start, end, length].map(place_text);
            [start, end, length, text(Field::Title), text(Field::Artist)]
        });
        let without = (0..draft.count()).map(|song| draft.stays_empty(song, Field::Artist));
        Self {
            rows: rows.collect(),
            artist: artist.to_owned(),
            without: without.collect(),
        }
    }

    fn own(&self, record: RecordId, field: FieldId) -> &str {
        &self.rows[record.0 as usize][field.0]
    }

    fn follows(&self, record: RecordId, field: FieldId) -> bool {
        field == ARTIST
            && self.own(record, field).is_empty()
            && !self.artist.is_empty()
            && !self.without[record.0 as usize]
    }
}

impl Source for Table {
    fn records(&self) -> u32 {
        u32::try_from(self.rows.len()).expect("a recording has few songs")
    }

    fn fields(&self) -> usize {
        COLUMNS
    }

    fn title(&self, field: FieldId) -> Cow<'_, str> {
        match field {
            START => tr_in!("place in a file", "Start"),
            END => tr_in!("place in a file", "End"),
            LENGTH => tr!("Length"),
            TITLE => Field::Title.display_name(),
            ARTIST => Field::Artist.display_name(),
            _ => unreachable!("a column of the subtracks"),
        }
        .into()
    }

    fn text(&self, record: RecordId, field: FieldId) -> Cow<'_, str> {
        if self.follows(record, field) {
            return self.artist.as_str().into();
        }
        self.own(record, field).into()
    }

    fn subdued(&self, record: RecordId, field: FieldId) -> bool {
        self.read_only_field(field) || self.follows(record, field)
    }

    fn inherited(&self, _record: RecordId, field: FieldId) -> Option<Cow<'_, str>> {
        (field == ARTIST).then(|| self.artist.as_str().into())
    }

    fn read_only_field(&self, field: FieldId) -> bool {
        [END, LENGTH].contains(&field)
    }

    fn editable(&self, cell: CellId) -> bool {
        !self.read_only_field(cell.field)
    }

    fn invalid_reason<'a>(
        &'a self,
        cell: CellId,
        text: &'a str,
        _edits: &dyn Fn(FieldId) -> Option<&'a str>,
    ) -> Option<&'static str> {
        (cell.field == START && read_place(text).is_none()).then(no_time)
    }

    fn width_sample(&self, field: FieldId) -> Option<&'static str> {
        [START, END, LENGTH]
            .contains(&field)
            .then_some("00:00:00.000")
    }
}
