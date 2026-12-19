//! Read tag values from the names of selected files.
use super::{Column, Records, records::field_id};
use crate::{
    grid::{FieldId, Grid},
    tags::Field,
};
use regex::Regex;
use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    rc::Rc,
};

/// Result of a conversion on selected records.
#[derive(Debug)]
pub struct Conversion {
    /// Cells changed in a single undo step.
    pub changed: usize,
    /// Files skipped, each with its reason among [`Records::issues`].
    pub skipped: usize,
}

/// Reason a pattern cannot be applied.
#[derive(Debug)]
pub enum PatternError {
    /// The grid does not contain file records.
    NoFolder,
    /// Missing closing percent sign.
    Unclosed,
    /// No field supplied.
    Empty,
    /// Unknown field name.
    Unknown(String),
    /// Duplicate field.
    Duplicate(String),
    /// The generated matcher could not be compiled.
    Matcher(regex::Error),
}

impl std::error::Error for PatternError {}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoFolder => f.write_str("Open a folder first"),
            Self::Unclosed => {
                f.write_str("Close each placeholder with % or use %% for a literal percent")
            }
            Self::Empty => f.write_str("Include at least one field placeholder"),
            Self::Unknown(key) => write!(f, "Unknown placeholder %{key}%"),
            Self::Duplicate(key) => write!(f, "Use %{key}% only once"),
            Self::Matcher(error) => error.fmt(f),
        }
    }
}

/// A pattern such as `%track% - %title%`, matched against a whole name.
struct Pattern {
    matcher: Regex,
    /// The field of each capture group, in order.
    fields: Vec<Field>,
}

fn placeholder(key: &str) -> Option<Field> {
    Some(match key {
        "title" => Field::Title,
        "artist" => Field::Artist,
        "album" => Field::Album,
        "albumartist" => Field::AlbumArtist,
        "track" => Field::TrackNumber,
        "tracktotal" => Field::TrackTotal,
        "disc" => Field::DiscNumber,
        "disctotal" => Field::DiscTotal,
        "date" => Field::Date,
        "genre" => Field::Genre,
        "composer" => Field::Composer,
        "comment" => Field::Comment,
        "titlesort" => Field::TitleSort,
        "artistsort" => Field::ArtistSort,
        "albumsort" => Field::AlbumSort,
        "albumartistsort" => Field::AlbumArtistSort,
        "composersort" => Field::ComposerSort,
        _ => return None,
    })
}

impl Pattern {
    fn parse(mut pattern: &str) -> Result<Self, PatternError> {
        let mut fields = Vec::new();
        let mut expression = String::from(r"(?s)\A");
        while let Some((text, rest)) = pattern.split_once('%') {
            expression.push_str(&regex::escape(text));
            let (key, rest) = rest.split_once('%').ok_or(PatternError::Unclosed)?;
            pattern = rest;
            if key.is_empty() {
                expression.push('%');
                continue;
            }
            let field = placeholder(key).ok_or_else(|| PatternError::Unknown(key.into()))?;
            if fields.contains(&field) {
                return Err(PatternError::Duplicate(key.into()));
            }
            fields.push(field);
            expression.push_str("(.+?)");
        }
        if fields.is_empty() {
            return Err(PatternError::Empty);
        }
        expression.push_str(&regex::escape(pattern));
        expression.push_str(r"\z");
        let matcher = Regex::new(&expression).map_err(PatternError::Matcher)?;
        Ok(Self { matcher, fields })
    }

    /// The value of each field, or `None` if the name does not match.
    fn values(&self, name: &str) -> Option<impl Iterator<Item = (FieldId, Rc<str>)>> {
        let captures = self.matcher.captures(name)?;
        Some(self.fields.iter().enumerate().map(move |(i, &field)| {
            let value = strip_zeros(field, &captures[i + 1]);
            (field_id(Column::Tag(field)), Rc::from(value))
        }))
    }
}

/// Drop the leading zeros of a track or disc number, keeping one digit.
fn strip_zeros(field: Field, value: &str) -> &str {
    let number = matches!(
        field,
        Field::TrackNumber | Field::TrackTotal | Field::DiscNumber | Field::DiscTotal
    );
    if !number || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return value;
    }
    match value.trim_start_matches('0') {
        "" => "0",
        digits => digits,
    }
}

/// Set tags from the name of each selected file, without its extension.
///
/// # Errors
/// Returns a pattern error for invalid patterns or a grid without file records.
pub fn tags_from_file_name(grid: &mut Grid, pattern: &str) -> Result<Conversion, PatternError> {
    let pattern = Pattern::parse(pattern)?;
    grid.source::<Records>().ok_or(PatternError::NoFolder)?;
    let mut skipped = HashMap::new();
    let changed = grid.edit_selected_rows(|grid, record, values: &mut BTreeMap<_, _>| {
        let Some(records) = grid.source::<Records>() else {
            return;
        };
        let path = records.path(record);
        let name = path.file_stem().and_then(|stem| stem.to_str());
        match name.map(|name| pattern.values(name)) {
            Some(Some(found)) => values.extend(found),
            Some(None) => {
                skipped.insert(record, "File name did not match pattern");
            }
            None => {
                skipped.insert(record, "File name is not valid UTF-8");
            }
        }
    });
    let count = skipped.len();
    // An update marks the sort order as out of date, so make none without a reason.
    if grid
        .source::<Records>()
        .is_some_and(|records| !records.same_notes(&skipped))
    {
        grid.update_source(|records: &mut Records| records.report_conversion(skipped));
    }
    Ok(Conversion {
        changed,
        skipped: count,
    })
}

#[test]
fn match_literals_and_non_greedy_fields() {
    use super::COLUMNS;

    let pattern = Pattern::parse("%artist% [%%] %title%").unwrap();
    let values: Vec<_> = pattern
        .values("A [%] B [%] C")
        .unwrap()
        .map(|(field, value)| (COLUMNS[field.0], value.to_string()))
        .collect();
    assert_eq!(
        values,
        [
            (Column::Tag(Field::Artist), "A".to_owned()),
            (Column::Tag(Field::Title), "B [%] C".to_owned()),
        ]
    );
    assert!(pattern.values("A % B").is_none());
    for bad in ["%unknown%", "%artist", "%%", "%title%%title%", "%track:2%"] {
        assert!(Pattern::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn numbers_lose_leading_zeros() {
    for (text, expected) in [("007", "7"), ("00", "0"), ("7a", "7a"), ("A07", "A07")] {
        assert_eq!(strip_zeros(Field::TrackNumber, text), expected);
    }
    assert_eq!(strip_zeros(Field::Title, "007"), "007");
}
