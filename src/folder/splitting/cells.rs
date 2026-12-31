//! Splitting the texts in a grid with file records.

use std::borrow::Cow;

use super::Splitter;
use crate::{
    folder::{Column, Records, values},
    grid::{CellId, Grid},
    tags::{self, Field, Split},
};

/// What says where the names or values in a text are.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    /// The text is split like this.
    Split,
    /// The tag has separate values. What belongs between those of artists is not known.
    Values,
    /// Another program has stored the names by themselves.
    Names,
    /// The joiners in the text.
    Joiners,
    /// The characters that separate values.
    Separators,
}

/// The names or values that a text may have.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Guess {
    /// Where they are from.
    pub origin: Origin,
    /// The text around them and they themselves in turn, as those of a [`Split`].
    pub parts: Vec<String>,
}

impl Guess {
    fn new(origin: Origin, stored: &str) -> Option<Self> {
        let parts = Split::new(stored)?.parts().map(str::to_owned);
        let parts = parts.collect();
        Some(Self { origin, parts })
    }
}

/// What splitting the selected cells has done.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Outcome {
    /// Cells with artists that were split.
    pub artists: usize,
    /// Cells of other tags that were split.
    pub others: usize,
    /// Cells with separate artists, which need to be told what belongs between them.
    pub several: usize,
}

/// A cell with artists.
struct Cell<'a> {
    grid: &'a Grid,
    records: &'a Records,
    id: CellId,
    field: Field,
}

impl<'a> Cell<'a> {
    fn new(grid: &'a Grid, id: CellId) -> Option<Self> {
        let records = grid.source::<Records>()?;
        let Column::Tag(field) = records.columns().get(id.field) else {
            return None;
        };
        field.split()?;
        Some(Self {
            grid,
            records,
            id,
            field,
        })
    }

    fn text(&self) -> Cow<'a, str> {
        self.grid.value(self.id)
    }

    /// The values of the tag, if it has more than one.
    fn several(&self) -> Option<Vec<String>> {
        let (record, text) = (self.id.record, self.text());
        let values = self.records.values(record, self.field, &text);
        (self.grid.split(self.id).is_none() && values.len() > 1).then_some(values)
    }

    /// The split by the names that another program has stored. A single one in a longer text does
    /// not say that there are no others.
    fn by_names(&self) -> Option<String> {
        let record = Some(self.id.record).filter(|record| !self.records.is_song(*record))?;
        let data = self.records.metadata(record)?;
        let names = data.fields.get(&self.field.names()?)?;
        let split = tags::locate(&self.text(), names)?;
        let several = Split::new(&split)?.names().nth(1).is_some();
        several.then_some(split)
    }

    /// The split at joiners.
    fn by_joiners(&self, splitter: &Splitter<'_>) -> Option<String> {
        if self.field.sort_order_of().is_none() {
            return splitter.split(&self.text());
        }
        let names = self.beside()?.known(splitter)?;
        splitter.split_sort_order(&self.text(), Split::new(&names)?)
    }

    /// The cell with the names that this one has the sort order of.
    fn beside(&self) -> Option<Self> {
        let field = self.field.sort_order_of()?;
        let field = self.records.columns().field(Column::Tag(field))?;
        Self::new(self.grid, CellId { field, ..self.id })
    }

    /// The split that the cell has, or the best guess.
    fn known(&self, splitter: &Splitter<'_>) -> Option<String> {
        let split = self.grid.split(self.id).map(Cow::into_owned);
        split.or_else(|| self.guess(splitter))
    }

    /// The best guess for a text that is not split.
    fn guess(&self, splitter: &Splitter<'_>) -> Option<String> {
        if self.several().is_some() {
            return None;
        }
        self.by_names().or_else(|| self.by_joiners(splitter))
    }
}

/// Whether a valid cell can be split, into names or into values.
#[must_use]
pub fn can_split(grid: &Grid, cell: CellId) -> bool {
    grid.can_split(cell) || values::available(grid, cell)
}

/// The split of the text of a valid cell as it is stored, or as it would be for separate values.
/// There is none for a cell with a single name or value.
#[must_use]
pub fn split(grid: &Grid, cell: CellId) -> Option<Cow<'_, str>> {
    grid.split(cell)
        .or_else(|| values::split(grid, cell).map(Cow::Owned))
}

/// What the names or values in a valid cell may be, the best guess first. Without any joiner, the
/// last one is that the text is a single name. There are no guesses for a cell that cannot be split,
/// nor for one with a character that nobody can edit.
#[must_use]
pub fn guesses(grid: &Grid, cell: CellId, splitter: &Splitter<'_>) -> Vec<Guess> {
    let Some(cell) = Cell::new(grid, cell) else {
        return values::guesses(grid, cell, splitter);
    };
    let split = grid.split(cell.id);
    let split = split.and_then(|split| Guess::new(Origin::Split, &split));
    let values = cell.several().map(|values| {
        let parts = values.into_iter().flat_map(|value| [String::new(), value]);
        Guess {
            origin: Origin::Values,
            parts: parts.chain([String::new()]).collect(),
        }
    });
    let names = cell.by_names();
    let names = names.and_then(|names| Guess::new(Origin::Names, &names));
    let joiners = cell.by_joiners(splitter);
    let joiners = joiners.and_then(|split| Guess::new(Origin::Joiners, &split));
    let joiners = joiners.unwrap_or_else(|| Guess {
        origin: Origin::Joiners,
        parts: vec![String::new(), cell.text().into_owned(), String::new()],
    });
    let guesses = [split, values, names].into_iter().flatten();
    guesses.chain([joiners]).collect()
}

/// The names that the parts of a sort order are for.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Sorted {
    /// The names, or what they may be if the text is not split.
    pub names: Vec<String>,
    /// Whether they are only a guess. The tag is a single name then.
    pub guessed: bool,
}

/// The names that the parts of a valid cell with a sort order are for. Other cells have none.
#[must_use]
pub fn sorted_names(grid: &Grid, cell: CellId, splitter: &Splitter<'_>) -> Sorted {
    let cell = Cell::new(grid, cell).and_then(|cell| cell.beside());
    let Some(cell) = cell else {
        return Sorted::default();
    };
    let names = |names: Vec<String>| Sorted {
        names,
        guessed: false,
    };
    if let Some(values) = cell.several() {
        return names(values);
    }
    let split = cell.known(splitter);
    match split.as_deref().and_then(Split::new) {
        Some(split) => Sorted {
            guessed: grid.split(cell.id).is_none(),
            ..names(split.names().map(str::to_owned).collect())
        },
        None => names(vec![cell.text().into_owned()]),
    }
}

/// Split the selected cells by the best guess for each, in a single undo step. Artists that are split
/// already stay so.
pub fn split_selected(grid: &mut Grid, splitter: &Splitter<'_>) -> Outcome {
    let mut several = 0;
    grid.in_one_step(|grid| {
        let artists = grid.resplit_selected(|grid, cell| {
            let cell = Cell::new(grid, cell).filter(|cell| grid.split(cell.id).is_none())?;
            several += usize::from(cell.several().is_some());
            let split = cell.guess(splitter)?;
            let replaced = splitter.rules.replace.then(|| Split::new(&split));
            Some(match replaced.flatten() {
                Some(split) => splitter.replace(split),
                None => split,
            })
        });
        Outcome {
            artists,
            others: values::split_selected(grid, splitter),
            several,
        }
    })
}
