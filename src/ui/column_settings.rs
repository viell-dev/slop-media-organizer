//! Which columns a table shows, in which order and how wide, and the file that keeps that.

mod tables;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, path::Path};

use gtk::glib;
use slop_media_organizer::{
    grid::{FieldId, Grid},
    tags::Field,
};

use self::tables::KEYS;
pub(super) use self::tables::Table;
use super::{key_file, presets::Presets};

pub(super) const MIN_WIDTH: i32 = 24;
pub(super) const MAX_WIDTH: i32 = 1000;

/// The group with the chosen preset, and what differs from it.
const LAYOUT: &str = "Layout";
/// The group with the widths that differ from the first ones.
const WIDTHS: &str = "Widths";

const GAINS: [(&str, Field); 2] = [
    ("r128-track-gain", Field::ReplayGainTrackGain),
    ("r128-album-gain", Field::ReplayGainAlbumGain),
];

/// The tag that now holds a value chosen for search or a column in an earlier build.
pub(super) fn saved_tag(key: &str) -> Option<Field> {
    GAINS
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
        let shown: Vec<_> = shown.split(',').collect();
        let columns = order.split(',').filter(|key| !key.is_empty());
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

/// What the groups of the user's own presets start with, before a number.
const PRESET: &str = "Preset ";

fn group(number: usize) -> String {
    format!("{PRESET}{number}")
}

/// What the file of a table has.
pub(super) struct Layout {
    pub(super) presets: Presets<Arrangement>,
    pub(super) order: Vec<(FieldId, bool)>,
    /// The widths that the user chose. The other columns have their first ones.
    pub(super) widths: HashMap<FieldId, i32>,
}

impl Layout {
    /// The default preset of `table`.
    pub(super) fn first(table: Table, grid: &Grid) -> Self {
        let presets = table.presets();
        Self {
            order: presets.chosen().layout(grid),
            presets,
            widths: HashMap::new(),
        }
    }

    /// Read the layout of `table`, which `grid` shows. What the file lacks or does not make sense
    /// has its default, as has everything in a file of an earlier build.
    pub(super) fn load(path: &Path, table: Table, grid: &Grid) -> Result<Self, String> {
        let file = glib::KeyFile::new();
        file.load_from_file(path, glib::KeyFileFlags::NONE)
            .map_err(|error| error.to_string())?;
        let mut presets = table.presets();
        let mut numbers: Vec<usize> = file
            .groups()
            .iter()
            .filter_map(|group| group.strip_prefix(PRESET)?.parse().ok())
            .collect();
        numbers.sort_unstable();
        for group in numbers.into_iter().map(group) {
            if let Some(arrangement) = Arrangement::load(&file, &group)
                && let Ok(name) = file.string(&group, "name")
            {
                presets.save(&name, arrangement);
            }
        }
        presets.reset();
        if let Ok(name) = file.string(LAYOUT, "own") {
            presets.choose_named(&name);
        } else if let Ok(name) = file.string(LAYOUT, "built-in")
            && let Some(index) = KEYS.iter().position(|key| *key == name)
        {
            presets.choose(index);
        }
        let order = match Arrangement::load(&file, LAYOUT) {
            Some(changed) => changed.layout(grid),
            None => presets.chosen().layout(grid),
        };
        let widths = fields(grid).into_iter().filter_map(|(key, field)| {
            let width = file.integer(WIDTHS, &key).ok()?;
            let width = (MIN_WIDTH..=MAX_WIDTH).contains(&width).then_some(width)?;
            Some((field, width))
        });
        Ok(Self {
            presets,
            order,
            widths: widths.collect(),
        })
    }

    /// Write the layout of `grid`. Only what differs from the chosen preset and
    /// the first widths is written, so the rest follows them if a later build changes them.
    pub(super) fn save(
        path: &Path,
        grid: &Grid,
        presets: &Presets<Arrangement>,
        widths: &HashMap<FieldId, i32>,
    ) -> Result<(), String> {
        let file = glib::KeyFile::new();
        match presets.own_name() {
            Some(name) => file.set_string(LAYOUT, "own", name),
            None => file.set_string(LAYOUT, "built-in", KEYS[presets.index()]),
        }
        if differs(grid, presets) {
            Arrangement::of(grid).store(&file, LAYOUT);
        }
        for (field, width) in widths {
            if let Some(key) = grid.field_key(*field) {
                file.set_integer(WIDTHS, &key, *width);
            }
        }
        for (number, (name, arrangement)) in (1..).zip(presets.own()) {
            let group = group(number);
            file.set_string(&group, "name", name);
            arrangement.store(&file, &group);
        }
        key_file::save(path, &file)
    }
}

/// Whether `grid` shows other columns than the chosen preset, or in another order.
pub(super) fn differs(grid: &Grid, presets: &Presets<Arrangement>) -> bool {
    !grid.column_layout().eq(presets.chosen().layout(grid))
}
