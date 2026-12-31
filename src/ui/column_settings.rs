//! Which columns a table shows, in which order and how wide, and the files that keep that and the
//! user's own presets.

mod tables;
#[cfg(test)]
mod tests;
mod views;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gtk::glib;
use media_organizer::{
    folder::Column,
    grid::{FieldId, Grid},
    library::LibraryId,
    tags::Field,
};

use self::{tables::BUILT_IN, views::groups};
pub(super) use self::{
    tables::Table,
    views::{Current, FileLayouts, FileView},
};
use super::{
    key_file,
    presets::{self, Presets},
};

pub(super) const MIN_WIDTH: i32 = 24;
pub(super) const MAX_WIDTH: i32 = 1000;

/// The group with the chosen preset, and what differs from it.
const LAYOUT: &str = "Layout";
/// The group with the widths that differ from the first ones.
const WIDTHS: &str = "Widths";

/// Tags of earlier builds that others have taken in.
const MERGED: [(&str, Field); 3] = [
    ("r128-track-gain", Field::ReplayGainTrackGain),
    ("r128-album-gain", Field::ReplayGainAlbumGain),
    ("date", Field::ReleaseDate),
];

/// The columns of the date in earlier builds, each with the one of the release date that has taken
/// it in.
const DATES: [(&str, &str); 4] = [
    ("date", "release-date"),
    ("year", "release-date-year"),
    ("month", "release-date-month"),
    ("day", "release-date-day"),
];

/// The tag that now holds a value chosen for search or a column in an earlier build.
pub(super) fn saved_tag(key: &str) -> Option<Field> {
    MERGED
        .into_iter()
        .find_map(|(old, field)| (old == key).then_some(field))
        .or_else(|| Field::from_key(key))
}

/// The tags with a column in the file of an earlier build, from before tags could be hidden in
/// general. An index from then keeps them visible. The layout itself starts over.
pub(super) fn visible_tags(path: &Path) -> Vec<Field> {
    let file = key_file::read(path);
    let Ok(order) = file.string("Columns", "order") else {
        return Vec::new();
    };
    order
        .split(',')
        .filter(|key| file.boolean(key, "visible").unwrap_or(false))
        .filter_map(saved_tag)
        .collect()
}

/// The columns that a table shows and their order, by the keys of the fields.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Arrangement {
    /// Each column with whether it is shown.
    columns: Vec<(String, bool)>,
    /// Whether columns that are not listed, such as those of new custom tags, are shown if the grid
    /// usually shows them.
    others: bool,
}

impl Arrangement {
    /// What `grid` shows now.
    pub(super) fn of(grid: &Grid) -> Self {
        let columns = grid
            .column_layout()
            .filter_map(|(field, shown)| Some((grid.field_key(field)?.into_owned(), shown)));
        Self {
            columns: columns.collect(),
            others: true,
        }
    }

    /// The same with the computed columns that `former` also has, each after the column that it is
    /// after there.
    pub(super) fn with_computed_of(mut self, former: &Self) -> Self {
        for (index, column) in former.columns.iter().enumerate() {
            let place = |key: &str| self.columns.iter().position(|(known, _)| known == key);
            if !Column::is_computed(&column.0) || place(&column.0).is_some() {
                continue;
            }
            let mut before = former.columns[..index].iter().rev();
            let before = before.find_map(|(key, _)| place(key));
            self.columns
                .insert(before.map_or(0, |before| before + 1), column.clone());
        }
        self
    }

    /// The layout for all fields of `grid`. A column that it lacks is left out, such as that of a
    /// custom tag that has since been removed.
    pub(super) fn layout(&self, grid: &Grid) -> Vec<(FieldId, bool)> {
        let fields = fields(grid);
        let known = self
            .columns
            .iter()
            .filter_map(|(key, shown)| Some((*fields.get(key)?, *shown)));
        grid.complete_layout(known, self.others)
    }

    fn load(file: &glib::KeyFile, group: &str) -> Option<Self> {
        let order = file.string(group, "order").ok()?;
        let shown = file.string(group, "shown").ok()?;
        // If both columns are there that are one by now, it is where the first was, and shown if
        // either was.
        let now = |key| {
            let mut dates = DATES.into_iter();
            dates.find_map(|(old, new)| (old == key).then_some(new))
        };
        let now = |key| now(key).unwrap_or(key);
        let shown: Vec<_> = shown.split(',').map(now).collect();
        let columns = order.split(',').filter(|key| !key.is_empty()).map(now);
        Some(Self {
            columns: columns
                .map(|key| (key.to_owned(), shown.contains(&key)))
                .collect(),
            others: true,
        })
    }

    fn store(&self, file: &glib::KeyFile, group: &str) {
        let keys = |all| {
            let columns = self.columns.iter().filter(|(_, shown)| all || *shown);
            let keys: Vec<_> = columns.map(|(key, _)| key.as_str()).collect();
            keys.join(",")
        };
        file.set_string(group, "order", &keys(true));
        file.set_string(group, "shown", &keys(false));
    }
}

fn fields(grid: &Grid) -> HashMap<String, FieldId> {
    (0..grid.fields())
        .map(FieldId)
        .filter_map(|field| Some((grid.field_key(field)?.into_owned(), field)))
        .collect()
}

/// The file with the user's own presets, which is beside those of the tables, as all of them offer
/// the same ones.
fn presets_file(path: &Path) -> PathBuf {
    path.with_file_name("column-presets.ini")
}

/// Offer the user's own presets as they are now, for the table that has its file at `path`.
pub(super) fn load_presets(path: &Path, presets: &mut Presets<Arrangement>) {
    presets.load(&key_file::read(&presets_file(path)), Arrangement::load);
}

/// Write the user's own presets, which `path` says the place of as for [`load_presets`].
pub(super) fn save_presets(path: &Path, presets: &Presets<Arrangement>) -> Result<(), String> {
    key_file::change(&presets_file(path), |file| {
        presets.store(file, Arrangement::store);
    })
}

/// What the file of a table has.
pub(super) struct Layout {
    pub(super) presets: Presets<Arrangement>,
    pub(super) order: Vec<(FieldId, bool)>,
    pub(super) sorting: Vec<(FieldId, bool)>,
    /// The widths that the user chose. The other columns have their first ones.
    pub(super) widths: HashMap<FieldId, i32>,
}

impl Layout {
    /// The default preset of `table`, which keeps nothing else at `path`.
    pub(super) fn first(path: &Path, table: Table, grid: &Grid) -> Self {
        let mut presets = table.presets();
        load_presets(path, &mut presets);
        Self {
            order: presets.chosen().layout(grid),
            presets,
            widths: HashMap::new(),
            sorting: Vec::new(),
        }
    }

    /// Read the layout of `table`, which `grid` shows. What the file lacks or does not make sense
    /// has its default, as has everything in a file of an earlier build. There is no file until the
    /// layout is first changed.
    pub(super) fn load(path: &Path, table: Table, grid: &Grid) -> Result<Self, String> {
        if path.try_exists().is_ok_and(|exists| !exists) {
            return Ok(Self::first(path, table, grid));
        }
        let file = glib::KeyFile::new();
        key_file::read_into(&file, path).map_err(|error| error.to_string())?;
        let mut presets = table.presets();
        load_presets(path, &mut presets);
        Ok(Self::read(&file, None, "", presets, grid))
    }

    fn read(
        file: &glib::KeyFile,
        view: Option<LibraryId>,
        shared_sort: &str,
        mut presets: Presets<Arrangement>,
        grid: &Grid,
    ) -> Self {
        let (layout, sizes) = groups(view);
        presets.reset();
        // A file of `0.1.0-alpha.17` has presets in it that are not offered any more. The name of
        // the chosen one can be that of another by now.
        let outdated = view.is_none() && presets::groups(file).next().is_some();
        if let Ok(name) = file.string(&layout, "own") {
            if !outdated {
                presets.choose_named(&name);
            }
        } else if let Ok(key) = file.string(&layout, "built-in")
            && let Some(index) = tables::position(&key)
        {
            presets.choose(index);
        }
        let order = match Arrangement::load(file, &layout) {
            Some(changed) => changed.layout(grid),
            None => presets.chosen().layout(grid),
        };
        let keys = fields(grid);
        let widths = keys.iter().filter_map(|(key, &field)| {
            let old = DATES.into_iter().find(|(_, new)| *new == key.as_str());
            let width = file.integer(&sizes, key).ok();
            let width = width.or_else(|| file.integer(&sizes, old?.0).ok())?;
            let width = (MIN_WIDTH..=MAX_WIDTH).contains(&width).then_some(width)?;
            Some((field, width))
        });
        let mut sorting = Vec::new();
        let saved = file.string(&layout, "sort").unwrap_or_default();
        let sort = if view.is_some() {
            saved.as_str()
        } else {
            shared_sort
        };
        for key in sort.split(',') {
            let name = key.strip_prefix('-').unwrap_or(key);
            if let Some(&field) = keys.get(name)
                && !sorting.iter().any(|&(known, _)| known == field)
            {
                sorting.push((field, key != name));
            }
        }
        Self {
            sorting,
            presets,
            order,
            widths: widths.collect(),
        }
    }

    /// Write the layout of `grid`. Only what differs from a built-in preset and the first widths is
    /// written, so the rest follows them if a later build changes them. The user's own preset can
    /// change through another table, which leaves the columns of this one alone.
    pub(super) fn save(
        path: &Path,
        grid: &Grid,
        presets: &Presets<Arrangement>,
        widths: &HashMap<FieldId, i32>,
    ) -> Result<(), String> {
        key_file::change(path, |file| Self::write(file, None, grid, presets, widths))
    }

    fn write(
        file: &glib::KeyFile,
        view: Option<LibraryId>,
        grid: &Grid,
        presets: &Presets<Arrangement>,
        widths: &HashMap<FieldId, i32>,
    ) {
        let (layout, sizes) = groups(view);
        let _ = file.remove_group(&layout);
        let _ = file.remove_group(&sizes);
        // A newly chosen preset must not look like one from alpha.17 on the next start.
        if view.is_none() {
            for group in presets::groups(file) {
                let _ = file.remove_group(&group);
            }
        }
        match presets.own_name() {
            Some(name) => file.set_string(&layout, "own", name),
            None => file.set_string(&layout, "built-in", BUILT_IN[presets.index()].key),
        }
        if presets.own_name().is_some() || differs(grid, presets) {
            Arrangement::of(grid).store(file, &layout);
        }
        for (field, width) in widths {
            if let Some(key) = grid.field_key(*field) {
                file.set_integer(&sizes, &key, *width);
            }
        }
        // The editor always opens files in the order they were selected.
        if view.is_some() && grid.selects_rows() {
            let sorting = sort_order(grid);
            if !sorting.is_empty() {
                file.set_string(&layout, "sort", &sorting);
            }
        }
    }
}

fn sort_order(grid: &Grid) -> String {
    let sorting: Vec<_> = grid
        .sorting()
        .into_iter()
        .filter_map(|(id, descending)| {
            let key = grid.field_key(id)?;
            Some(if descending {
                format!("-{key}")
            } else {
                key.into_owned()
            })
        })
        .collect();
    sorting.join(",")
}

/// Show the columns of new custom tags in a table that has its layout at `path` and is not open.
/// `grid` is an empty one of it with the tags from before, and `reshape` gives it the new ones.
pub(super) fn show_new_tags(
    path: &Path,
    table: Table,
    mut grid: Grid,
    reshape: impl FnOnce(&mut Grid) -> Option<Vec<Option<FieldId>>>,
) -> Result<(), String> {
    let layout = Layout::load(path, table, &grid)?;
    grid.start_with_layout(layout.order);
    let Some(mapping) = reshape(&mut grid) else {
        return Ok(());
    };
    let widths = layout.widths.into_iter();
    let widths = widths.filter_map(|(field, width)| Some((mapping[field.0]?, width)));
    Layout::save(path, &grid, &layout.presets, &widths.collect())
}

/// Whether `grid` shows other columns than the chosen preset, or in another order.
pub(super) fn differs(grid: &Grid, presets: &Presets<Arrangement>) -> bool {
    !grid.column_layout().eq(presets.chosen().layout(grid))
}
