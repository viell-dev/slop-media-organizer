//! Dividing text into tag values at the user's request. Artists have their own rules, as the
//! words between their names are part of the credit.

use std::ops::Range;

use super::{
    Column, Records, SEPARATOR,
    splitting::{Protected, WholeNames},
};
use crate::{
    grid::{self, CellId, Grid},
    tags::{Field, ValueChange},
};

/// How a text is divided on request, independent of how text typed in a cell is read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rules {
    /// Each of these characters separates two values.
    pub separators: String,
    /// Split on CR, LF and CRLF.
    pub lines: bool,
    /// Split at real NUL characters, never at the symbol used to show them.
    pub nul: bool,
    /// Names that contain separators.
    pub whole: WholeNames,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            separators: ";/|".into(),
            lines: true,
            nul: true,
            whole: WholeNames::values(),
        }
    }
}

impl Rules {
    fn separates(&self, c: char) -> bool {
        match c {
            '\r' | '\n' => self.lines,
            '\0' => self.nul,
            _ => self.separators.contains(c),
        }
    }

    /// Keep existing boundaries. Only remove space and empty pieces where a split is made.
    fn propose(&self, before: &[String], protected: &Protected) -> Option<Vec<String>> {
        let mut values = Vec::new();
        for text in before {
            if !self.nul && text.contains('\0') {
                return None;
            }
            if !text.contains(|c| self.separates(c)) {
                values.push(text.clone());
                continue;
            }
            let start = values.len();
            let enclosed = enclosed(text);
            let ranges = protected.ranges(text);
            let mut ranges = ranges.iter().peekable();
            let mut from = 0;
            for (at, c) in text.char_indices().filter(|&(_, c)| self.separates(c)) {
                while ranges.next_if(|range| range.end <= at).is_some() {}
                let is_name = ranges.peek().is_some_and(|range| range.contains(&at));
                let is_enclosed =
                    !matches!(c, '\r' | '\n') && enclosed.iter().any(|range| range.contains(&at));
                if c != '\0' && (is_name || is_enclosed) {
                    continue;
                }
                let value = text[from..at].trim();
                if !value.is_empty() {
                    values.push(value.to_owned());
                }
                from = at + c.len_utf8();
            }
            let last = text[from..].trim();
            if !last.is_empty() {
                values.push(last.to_owned());
            }
            // A trailing slash, for instance, is no reason to change a name by itself.
            if values.len() < start + 2 && !text.contains('\0') {
                values.truncate(start);
                values.push(text.clone());
            }
        }
        Some(values)
    }
}

/// Where a text has something in parentheses, such as the instruments of `Nora Vale (guitar/bass)`.
/// These belong to the name before them.
fn enclosed(text: &str) -> Vec<Range<usize>> {
    let mut open = Vec::new();
    let mut enclosed = Vec::new();
    for (at, c) in text.char_indices() {
        match c {
            '(' => open.push(at),
            ')' => enclosed.extend(open.pop().map(|start| start..at)),
            _ => {}
        }
    }
    enclosed
}

/// Whether a tag often has several values and no commands of its own for that, as artists do. In a
/// title or the name of an album, a slash is part of the name.
#[must_use]
pub fn is_list(field: Field) -> bool {
    use crate::tags::TagGroup::{AcoustId, MusicBrainz};
    let is_id = matches!(field.group(), Some(MusicBrainz | AcoustId));
    is_id && field != Field::AcoustFingerprint
        || matches!(
            field,
            Field::Genre
                | Field::Grouping
                | Field::Mood
                | Field::Key
                | Field::Keywords
                | Field::Language
                | Field::Composer
                | Field::ComposerSort
                | Field::Lyricist
                | Field::Writer
                | Field::Arranger
                | Field::Performer
                | Field::Conductor
                | Field::Ensemble
                | Field::Producer
                | Field::Engineer
                | Field::Mixer
                | Field::DjMixer
                | Field::Remixer
                | Field::OriginalArtist
                | Field::OriginalLyricist
                | Field::Label
                | Field::LabelCode
                | Field::CatalogNumber
                | Field::Barcode
                | Field::Isrc
                | Field::ReleaseType
                | Field::ReleaseStatus
                | Field::ReleaseCountry
                | Field::Medium
                | Field::Custom(_)
        )
}

/// Give other cells of a column the value of this one, with its split or its separate values, as a
/// single undo step. Return the number changed. Those that cannot have it are left as they are, or get
/// what they can have of it, as [`same`] tells.
pub fn share(grid: &mut Grid, from: CellId, to: &[CellId]) -> usize {
    let text = grid.carried(from).into_owned();
    if text.is_empty() {
        return grid.empty(to);
    }
    let list = separated(grid, from);
    // The text alone would become other values there, such as one of which the text has a separator.
    let needs_list = |cell: &CellId| {
        let read = read(grid, *cell, &text);
        list.is_some() && read.is_some() && read != list
    };
    let (lists, texts): (Vec<_>, Vec<_>) = to.iter().partition(|cell| needs_list(cell));
    grid.in_one_step(|grid| {
        let changed = list.map_or(0, |list| apply(grid, &lists, &list));
        changed + grid.spread(&texts, &text)
    })
}

/// Whether two cells of a column have the same value, also with the same separate values.
#[must_use]
pub fn same(grid: &Grid, one: CellId, other: CellId) -> bool {
    let lists = || separated(grid, one).zip(separated(grid, other));
    grid.carried(one) == grid.carried(other) && lists().is_none_or(|(one, other)| one == other)
}

/// Whether a cell has what another one of its column gets with this text.
#[must_use]
pub fn has(grid: &Grid, cell: CellId, other: CellId, text: &str) -> bool {
    let lists = || read(grid, other, text).zip(separated(grid, cell));
    grid.carried(cell) == text && lists().is_none_or(|(one, other)| one == other)
}

/// The values that a text gives a cell of which the file can have several.
fn read(grid: &Grid, cell: CellId, text: &str) -> Option<Vec<String>> {
    let records = grid.source::<Records>()?;
    let field = tag(records, cell).filter(|field| separate(records, cell, *field))?;
    Some(records.values(cell.record, field, text))
}

/// The values of a cell if they are more than its text: the file can have several, or the user has
/// said where they end.
fn separated(grid: &Grid, cell: CellId) -> Option<Vec<String>> {
    let is_list = multiple(grid, cell) || grid.values_edit(cell).is_some();
    is_list.then(|| current(grid, cell)).flatten()
}

/// The tag of a cell that has a list of values, once its file is read.
fn tag(records: &Records, cell: CellId) -> Option<Field> {
    let Column::Tag(field) = records.columns().get(cell.field) else {
        return None;
    };
    let file = records.metadata(cell.record)?.in_file();
    (is_list(field) && field.has_text_column() && !file.lyrics(field)).then_some(field)
}

/// Whether the list editor can show the cell. It can handle NULs that a plain entry cannot
/// show, but only by splitting the actual stored values before passing them to GTK.
#[must_use]
pub fn available(grid: &Grid, cell: CellId) -> bool {
    let Some(records) = grid.source::<Records>() else {
        return false;
    };
    let Some(field) = tag(records, cell) else {
        return false;
    };
    grid.editable(cell)
        || (!records.is_song(cell.record)
            && (records.kept(cell.record).is_some()
                || records
                    .metadata(cell.record)
                    .is_some_and(|data| data.in_file().has_place(field))))
}

/// The values that a cell with a list has now.
pub(super) fn current(grid: &Grid, cell: CellId) -> Option<Vec<String>> {
    if !available(grid, cell) {
        return None;
    }
    let records = grid.source::<Records>()?;
    let field = tag(records, cell)?;
    if let Some(values) = grid.values_edit(cell) {
        return Some(values);
    }
    let text = grid.value(cell);
    if text.contains('␀') {
        let values = records.values_of(cell.record, field);
        if values.iter().any(|v| v.contains('\0')) {
            return Some(values);
        }
    }
    Some(records.values(cell.record, field, &text))
}

/// The list to open in the dialog. Show exactly what a previous list edit says.
#[must_use]
pub fn proposed(grid: &Grid, cell: CellId, rules: &Rules) -> Option<Vec<String>> {
    let before = current(grid, cell)?;
    if grid.values_edit(cell).is_some() {
        return Some(before);
    }
    rules.propose(&before, &Protected::new(&rules.whole))
}

fn separate(records: &Records, cell: CellId, field: Field) -> bool {
    !records.is_song(cell.record)
        && records.metadata(cell.record).is_some_and(|data| {
            let file = data.in_file();
            file.multiple(field) || (!file.has_place(field) && records.kept(cell.record).is_some())
        })
}

/// Whether this cell can store the values separately.
#[must_use]
pub fn multiple(grid: &Grid, cell: CellId) -> bool {
    let Some(records) = grid.source::<Records>() else {
        return false;
    };
    tag(records, cell).is_some_and(|field| separate(records, cell, field))
}

fn change(grid: &Grid, cell: CellId, values: &[String]) -> Option<(CellId, Option<Vec<String>>)> {
    let records = grid.source::<Records>()?;
    let field = tag(records, cell)?;
    if values.iter().any(|v| v.is_empty() || v.contains('\0')) || values == current(grid, cell)? {
        return None;
    }
    let original = records.values_of(cell.record, field);
    Some((cell, (values != original).then(|| values.to_vec())))
}

/// Apply one list to one or more target cells in a single undo step. An empty one leaves none of them
/// with a value, as [`Grid::empty`] does.
pub fn apply(grid: &mut Grid, cells: &[CellId], values: &[String]) -> usize {
    if values.is_empty() {
        return grid.empty(cells);
    }
    let edits = cells
        .iter()
        .filter_map(|&cell| change(grid, cell, values))
        .collect();
    grid.set_lists(edits)
}

/// Divide each selected value independently, keeping boundaries already in the file.
pub fn split_selected(grid: &mut Grid, rules: &Rules) -> usize {
    let protected = Protected::new(&rules.whole);
    let edits = grid
        .selected_cells()
        .filter_map(|cell| {
            let before = current(grid, cell)?;
            if !before
                .iter()
                .any(|text| text.contains(|c| rules.separates(c)))
            {
                return None;
            }
            let values = rules.propose(&before, &protected)?;
            if values.is_empty() || values == before {
                return None;
            }
            change(grid, cell, &values)
        })
        .collect();
    grid.set_lists(edits)
}

/// The values of an explicit list edit in a file or subtrack.
pub(super) fn edited(text: &str, multiple: impl FnOnce() -> bool) -> Option<Vec<String>> {
    let values = grid::list(text)?;
    if multiple() {
        Some(values.map(str::to_owned).collect())
    } else {
        Some(vec![values.collect::<Vec<_>>().join(SEPARATOR)])
    }
}

/// What Info says about a list in a field that can only take one value.
pub(super) fn joined(records: &Records, cell: CellId, text: &str) -> Option<ValueChange> {
    let values = grid::list(text)?;
    let field = tag(records, cell)?;
    if separate(records, cell, field) {
        return None;
    }
    let before: Vec<_> = values.map(str::to_owned).collect();
    (before.len() > 1).then(|| ValueChange {
        field,
        tag: records.columns().custom().display_name(field).to_owned(),
        after: vec![before.join(SEPARATOR)],
        before,
    })
}
