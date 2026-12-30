//! Column identities, headings and defaults shared by file lists and the tag editor.

use std::{borrow::Cow, rc::Rc};

use super::{Computed, ComputedId};
use crate::{
    grid::{FieldId, Part, Symbols},
    rename::outline,
    tags::{self, Custom, DatePart, Field},
    tr_in,
};

/// How the keys of computed columns start.
const COMPUTED: &str = "computed-";

/// What a column of [`Records`](super::Records) shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Column {
    /// The file name with its extension.
    FileName,
    /// An editable tag field.
    Tag(Field),
    /// A part of the date in a field, which edits that date.
    DatePart(Field, DatePart),
    /// The usual extension for what the file is, whatever it is named.
    Format,
    /// The duration in minutes and seconds.
    Duration,
    /// The audio bitrate in kilobits per second.
    Bitrate,
    /// The sample rate in hertz.
    SampleRate,
    /// The number of channels.
    Channels,
    /// The width and height of a video in pixels.
    Resolution,
    /// The file size in megabytes.
    Size,
    /// The containing folder, relative to the opened folder.
    Folder,
    /// The names of the tags whose values only the library has.
    Kept,
    /// A text of several values, as the [`Computed`] column with this ID says.
    Computed(ComputedId),
}

impl Column {
    /// Stable settings key, independent of the display title and source order.
    #[must_use]
    pub fn key(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Self::FileName => "file-name",
            Self::DatePart(date, part) => return part_key(date, part).into(),
            Self::Format => "format",
            Self::Duration => "duration",
            Self::Bitrate => "bitrate",
            Self::SampleRate => "sample-rate",
            Self::Channels => "channels",
            Self::Resolution => "resolution",
            Self::Size => "size",
            Self::Folder => "folder",
            Self::Kept => "only-in-library",
            Self::Computed(id) => return format!("{COMPUTED}{}", id.0).into(),
            Self::Tag(field) => return field.key(),
        })
    }

    /// Whether a [`key`](Self::key) is that of a computed column.
    #[must_use]
    pub fn is_computed(key: &str) -> bool {
        key.starts_with(COMPUTED)
    }

    /// Whether a song within a file shows here what the file has. `has` says whether the song has a
    /// value of its own for a tag.
    pub(crate) fn of_file(self, has: impl Fn(Field) -> bool) -> bool {
        match self.tag() {
            Some((field, _)) => !has(field),
            None => !matches!(self, Self::Duration | Self::Kept | Self::Computed(_)),
        }
    }

    /// The tag field that the column shows, with the part if it shows one of its date.
    pub(crate) const fn tag(self) -> Option<(Field, Option<DatePart>)> {
        match self {
            Self::Tag(field) => Some((field, None)),
            Self::DatePart(date, part) => Some((date, Some(part))),
            _ => None,
        }
    }
}

/// The stable key of the column for a part of a date.
fn part_key(date: Field, part: DatePart) -> String {
    let part = match part {
        DatePart::Year => "year",
        DatePart::Month => "month",
        DatePart::Day => "day",
    };
    format!("{}-{part}", date.key())
}

/// The columns every file list has, indexed by field ID. The parts of a date follow it. The
/// columns of the user's own come after all of these, as [`Columns`] describes.
pub static COLUMNS: std::sync::LazyLock<Vec<Column>> = std::sync::LazyLock::new(|| {
    let mut columns = vec![Column::FileName];
    for field in Field::ALL.into_iter().filter(|field| field.has_column()) {
        columns.push(Column::Tag(field));
        if field.is_date() {
            columns.extend(DatePart::ALL.map(|part| Column::DatePart(field, part)));
        }
    }
    let rest = [
        Column::Format,
        Column::Duration,
        Column::Bitrate,
        Column::SampleRate,
        Column::Channels,
        Column::Resolution,
        Column::Size,
        Column::Folder,
        Column::Kept,
    ];
    columns.extend(rest);
    columns
});

/// The columns of a file list: [`COLUMNS`], then one for each custom tag in the order the tags
/// were created, and then the computed ones, if the list has any.
#[derive(Clone, Debug, Default)]
pub struct Columns {
    custom: Custom,
    computed: Rc<[Computed]>,
}

impl From<Custom> for Columns {
    fn from(custom: Custom) -> Self {
        Self::new(custom)
    }
}

impl Columns {
    /// The columns for a set of custom tags.
    #[must_use]
    pub fn new(custom: Custom) -> Self {
        Self {
            custom,
            computed: Rc::default(),
        }
    }

    /// The same columns with these computed ones instead of those that there were.
    #[must_use]
    pub fn with_computed(self, computed: Rc<[Computed]>) -> Self {
        Self { computed, ..self }
    }

    /// The custom tags that have columns.
    #[must_use]
    pub fn custom(&self) -> &Custom {
        &self.custom
    }

    /// The number of columns.
    #[must_use]
    pub fn count(&self) -> usize {
        COLUMNS.len() + self.custom.len() + self.computed.len()
    }

    /// The computed column that a valid field shows, if it is one.
    #[must_use]
    pub fn computed(&self, field: FieldId) -> Option<&Computed> {
        self.computed
            .get(field.0.checked_sub(COLUMNS.len() + self.custom.len())?)
    }

    /// What a valid field shows.
    ///
    /// # Panics
    ///
    /// Panics if the field is not one of the columns.
    #[must_use]
    pub fn get(&self, field: FieldId) -> Column {
        if let Some(column) = COLUMNS.get(field.0) {
            return *column;
        }
        if let Some(tag) = self.custom.at(field.0 - COLUMNS.len()) {
            return Column::Tag(Field::Custom(tag.id));
        }
        let computed = self.computed(field).expect("a field of the columns");
        Column::Computed(computed.id)
    }

    /// The field that shows a column, if there is one.
    #[must_use]
    pub fn field(&self, column: Column) -> Option<FieldId> {
        let place = match column {
            Column::Tag(Field::Custom(id)) => COLUMNS.len() + self.custom.position(id)?,
            Column::Computed(id) => {
                let place = self
                    .computed
                    .iter()
                    .position(|computed| computed.id == id)?;
                COLUMNS.len() + self.custom.len() + place
            }
            _ => COLUMNS.iter().position(|c| *c == column)?,
        };
        Some(FieldId(place))
    }

    /// The heading of a valid field.
    #[must_use]
    pub fn title(&self, field: FieldId) -> Cow<'_, str> {
        match self.get(field) {
            Column::Tag(Field::Custom(id)) => self
                .custom
                .get(id)
                .map_or(Cow::Borrowed(""), |tag| Cow::Borrowed(tag.name.as_str())),
            Column::Computed(_) => self
                .computed(field)
                .map_or("", Computed::display_name)
                .into(),
            column => column_title(column).into(),
        }
    }

    /// What a computed field is made of, as text.
    pub(crate) fn formula(&self, field: FieldId) -> Option<Cow<'_, str>> {
        let parts = &self.computed(field)?.parts;
        Some(outline(parts, &self.custom).into())
    }

    pub(crate) fn available(&self, field: FieldId) -> bool {
        self.get(field)
            .tag()
            .is_none_or(|(tag, _)| !self.custom.hidden(tag))
    }

    /// Whether a valid field is shown until the user chooses otherwise.
    #[must_use]
    pub fn shown_by_default(&self, field: FieldId) -> bool {
        match self.get(field) {
            Column::Tag(field) => field.shown_by_default(),
            Column::DatePart(..) | Column::Kept | Column::Computed(_) => false,
            _ => true,
        }
    }

    /// What a list draws the texts of a valid field as, if it has symbols for them.
    #[must_use]
    pub(crate) fn symbols(&self, field: FieldId) -> Option<Symbols> {
        match self.get(field) {
            Column::Tag(Field::Pictures) => Some(Symbols::Picture),
            Column::Tag(Field::Favorite) => Some(Symbols::Heart),
            Column::Tag(Field::Rating) => Some(Symbols::Stars),
            _ => None,
        }
    }

    /// Whether a valid field has texts with many lines.
    pub(crate) fn has_lines(&self, field: FieldId) -> bool {
        matches!(self.get(field), Column::Tag(Field::Lyrics))
    }

    /// Whether a valid field has decimal numbers.
    pub(crate) fn decimal(&self, field: FieldId) -> bool {
        matches!(self.get(field), Column::Tag(Field::Rating))
    }

    /// The longest usual text of a valid field whose texts are all short.
    #[must_use]
    pub fn width_sample(&self, field: FieldId) -> Option<&'static str> {
        match self.get(field) {
            Column::Duration => Some("999:99"),
            Column::Tag(Field::TrackNumber | Field::TrackTotal) => Some("999"),
            Column::Tag(Field::DiscNumber | Field::DiscTotal) => Some("99"),
            Column::Tag(
                Field::ReplayGainTrackGain
                | Field::ReplayGainAlbumGain
                | Field::ReplayGainTrackRange
                | Field::ReplayGainAlbumRange,
            ) => Some("-99.99 dB"),
            Column::Tag(Field::ReplayGainTrackPeak | Field::ReplayGainAlbumPeak) => {
                Some("0.000000")
            }
            Column::Tag(Field::Rating) => Some("0.000"),
            Column::Tag(date) if date.is_date() => Some("0000-00-00"),
            Column::DatePart(_, DatePart::Year) => Some("0000"),
            Column::DatePart(..) => Some("00"),
            _ => None,
        }
    }

    /// What a valid field shows a part of, if it does. That of a date leaves out the parts after
    /// one that is not known. A rating is whole, but is entered in other ways than it is kept.
    ///
    /// # Panics
    ///
    /// Panics for an invalid field or if a date part has no corresponding date column.
    #[must_use]
    pub fn part(&self, field: FieldId) -> Option<Part> {
        match self.get(field) {
            Column::DatePart(date, part) => Some(Part {
                whole: self.field(Column::Tag(date)).expect("known column"),
                read: part.read(),
                write: part.write(),
            }),
            Column::Tag(date) if date.is_date() => Some(Part {
                whole: field,
                read: |date| Some(tags::shown_date(date)),
                write: tags::replace_date,
            }),
            Column::Tag(Field::Rating) => Some(Part {
                whole: field,
                read: |rating| Some(rating),
                write: tags::enter_rating,
            }),
            _ => None,
        }
    }

    /// Change to the columns for another set of custom tags. Returns where each previous field is
    /// now, or `None` for the column of a tag that set lacks.
    pub fn set_custom(&mut self, custom: &Custom) -> Vec<Option<FieldId>> {
        self.change(Self::new(custom.clone()).with_computed(Rc::clone(&self.computed)))
    }

    /// Change to other computed columns, and return the same as [`set_custom`](Self::set_custom).
    pub fn set_computed(&mut self, computed: &Rc<[Computed]>) -> Vec<Option<FieldId>> {
        self.change(self.clone().with_computed(Rc::clone(computed)))
    }

    fn change(&mut self, columns: Self) -> Vec<Option<FieldId>> {
        let old = std::mem::replace(self, columns);
        (0..old.count())
            .map(|index| self.field(old.get(FieldId(index))))
            .collect()
    }
}

/// The heading of a file column. Those of the user's own columns are their names, which
/// [`Columns::title`] knows.
pub(crate) fn column_title(column: Column) -> &'static str {
    match column {
        Column::FileName => tr_in!("file column", "File name"),
        Column::Tag(field) => field.display_name(),
        Column::DatePart(date, part) => date.display_part_name(part),
        Column::Format => tr_in!("file column", "File format"),
        Column::Duration => tr_in!("file column", "Duration"),
        Column::Bitrate => tr_in!("file column", "Bitrate"),
        Column::SampleRate => tr_in!("file column", "Sample rate"),
        Column::Channels => tr_in!("file column", "Channels"),
        Column::Resolution => tr_in!("file column", "Resolution"),
        Column::Size => tr_in!("file column", "Size"),
        Column::Folder => tr_in!("file column", "Folder"),
        Column::Kept => tr_in!("file column", "Only in the library"),
        Column::Computed(_) => "",
    }
}
