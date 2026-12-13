use std::{path::Path, rc::Rc};

use regex::Regex;

use super::{CellId, Command, FieldId, Grid, RecordId};
use crate::{
    folder::{COLUMNS, Column, Records, forbidden},
    tags::Field,
};

enum Part<'a> {
    Text(&'a str),
    Value(FieldId, usize),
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

fn parse(mut pattern: &str, importing: bool) -> Result<Vec<Part<'_>>, String> {
    let mut parts = Vec::new();
    let mut fields = Vec::new();
    while let Some((text, rest)) = pattern.split_once('%') {
        parts.push(Part::Text(text));
        let (key, rest) = rest
            .split_once('%')
            .ok_or("Close each placeholder with % or use %% for a literal percent")?;
        pattern = rest;
        if key.is_empty() {
            parts.push(Part::Text("%"));
            continue;
        }
        let (key, width) = if let Some((key, width)) = key.split_once(':') {
            if importing || !matches!(key, "track" | "disc" | "tracktotal" | "disctotal") {
                return Err(
                    "Padding is only available for number fields in file name templates".into(),
                );
            }
            (
                key,
                width
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=20).contains(n))
                    .ok_or("Use a width from 1 to 20")?,
            )
        } else {
            (key, 0)
        };
        let field = placeholder(key).ok_or_else(|| format!("Unknown placeholder %{key}%"))?;
        if importing && fields.contains(&field) {
            return Err(format!("Use %{key}% only once when matching names"));
        }
        fields.push(field);
        let id = COLUMNS
            .iter()
            .position(|c| *c == Column::Tag(field))
            .expect("tag column");
        parts.push(Part::Value(FieldId(id), width));
    }
    if fields.is_empty() {
        return Err("Include at least one field placeholder".into());
    }
    parts.push(Part::Text(pattern));
    Ok(parts)
}

fn matcher(parts: &[Part]) -> Result<Regex, String> {
    let mut expression = String::from(r"(?s)\A");
    for part in parts {
        match part {
            Part::Value(..) => expression.push_str("(.+?)"),
            Part::Text(text) => expression.push_str(&regex::escape(text)),
        }
    }
    expression.push_str(r"\z");
    Regex::new(&expression).map_err(|error| error.to_string())
}

fn expand<'a>(parts: &[Part], value: impl Fn(FieldId) -> std::borrow::Cow<'a, str>) -> String {
    let mut name = String::new();
    for part in parts {
        match part {
            Part::Text(text) => name.push_str(text),
            Part::Value(field, width) => {
                let text = value(*field);
                if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
                    name.extend(std::iter::repeat_n('0', width.saturating_sub(text.len())));
                }
                name.push_str(&text);
            }
        }
    }
    let end = name.trim_end_matches(['.', ' ']).len();
    if !matches!(name.as_str(), "." | "..") {
        name.replace_range(end.., &"_".repeat(name.len() - end));
    }
    name.replace(forbidden, "_")
}

impl Grid {
    /// Apply a pattern to selected file rows. Return changed cells and the number of skipped rows.
    ///
    /// # Errors
    /// Invalid patterns and grids without file records cannot be converted.
    pub fn convert_names(
        &mut self,
        pattern: &str,
        from_name: bool,
    ) -> Result<(usize, usize), String> {
        if self.source::<Records>().is_none() {
            return Err("Open a folder first".into());
        }
        let parts = parse(pattern, from_name)?;
        let regex = from_name.then(|| matcher(&parts)).transpose()?;
        let mut command = Command::new();
        let mut skipped = std::collections::HashMap::new();
        for row in self.selected_rows().into_iter().flatten() {
            let record = self.order.record(row);
            let name = CellId {
                record,
                field: FieldId(0),
            };
            let current = self.value(name).into_owned();
            let path = Path::new(&current);
            if !self.editable(name) {
                skipped.insert(record, "File name unavailable");
                continue;
            }
            if let Some(regex) = &regex {
                let stem = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();
                if let Some(captures) = regex.captures(stem) {
                    self.import_fields(record, &parts, &captures, &mut command);
                } else {
                    skipped.insert(record, "File name did not match pattern");
                }
            } else {
                let stem = expand(&parts, |field| self.value(CellId { record, field }));
                let ext = path.extension().unwrap_or_default().to_string_lossy();
                let target = format!("{stem}.{ext}");
                if let Some(error) = self.invalid_value(name, &target) {
                    skipped.insert(record, error);
                } else {
                    self.change(&mut command, name, Rc::from(target));
                }
            }
        }
        let count = skipped.len();
        self.update_source(|records: &mut Records| records.report_conversion(skipped));
        Ok((self.record(command), count))
    }

    fn import_fields(
        &mut self,
        record: RecordId,
        parts: &[Part],
        captures: &regex::Captures,
        command: &mut Command,
    ) {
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
            self.change(command, CellId { record, field }, Rc::from(value));
        }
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
        expand(&parts, |id| if id == FieldId(5) {
            "7".into()
        } else {
            "A; B/?:".into()
        }),
        "07 % A; B______"
    );
    assert!(parse("%track:200%", false).is_err());
}
