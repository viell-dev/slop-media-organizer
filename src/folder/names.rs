//! Read tag values from the names of files and of the folders they are in.

mod cleanup;

pub use cleanup::{Action, Rule, visible};

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsStr,
    fmt,
    path::{Component, Path},
    rc::Rc,
};

use regex::Regex;

use super::{Column, Records};
use crate::{
    grid::{CellId, Grid, RecordId},
    tags::{Custom, Field},
    tr,
};

/// How names are read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Options {
    /// The cleanup, in the order its rules apply.
    pub rules: Vec<Rule>,
    /// Whether names are cleaned up before the pattern sees them.
    pub cleanup: bool,
    /// Whether a pattern can start with the folders that a file is in.
    pub folders: bool,
    /// Whether values replace others. Without it they only fill empty cells, and not those that an
    /// unsaved edit has emptied.
    pub overwrite: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            rules: vec![Rule {
                enabled: true,
                action: Action::Replace,
                text: "_".into(),
                replacement: " ".into(),
            }],
            cleanup: true,
            folders: false,
            overwrite: false,
        }
    }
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
    /// A slash without a name on both sides.
    EmptyName,
    /// A slash, although only the name of the file is read.
    Folders,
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
        f.write_str(match self {
            Self::NoFolder => tr!("Open a folder first"),
            Self::Unclosed => tr!(
                // Translators: Keep % and %% as written. They are part of the pattern syntax.
                "Close each placeholder with % or use %% for a literal percent"
            ),
            Self::Empty => tr!("Include at least one tag placeholder"),
            Self::EmptyName => tr!("Put a name on both sides of each slash"),
            Self::Folders => tr!(
                // Translators: “Include parent folders” is the label of a checkbox.
                "A slash needs Include parent folders"
            ),
            Self::Unknown(key) => {
                return f.write_str(&tr!(
                    // Translators: {placeholder} includes the percent signs, for example %artist%.
                    "Unknown placeholder {placeholder}",
                    placeholder = format!("%{key}%")
                ));
            }
            Self::Duplicate(key) => {
                return f.write_str(&tr!(
                    // Translators: {placeholder} includes the percent signs, for example %artist%.
                    "Use {placeholder} only once",
                    placeholder = format!("%{key}%")
                ));
            }
            Self::Matcher(error) => return error.fmt(f),
        })
    }
}

/// A pattern such as `%album%/%track% - %title%`. Each name between the slashes is matched as a
/// whole against one name of the path.
#[derive(Debug)]
struct Pattern {
    /// A matcher for each name, from the outermost folder to the file.
    names: Vec<Regex>,
    /// The field of each capture group of all of them, in order.
    fields: Vec<Field>,
}

/// The built-in placeholders that are not called what the column is. The name of the column works
/// as well.
const SHORT: [(&str, Field); 3] = [
    ("tracktotal", Field::TrackTotal),
    ("disctotal", Field::DiscTotal),
    ("date", Field::ReleaseDate),
];

/// A name of a tag as it is written in a placeholder.
fn squashed(name: &str) -> String {
    let kept = name
        .chars()
        .filter(|character| !character.is_whitespace() && *character != '%');
    kept.collect::<String>().to_lowercase()
}

/// Each tag with its placeholder, in the user's order.
pub fn placeholders(custom: &Custom) -> impl Iterator<Item = (Field, String)> {
    let keys = keys(custom);
    custom.text_columns().filter_map(move |field| {
        let (_, key) = keys.iter().find(|(other, _)| *other == field)?;
        Some((field, format!("%{key}%")))
    })
}

/// Built-ins added after custom tags became available give way to existing placeholders.
/// The order in the settings has no bearing on which name gets a number.
fn yields_to_custom_tag(field: Field) -> bool {
    match field {
        Field::Custom(_) => false,
        Field::AlbumSubtitle | Field::AlbumVersion => true,
        _ => field >= Field::RecordingWebsite,
    }
}

/// The texts between the percent signs that stand for a tag, all different. That is its name, with
/// a number if another tag has that already. Keep established placeholders, including those
/// of custom tags, ahead of the newer built-ins. A tag with two has the one to show first.
fn keys(custom: &Custom) -> Vec<(Field, String)> {
    let short = SHORT.map(|(key, field)| (field, key.to_owned()));
    let mut fields: Vec<_> = custom
        .fields()
        .filter(|field| field.has_text_column())
        .collect();
    fields.sort_by_key(|&field| yields_to_custom_tag(field));
    let long = fields
        .into_iter()
        .map(|field| match squashed(custom.english_name(field)) {
            name if name.is_empty() => (field, "tag".to_owned()),
            name => (field, name),
        });
    let names: Vec<_> = short.into_iter().chain(long).collect();
    let all: HashSet<_> = names.iter().map(|(_, name)| name.clone()).collect();
    let mut used = HashSet::new();
    let unique = |(field, name): (Field, String)| {
        let key = if used.contains(&name) {
            let mut numbered = (2..).map(|number| format!("{name}{number}"));
            let free = numbered.find(|key| !used.contains(key) && !all.contains(key));
            free.expect("one of all numbers is free")
        } else {
            name
        };
        used.insert(key.clone());
        (field, key)
    };
    names.into_iter().map(unique).collect()
}

/// The tag that a placeholder is for. Upper case and spaces do not matter.
fn find(key: &str, custom: &Custom) -> Option<Field> {
    let key = squashed(key);
    let mut keys = keys(custom).into_iter();
    keys.find(|(field, other)| *other == key && !custom.hidden(*field))
        .map(|(field, _)| field)
}

impl Pattern {
    fn parse(mut pattern: &str, folders: bool, custom: &Custom) -> Result<Self, PatternError> {
        let mut fields = Vec::new();
        let mut names = vec![String::new()];
        loop {
            let (text, rest) = match pattern.split_once('%') {
                Some((text, rest)) => (text, Some(rest)),
                None => (pattern, None),
            };
            for (index, name) in text.split('/').enumerate() {
                if index > 0 {
                    names.push(String::new());
                }
                append(&mut names, &regex::escape(name));
            }
            let Some(rest) = rest else { break };
            let (key, rest) = rest.split_once('%').ok_or(PatternError::Unclosed)?;
            pattern = rest;
            if key.is_empty() {
                append(&mut names, "%");
                continue;
            }
            let field = find(key, custom).ok_or_else(|| PatternError::Unknown(key.into()))?;
            if fields.contains(&field) {
                return Err(PatternError::Duplicate(key.into()));
            }
            fields.push(field);
            append(&mut names, "(.+?)");
        }
        if fields.is_empty() {
            return Err(PatternError::Empty);
        }
        if names.len() > 1 && !folders {
            return Err(PatternError::Folders);
        }
        if names.iter().any(String::is_empty) {
            return Err(PatternError::EmptyName);
        }
        let names = names
            .into_iter()
            .map(|name| Regex::new(&format!(r"(?s)\A{name}\z")).map_err(PatternError::Matcher));
        Ok(Self {
            names: names.collect::<Result<_, _>>()?,
            fields,
        })
    }

    /// The value of each field, or `None` if a name does not match.
    fn values<'a>(&self, names: &'a [String]) -> Option<Vec<(Field, &'a str)>> {
        let mut texts = Vec::new();
        for (matcher, name) in self.names.iter().zip(names) {
            let captures = matcher.captures(name)?;
            let groups = captures.iter().skip(1).flatten();
            texts.extend(groups.map(|group| group.as_str()));
        }
        let fields = self.fields.iter().zip(texts);
        Some(
            fields
                .map(|(&field, text)| (field, strip_zeros(field, text)))
                .collect(),
        )
    }
}

/// Add to the last name.
fn append(names: &mut [String], expression: &str) {
    names
        .last_mut()
        .expect("there is a name")
        .push_str(expression);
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

/// Why a file is skipped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Skip {
    /// A name differs from the pattern.
    NoMatch,
    /// The pattern has more folders than the path.
    TooFewFolders,
    /// A name is not valid text.
    NotText,
    /// The tags of the file are not known yet.
    Loading,
    /// The file could not be read, which is an issue of its own.
    Unreadable,
    /// It is a song within a file.
    Song,
}

impl Skip {
    /// The reason, as a sentence without its full stop.
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::NoMatch => tr!("Name does not match pattern"),
            Self::TooFewFolders => tr!("File is in fewer folders than the pattern has"),
            Self::NotText => tr!("File name is not valid UTF-8"),
            Self::Loading => tr!("File has not been read yet"),
            Self::Unreadable => tr!("File could not be read"),
            Self::Song => tr!("A subtrack has no file name of its own"),
        }
    }
}

/// What happens to a value that was found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// The cell gets it.
    Change,
    /// The cell has it already.
    Same,
    /// The cell has another value, or was cleared, and keeps that.
    Keep,
    /// The tag of the file cannot store the field.
    NoPlace,
}

/// A value found in a name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Found {
    /// The tag it is for.
    pub field: Field,
    /// The value in the cell now.
    pub old: String,
    /// The value in the name.
    pub new: String,
    /// What happens to it.
    pub outcome: Outcome,
}

/// The names that a pattern is matched against, with slashes between them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Names {
    /// As they are, without the extension of the file.
    pub original: String,
    /// What the cleanup leaves of them.
    pub cleaned: String,
}

/// What was read from the path of one file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Reading {
    /// The names, as far as the path has them.
    pub names: Names,
    /// The values for each placeholder in order, or why there are none.
    pub found: Result<Vec<Found>, Skip>,
}

/// What a conversion does to the selected files.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Conversion {
    /// Cells changed in a single undo step.
    pub changed: usize,
    /// Cells that keep another value, as the options ask.
    pub kept: usize,
    /// Files skipped. All but those that could not be read have their reason among
    /// [`Records::issues`].
    pub skipped: usize,
}

impl Conversion {
    /// Count what happens to a file.
    pub fn add(&mut self, reading: &Reading) {
        let Ok(found) = &reading.found else {
            self.skipped += 1;
            return;
        };
        let count = |outcome| {
            found
                .iter()
                .filter(|value| value.outcome == outcome)
                .count()
        };
        self.changed += count(Outcome::Change);
        self.kept += count(Outcome::Keep);
    }
}

/// Reads tags from names. Looking at what it reads changes nothing.
#[derive(Debug)]
pub struct Reader {
    /// Without one, only the names are read.
    pattern: Option<Pattern>,
    options: Options,
}

impl Reader {
    /// Read the tags that a pattern has placeholders for, in a grid with file records.
    ///
    /// # Errors
    /// Returns a pattern error for invalid patterns or a grid without file records.
    pub fn new(grid: &Grid, pattern: &str, options: Options) -> Result<Self, PatternError> {
        let records = grid.source::<Records>().ok_or(PatternError::NoFolder)?;
        let pattern = Pattern::parse(pattern, options.folders, records.columns().custom())?;
        Ok(Self {
            pattern: Some(pattern),
            options,
        })
    }

    /// Read only the names of the files, for as long as there is no valid pattern.
    #[must_use]
    pub fn without_pattern(options: Options) -> Self {
        Self {
            pattern: None,
            options,
        }
    }

    /// The tags in the order the pattern has them.
    #[must_use]
    pub fn fields(&self) -> &[Field] {
        self.pattern.as_ref().map_or(&[], |pattern| &pattern.fields)
    }

    /// What the path of a valid record says and what becomes of that. Returns `None` in a grid
    /// without file records.
    #[must_use]
    pub fn read(&self, grid: &Grid, record: RecordId) -> Option<Reading> {
        let records = grid.source::<Records>()?;
        let path = records.path(record);
        let count = self
            .pattern
            .as_ref()
            .map_or(1, |pattern| pattern.names.len());
        let (names, text) = names(&path, count);
        let cleaned: Vec<_> = names.iter().map(|name| self.clean(name)).collect();
        let found = || {
            if records.is_song(record) {
                return Err(Skip::Song);
            }
            if !text {
                return Err(Skip::NotText);
            }
            let columns = records.columns();
            let pattern = self.pattern.as_ref();
            let values = match pattern {
                None => Vec::new(),
                Some(_) if cleaned.len() < count => return Err(Skip::TooFewFolders),
                Some(pattern) => pattern.values(&cleaned).ok_or(Skip::NoMatch)?,
            };
            records.known(record)?;
            let found = values.into_iter().filter_map(|(field, new)| {
                let cell = CellId {
                    record,
                    field: columns.field(Column::Tag(field))?,
                };
                let old = grid.value(cell);
                let free = grid.is_blank(cell) && !grid.is_pending(cell);
                let entered = grid.entered(cell, new);
                let outcome = if !grid.editable(cell) {
                    Outcome::NoPlace
                } else if entered.as_deref() == Some(&*old) {
                    Outcome::Same
                } else if entered.is_none() || !self.options.overwrite && !free {
                    Outcome::Keep
                } else {
                    Outcome::Change
                };
                Some(Found {
                    field,
                    old: old.into_owned(),
                    new: entered.unwrap_or_else(|| new.to_owned()),
                    outcome,
                })
            });
            Ok(found.collect())
        };
        Some(Reading {
            found: found(),
            names: Names {
                original: names.join("/"),
                cleaned: cleaned.join("/"),
            },
        })
    }

    fn clean(&self, name: &str) -> String {
        let rules = self.options.rules.iter().filter(|_| self.options.cleanup);
        rules.fold(name.to_owned(), |name, rule| rule.apply(name))
    }

    /// Set tags from the name of each of these files.
    pub fn apply(&self, grid: &mut Grid, records: &[RecordId]) -> Conversion {
        let mut result = Conversion::default();
        let mut skipped = HashMap::new();
        result.changed = grid.edit_records(records, |grid, record, values: &mut BTreeMap<_, _>| {
            let Some(reading) = self.read(grid, record) else {
                return;
            };
            result.add(&reading);
            let columns = grid.source::<Records>().map(Records::columns);
            match reading.found {
                Ok(found) => {
                    let changes = found.into_iter().filter(|f| f.outcome == Outcome::Change);
                    values.extend(changes.filter_map(|Found { field, new, .. }| {
                        Some((columns?.field(Column::Tag(field))?, Rc::from(new)))
                    }));
                }
                Err(Skip::Unreadable) => {}
                Err(skip) => {
                    skipped.insert(record, Cow::Borrowed(skip.reason()));
                }
            }
        });
        // An update marks the sort order as out of date, so make none without a reason.
        if grid
            .source::<Records>()
            .is_some_and(|records| !records.same_notes(&skipped))
        {
            grid.update_source(|records: &mut Records| records.report_skipped(skipped));
        }
        result
    }
}

/// The last names of a path, at most `count` of them, the last without its extension. Also returned
/// is whether all of them are valid text.
fn names(path: &Path, count: usize) -> (Vec<String>, bool) {
    let folders = path.parent().into_iter().flat_map(Path::components);
    let folders = folders.filter_map(|folder| match folder {
        Component::Normal(name) => Some(name),
        _ => None,
    });
    let names: Vec<&OsStr> = folders.chain(path.file_stem()).collect();
    let names = names[names.len().saturating_sub(count)..]
        .iter()
        .map(|name| name.to_string_lossy());
    let names: Vec<_> = names.collect();
    // Only text that was valid is borrowed as it is.
    let text = names.iter().all(|name| matches!(name, Cow::Borrowed(_)));
    (names.into_iter().map(Cow::into_owned).collect(), text)
}

#[cfg(test)]
mod tests;
