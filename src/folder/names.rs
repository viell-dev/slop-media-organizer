//! Convert selected file names and tags using the current grid values.
use super::{
    COLUMNS, Column, Records,
    records::{field_id, forbidden},
};
use crate::{
    grid::{CellId, FieldId, Grid},
    tags::Field,
};
use regex::Regex;
use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    num::NonZeroUsize,
    path::Path,
    rc::Rc,
};

/// Result of a conversion on selected records.
#[derive(Debug)]
pub struct Conversion {
    /// Cells changed in a single undo step.
    pub changed: usize,
    /// Files skipped with an explanation in Status.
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
    /// Padding requested outside numeric template fields.
    Padding,
    /// Invalid minimum digit count.
    Width,
    /// Unknown field name.
    Unknown(String),
    /// Duplicate field in an import pattern.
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
            Self::Padding => {
                f.write_str("Padding is only available for number fields in file name templates")
            }
            Self::Width => f.write_str("Use a width from 1 to 20"),
            Self::Unknown(key) => write!(f, "Unknown placeholder %{key}%"),
            Self::Duplicate(key) => write!(f, "Use %{key}% only once when matching names"),
            Self::Matcher(error) => error.fmt(f),
        }
    }
}

enum Part<'a> {
    Text(&'a str),
    Value(FieldId, Option<NonZeroUsize>),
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

fn parse(mut pattern: &str, importing: bool) -> Result<Vec<Part<'_>>, PatternError> {
    let mut parts = Vec::new();
    let mut fields = Vec::new();
    while let Some((text, rest)) = pattern.split_once('%') {
        parts.push(Part::Text(text));
        let (key, rest) = rest.split_once('%').ok_or(PatternError::Unclosed)?;
        pattern = rest;
        if key.is_empty() {
            parts.push(Part::Text("%"));
            continue;
        }
        let (key, width) = if let Some((key, width)) = key.split_once(':') {
            if importing || !matches!(key, "track" | "disc" | "tracktotal" | "disctotal") {
                return Err(PatternError::Padding);
            }
            (
                key,
                Some(
                    width
                        .parse::<NonZeroUsize>()
                        .ok()
                        .filter(|n| n.get() <= 20)
                        .ok_or(PatternError::Width)?,
                ),
            )
        } else {
            (key, None)
        };
        let field = placeholder(key).ok_or_else(|| PatternError::Unknown(key.into()))?;
        if importing && fields.contains(&field) {
            return Err(PatternError::Duplicate(key.into()));
        }
        fields.push(field);
        parts.push(Part::Value(field_id(Column::Tag(field)), width));
    }
    if fields.is_empty() {
        return Err(PatternError::Empty);
    }
    parts.push(Part::Text(pattern));
    Ok(parts)
}

fn matcher(parts: &[Part]) -> Result<Regex, PatternError> {
    let mut expression = String::from(r"(?s)\A");
    for part in parts {
        match part {
            Part::Value(..) => expression.push_str("(.+?)"),
            Part::Text(text) => expression.push_str(&regex::escape(text)),
        }
    }
    expression.push_str(r"\z");
    Regex::new(&expression).map_err(PatternError::Matcher)
}

fn expand<'a>(
    parts: &[Part],
    value: impl Fn(FieldId) -> std::borrow::Cow<'a, str>,
) -> Option<String> {
    let mut populated = false;
    let mut name = String::new();
    for part in parts {
        match part {
            Part::Text(text) => name.push_str(text),
            Part::Value(field, width) => {
                let text = value(*field);
                if text.is_empty() {
                    continue;
                }
                populated = true;
                if let Some(width) = width
                    && text.bytes().all(|b| b.is_ascii_digit())
                {
                    name.extend(std::iter::repeat_n(
                        '0',
                        width.get().saturating_sub(text.len()),
                    ));
                }
                name.push_str(&text);
            }
        }
    }
    if !populated {
        return None;
    }
    let end = name.trim_end_matches(['.', ' ']).len();
    name.replace_range(end.., &"_".repeat(name.len() - end));
    Some(name.replace(forbidden, "_"))
}

type Values = BTreeMap<FieldId, Rc<str>>;

/// Extract tags from the whole stem of each selected file.
///
/// # Errors
/// Returns a pattern error for invalid matchers or a grid without file records.
pub fn tags_from_file_name(grid: &mut Grid, pattern: &str) -> Result<Conversion, PatternError> {
    let parts = parse(pattern, true)?;
    let regex = matcher(&parts)?;
    convert(grid, |_, _, path, values| {
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let captures = regex
            .captures(stem)
            .ok_or("File name did not match pattern")?;
        import_fields(&parts, &captures, values);
        Ok(())
    })
}

/// Build file names from the current tag cells of selected records.
///
/// # Errors
/// Returns a pattern error for invalid templates or a grid without file records.
pub fn file_name_from_tags(grid: &mut Grid, pattern: &str) -> Result<Conversion, PatternError> {
    let parts = parse(pattern, false)?;
    convert(grid, |grid, name, path, values| {
        let stem = expand(&parts, |field| grid.value(CellId { field, ..name }))
            .ok_or("All template fields are empty")?;
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .ok_or("File has no extension")?;
        let target = format!("{stem}.{ext}");
        if let Some(reason) = grid.invalid_value(name, &target) {
            return Err(reason);
        }
        values.insert(name.field, Rc::from(target));
        Ok(())
    })
}

fn convert(
    grid: &mut Grid,
    mut compute: impl FnMut(&Grid, CellId, &Path, &mut Values) -> Result<(), &'static str>,
) -> Result<Conversion, PatternError> {
    grid.source::<Records>().ok_or(PatternError::NoFolder)?;
    let mut notes = HashMap::new();
    let field = field_id(Column::FileName);
    let changed = grid.edit_selected_rows(|grid, record, values| {
        let name = CellId { record, field };
        if !grid.editable(name) {
            notes.insert(record, "File name unavailable");
        } else if let Err(reason) =
            compute(grid, name, Path::new(grid.value(name).as_ref()), values)
        {
            notes.insert(record, reason);
        }
    });
    let skipped = notes.len();
    if grid
        .source::<Records>()
        .is_some_and(|records| !records.same_notes(&notes))
    {
        grid.update_source(|records: &mut Records| records.report_conversion(notes));
    }
    Ok(Conversion { changed, skipped })
}

fn import_fields(parts: &[Part], captures: &regex::Captures, values: &mut Values) {
    let fields = parts.iter().filter_map(|part| match part {
        Part::Value(id, _) => Some(*id),
        Part::Text(_) => None,
    });
    for (i, field) in fields.enumerate() {
        let mut value = &captures[i + 1];
        if matches!(
            COLUMNS[field.0],
            Column::Tag(
                Field::TrackNumber | Field::DiscNumber | Field::TrackTotal | Field::DiscTotal
            )
        ) && value.bytes().all(|b| b.is_ascii_digit())
        {
            value = value.trim_start_matches('0');
            if value.is_empty() {
                value = "0";
            }
        }
        values.insert(field, Rc::from(value));
    }
}

#[test]
fn match_literals_and_non_greedy_fields() {
    let parts = parse("%artist% [%%] %title%", true).unwrap();
    let re = matcher(&parts).unwrap();
    let hits = re.captures("A [%] B [%] C").unwrap();
    assert_eq!((&hits[1], &hits[2]), ("A", "B [%] C"));
    assert!(!re.is_match("A % B"));
    for bad in ["%unknown%", "%artist", "%%", "%title%%title%", "%track:2%"] {
        assert!(parse(bad, true).is_err());
    }
}

#[test]
fn pad_numbers_and_sanitize() {
    let parts = parse("%track:2% %% %artist%.. ", false).unwrap();
    assert_eq!(
        expand(&parts, |id| {
            if id == field_id(Column::Tag(Field::TrackNumber)) {
                "7".into()
            } else {
                "A; B/?:".into()
            }
        })
        .unwrap(),
        "07 % A; B______"
    );
    for bad in ["%track:0%", "%track:200%"] {
        assert!(matches!(parse(bad, false), Err(PatternError::Width)));
    }
}

#[test]
fn sanitize_dot_stems() {
    let parts = parse("%title%", false).unwrap();
    for (stem, expected) in [(".", "_"), ("..", "__")] {
        assert_eq!(expand(&parts, |_| stem.into()).unwrap(), expected);
    }
}
