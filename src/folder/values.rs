//! Dividing text into tag values at the user's request. Artists have their own rules, as the
//! words between their names are part of the credit.

use super::{
    Column, Records, SEPARATOR,
    splitting::{Protected, WholeNames},
};
use crate::{
    grid::{self, CellId, Grid},
    tags::{Field, ValueChange},
};

/// Settings for Split Values, independent of how text typed in a cell is read.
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
            let ranges = protected.ranges(text);
            let mut ranges = ranges.iter().peekable();
            let mut from = 0;
            for (at, c) in text.char_indices().filter(|&(_, c)| self.separates(c)) {
                while ranges.next_if(|range| range.end <= at).is_some() {}
                if c != '\0' && ranges.peek().is_some_and(|range| range.contains(&at)) {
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

/// Text tags with independent values. Dates, numbers, web addresses and artist credits
/// have their own syntax, in which a slash can be part of a single value.
fn tag(records: &Records, cell: CellId) -> Option<Field> {
    use crate::tags::TagGroup;
    let Column::Tag(field) = records.columns().get(cell.field) else {
        return None;
    };
    if field.split().is_some()
        || field.is_date()
        || matches!(
            field.group(),
            Some(TagGroup::ReplayGain | TagGroup::Mp3Gain | TagGroup::Playback | TagGroup::Store)
        )
        || matches!(
            field,
            Field::Rating
                | Field::PlayCount
                | Field::Favorite
                | Field::Compilation
                | Field::Bpm
                | Field::RelativeVolume
                | Field::TrackNumber
                | Field::TrackTotal
                | Field::DiscNumber
                | Field::DiscTotal
                | Field::MovementNumber
                | Field::MovementTotal
                | Field::AcoustFingerprint
                | Field::Website
        )
        || !field.has_text_column()
    {
        return None;
    }
    let file = records.metadata(cell.record)?.in_file();
    (!file.lyrics(field)).then_some(field)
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

fn current(grid: &Grid, cell: CellId) -> Option<Vec<String>> {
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

/// Apply one list to one or more target cells in a single undo step.
pub fn apply(grid: &mut Grid, cells: &[CellId], values: &[String]) -> usize {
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
        tag: records.columns().custom().name(field).to_owned(),
        after: vec![before.join(SEPARATOR)],
        before,
    })
}
