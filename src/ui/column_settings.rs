use std::{collections::HashMap, fs, path::Path};

use gtk::glib;
use slop_media_organizer::{
    folder::COLUMNS,
    grid::{FieldId, Grid},
};

pub(super) const MIN_WIDTH: i32 = 100;
pub(super) const MAX_WIDTH: i32 = 600;

#[derive(Default)]
pub(super) struct Layout {
    pub(super) order: Vec<(FieldId, bool)>,
    pub(super) widths: HashMap<FieldId, i32>,
}

impl Layout {
    pub(super) fn load(path: &Path) -> Result<Self, String> {
        let file = glib::KeyFile::new();
        file.load_from_file(path, glib::KeyFileFlags::NONE)
            .map_err(|error| error.to_string())?;
        let order = file
            .string("Columns", "order")
            .map_err(|error| error.to_string())?;
        if order.is_empty() {
            return Err("Empty column order".into());
        }
        let mut layout = Self::default();
        for name in order.split(',') {
            let Some(index) = COLUMNS.iter().position(|column| column.key() == name) else {
                continue;
            };
            let field = FieldId(index);
            if layout.widths.contains_key(&field) {
                return Err("Duplicate column name".into());
            }
            let shown = file
                .boolean(name, "visible")
                .map_err(|error| error.to_string())?;
            let width = file
                .integer(name, "width")
                .map_err(|error| error.to_string())?;
            if !(MIN_WIDTH..=MAX_WIDTH).contains(&width) {
                return Err("Column width outside supported range".into());
            }
            layout.order.push((field, shown));
            layout.widths.insert(field, width);
        }
        if layout.order.len() == COLUMNS.len() && layout.order.iter().all(|&(_, shown)| !shown) {
            return Err("All columns are hidden".into());
        }
        Ok(layout)
    }

    pub(super) fn save(
        grid: &Grid,
        widths: &HashMap<FieldId, i32>,
        path: &Path,
    ) -> Result<(), String> {
        let file = glib::KeyFile::new();
        let mut names = Vec::new();
        for (field, shown) in grid.column_layout() {
            let name = COLUMNS[field.0].key();
            names.push(name);
            file.set_boolean(name, "visible", shown);
            file.set_integer(
                name,
                "width",
                widths
                    .get(&field)
                    .copied()
                    .unwrap_or(super::canvas::DEFAULT_WIDTH),
            );
        }
        file.set_string("Columns", "order", &names.join(","));
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        file.save_to_file(path).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use slop_media_organizer::folder::Records;

    use super::*;

    #[test]
    fn layout_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings/columns.ini");
        let mut grid = Grid::new(Box::new(Records::new("music".into(), Vec::new())));
        grid.move_column(0, 3);
        assert!(grid.set_column_visible(FieldId(2), false));
        Layout::save(&grid, &HashMap::from([(FieldId(2), 300)]), &path).unwrap();
        let layout = Layout::load(&path).unwrap();
        assert_eq!(layout.order, grid.column_layout().collect::<Vec<_>>());
        assert_eq!(layout.widths[&FieldId(2)], 300);
    }

    #[test]
    fn removed_columns_are_ignored_and_new_columns_use_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("columns.ini");
        fs::write(
            &path,
            "[Columns]\norder=artist,removed\n[artist]\nvisible=false\nwidth=211\n",
        )
        .unwrap();
        let layout = Layout::load(&path).unwrap();
        let mut grid = Grid::new(Box::new(Records::new("music".into(), Vec::new())));
        grid.set_column_layout(layout.order);
        assert_eq!(grid.column_layout().next(), Some((FieldId(2), false)));
        assert_eq!(grid.field(0), FieldId(0));
        assert_eq!(grid.columns(), COLUMNS.len() - 1);
        assert_eq!(layout.widths, HashMap::from([(FieldId(2), 211)]));
    }

    #[test]
    fn missing_unreadable_and_invalid_layouts_fail_to_load() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("columns.ini");
        assert!(Layout::load(&path).is_err());
        assert!(Layout::load(directory.path()).is_err());
        fs::write(&path, "invalid INI").unwrap();
        assert!(Layout::load(&path).is_err());
        fs::write(
            &path,
            "[Columns]\norder=title\n[title]\nvisible=true\nwidth=-1\n",
        )
        .unwrap();
        assert!(Layout::load(&path).is_err());
    }
}
