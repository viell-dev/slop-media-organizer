//! The tags with a list of values. Unlike the text between two artists, what is between two values
//! says nothing, so that files store them separately where they can.

use std::ops::Range;

use super::{
    Column, Records, SEPARATOR,
    splitting::{Guess, Origin, Protected, Splitter},
};
use crate::{
    grid::{self, CellId, Grid},
    tags::{Field, Split, ValueChange},
};

/// Where a text is divided on request, independent of how text typed in a cell is read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Separators {
    /// Each of these characters separates two values.
    pub characters: String,
    /// Split on CR, LF and CRLF.
    pub lines: bool,
    /// Split at real NUL characters, never at the symbol used to show them.
    pub nul: bool,
}

impl Default for Separators {
    fn default() -> Self {
        Self {
            characters: ";/|".into(),
            lines: true,
            nul: true,
        }
    }
}

impl Separators {
    fn is_one(&self, c: char) -> bool {
        match c {
            '\r' | '\n' => self.lines,
            '\0' => self.nul,
            _ => self.characters.contains(c),
        }
    }

    /// Whether a text has several values.
    pub(super) fn separates(&self, text: &str, whole: &Protected) -> bool {
        !self.places(text, whole).is_empty()
    }

    /// The values in a text without the space around them, or none if there are not several. A
    /// trailing slash, for instance, is no reason to change a name by itself.
    fn places(&self, text: &str, whole: &Protected) -> Vec<Range<usize>> {
        let mut places = Vec::new();
        if !text.contains(|c| self.is_one(c)) {
            return places;
        }
        let mut add = |range: Range<usize>| {
            let value = &text[range.clone()];
            let start = range.start + value.len() - value.trim_start().len();
            let length = value.trim().len();
            places.extend((length > 0).then_some(start..start + length));
        };
        let enclosed = enclosed(text);
        let names = whole.ranges(text);
        let mut names = names.iter().peekable();
        let mut from = 0;
        for (at, c) in text.char_indices().filter(|&(_, c)| self.is_one(c)) {
            while names.next_if(|range| range.end <= at).is_some() {}
            let is_name = names.peek().is_some_and(|range| range.contains(&at));
            let is_enclosed =
                !matches!(c, '\r' | '\n') && enclosed.iter().any(|range| range.contains(&at));
            if c != '\0' && (is_name || is_enclosed) {
                continue;
            }
            add(from..at);
            from = at + c.len_utf8();
        }
        add(from..text.len());
        if places.len() < 2 && !text.contains('\0') {
            places.clear();
        }
        places
    }

    /// Divide each value, and return them with what was between them, as the parts of a [`Split`].
    /// There is none if that would leave a value with a character that nobody can edit.
    fn divide(&self, values: &[String], whole: &Protected) -> Option<Vec<String>> {
        let mut parts = Vec::new();
        for text in values {
            let mut before = if parts.is_empty() { "" } else { SEPARATOR };
            if !self.nul && text.contains('\0') {
                return None;
            }
            let places = self.places(text, whole);
            if places.is_empty() && !text.contains('\0') {
                parts.extend([before.to_owned(), text.clone()]);
                continue;
            }
            let mut end = 0;
            for place in places {
                if end > 0 {
                    before = &text[end..place.start];
                }
                // No value can have this character once they are joined again.
                let before = if before.contains('\0') {
                    SEPARATOR
                } else {
                    before
                };
                parts.extend([before.to_owned(), text[place.clone()].to_owned()]);
                end = place.end;
            }
        }
        parts.push(String::new());
        Some(parts)
    }
}

/// The values among the parts of a split.
fn values_in(parts: &[String]) -> impl Iterator<Item = &String> {
    parts.iter().skip(1).step_by(2)
}

/// These values with the separator between them, as the parts of a [`Split`].
fn apart(values: &[String]) -> Vec<String> {
    let between = |index| if index == 0 { "" } else { SEPARATOR };
    let parts = values.iter().enumerate();
    let parts = parts.flat_map(|(index, value)| [between(index).to_owned(), value.clone()]);
    parts.chain([String::new()]).collect()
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

/// The values in a text that somebody has typed, with the separator between any two.
pub(super) fn typed(text: &str) -> Vec<String> {
    let enclosed = enclosed(text);
    let is_between = |at: &usize| !enclosed.iter().any(|range| range.contains(at));
    let ends = text.match_indices(SEPARATOR).map(|(at, _)| at);
    let mut from = 0;
    let mut values = Vec::new();
    for at in ends.filter(is_between).chain([text.len()]) {
        values.push(text[from..at].to_owned());
        from = at + SEPARATOR.len();
    }
    values
}

/// Whether a tag often has several values with nothing to say about what is between them, other than
/// artists. In a title or the name of an album, a slash is part of the name.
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
        let read = grid
            .source::<Records>()
            .and_then(|records| read(records, *cell, &text));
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
    let lists = || read(grid.source::<Records>()?, other, text).zip(separated(grid, cell));
    grid.carried(cell) == text && lists().is_none_or(|(one, other)| one == other)
}

/// The values that a text gives a cell of which the file can have several.
fn read(records: &Records, cell: CellId, text: &str) -> Option<Vec<String>> {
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

/// What the values of a valid cell with a list may be, the best guess first. There is none for
/// another cell, nor for a value with a character that nobody can edit and that is not to divide it.
pub(super) fn guesses(grid: &Grid, cell: CellId, splitter: &Splitter<'_>) -> Vec<Guess> {
    let Some(before) = current(grid, cell) else {
        return Vec::new();
    };
    let separators = &splitter.rules().separators;
    let Some(parts) = separators.divide(&before, splitter.whole()) else {
        return Vec::new();
    };
    let differs = !values_in(&parts).eq(&before);
    let divided = Guess {
        origin: Origin::Separators,
        parts,
    };
    let is_edited = grid.values_edit(cell).is_some();
    if before.len() < 2 && !is_edited {
        return vec![divided];
    }
    let as_it_is = Guess {
        origin: Origin::Values,
        parts: apart(&before),
    };
    // The user has already said where these end, also if it is a single value.
    let mut guesses = if is_edited {
        vec![as_it_is, divided]
    } else {
        vec![divided, as_it_is]
    };
    guesses.retain(|guess| differs || guess.origin == Origin::Values);
    guesses
}

/// The split of the text of a valid cell that has several values, as an artist would store it.
pub(super) fn split(grid: &Grid, cell: CellId) -> Option<String> {
    let records = grid.source::<Records>()?;
    let field = tag(records, cell)?;
    let values = grid
        .values_edit(cell)
        .unwrap_or_else(|| records.values(cell.record, field, &grid.value(cell)));
    if values.len() < 2 {
        return None;
    }
    let split = Split::stored(apart(&values).iter().map(String::as_str));
    // A value can have the mark of splits in it, or a character that the grid shows as another one.
    let fits = Split::new(&split).is_some_and(|split| split.is_of(&grid.value(cell)));
    fits.then_some(split)
}

/// Whether the file of a cell can store its values separately, or has no place for them so that the
/// library has them alone.
fn stored_separately(records: &Records, cell: CellId, field: Field) -> bool {
    !records.is_song(cell.record)
        && records.metadata(cell.record).is_some_and(|data| {
            let file = data.in_file();
            file.multiple(field) || (!file.has_place(field) && records.kept(cell.record).is_some())
        })
}

/// Whether a cell can have separate values, as the file or the library remembers them.
pub(super) fn separate(records: &Records, cell: CellId, field: Field) -> bool {
    let in_library = !records.is_song(cell.record) && records.kept(cell.record).is_some();
    in_library || stored_separately(records, cell, field)
}

/// Whether this cell can have separate values.
fn multiple(grid: &Grid, cell: CellId) -> bool {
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

/// Divide each value of the selected cells with a list, and return the number of cells changed.
pub(super) fn split_selected(grid: &mut Grid, splitter: &Splitter<'_>) -> usize {
    let separators = &splitter.rules().separators;
    let edits = grid
        .selected_cells()
        .filter_map(|cell| {
            let before = current(grid, cell)?;
            let is_divided = |text: &String| text.contains(|c| separators.is_one(c));
            if !before.iter().any(is_divided) {
                return None;
            }
            let parts = separators.divide(&before, splitter.whole())?;
            let values: Vec<_> = values_in(&parts).cloned().collect();
            if values.is_empty() {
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

/// What Info says about several values in a file that can only take one text.
pub(super) fn joined(records: &Records, cell: CellId, text: &str) -> Option<ValueChange> {
    let field = tag(records, cell)?;
    if stored_separately(records, cell, field) {
        return None;
    }
    let before: Vec<_> = match grid::list(text) {
        Some(values) => values.map(str::to_owned).collect(),
        None => records.values(cell.record, field, text),
    };
    (before.len() > 1).then(|| ValueChange {
        field,
        tag: records.columns().custom().display_name(field).to_owned(),
        after: vec![before.join(SEPARATOR)],
        before,
    })
}
