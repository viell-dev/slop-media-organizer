use std::{collections::HashMap, fs, path::Path};

use gtk::glib;
use slop_media_organizer::{
    grid::{FieldId, Grid},
    tags::Field,
};

pub(super) const MIN_WIDTH: i32 = 40;
pub(super) const MAX_WIDTH: i32 = 1000;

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

/// The tags already in use when adopting visibility defaults, before the grids exist.
pub(super) fn visible_tags(path: &Path) -> Vec<Field> {
    let file = glib::KeyFile::new();
    if file.load_from_file(path, glib::KeyFileFlags::NONE).is_err() {
        return Vec::new();
    }
    let Ok(order) = file.string("Columns", "order") else {
        return Vec::new();
    };
    order
        .split(',')
        .filter(|key| file.boolean(key, "visible").unwrap_or(false))
        .filter_map(saved_tag)
        .collect()
}

#[derive(Default)]
pub(super) struct Layout {
    pub(super) order: Vec<(FieldId, bool)>,
    pub(super) widths: HashMap<FieldId, i32>,
}

impl Layout {
    /// Read the layout of `grid`'s fields, which the file names by their keys. A name no field
    /// has is ignored, such as the column of a custom tag that has since been removed.
    pub(super) fn load(path: &Path, grid: &Grid) -> Result<Self, String> {
        let file = glib::KeyFile::new();
        file.load_from_file(path, glib::KeyFileFlags::NONE)
            .map_err(|error| error.to_string())?;
        let order = file
            .string("Columns", "order")
            .map_err(|error| error.to_string())?;
        if order.is_empty() {
            return Err("Empty column order".into());
        }
        let fields: HashMap<_, _> = (0..grid.fields())
            .map(FieldId)
            .filter_map(|field| Some((grid.field_key(field)?, field)))
            .collect();
        let mut layout = Self::default();
        for name in order.split(',') {
            let Some(&field) = fields.get(name) else {
                continue;
            };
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
        // A visible gain column from an older layout may have been the only visible one.
        for (old, gain) in GAINS {
            if file.boolean(old, "visible").unwrap_or(false)
                && let Some(id) = fields.get(&gain.key())
                && let Some((_, shown)) = layout.order.iter_mut().find(|(field, _)| field == id)
            {
                *shown = true;
            }
        }
        // Fields the file leaves out are shown or hidden by default. If none of those is
        // shown either, the grid still keeps one column.
        if layout.order.len() == grid.fields() && layout.order.iter().all(|&(_, shown)| !shown) {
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
            let Some(name) = grid.field_key(field) else {
                continue;
            };
            file.set_boolean(&name, "visible", shown);
            file.set_integer(
                &name,
                "width",
                widths
                    .get(&field)
                    .copied()
                    .unwrap_or(super::canvas::DEFAULT_WIDTH),
            );
            names.push(name);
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
    use slop_media_organizer::{
        folder::{COLUMNS, Records},
        tags::{Custom, CustomId, CustomTag},
    };

    use super::*;

    fn grid(custom: &Custom) -> Grid {
        Grid::new(Box::new(Records::new(
            "music".into(),
            Vec::new(),
            custom.clone(),
        )))
    }

    fn custom(ids: &[u32]) -> Custom {
        ids.iter()
            .map(|&id| CustomTag::named(CustomId(id), &format!("Tag {id}")))
            .collect()
    }

    #[test]
    fn layout_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings/columns.ini");
        let mut grid = grid(&Custom::default());
        grid.move_column(0, 3);
        assert!(grid.set_column_visible(FieldId(2), false));
        Layout::save(&grid, &HashMap::from([(FieldId(2), 300)]), &path).unwrap();
        let layout = Layout::load(&path, &grid).unwrap();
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
        let mut grid = grid(&Custom::default());
        let shown = grid.columns();
        let layout = Layout::load(&path, &grid).unwrap();
        grid.set_column_layout(layout.order);
        assert_eq!(grid.column_layout().next(), Some((FieldId(2), false)));
        assert_eq!(grid.field(0), FieldId(0));
        assert_eq!(grid.columns(), shown - 1);
        assert_eq!(layout.widths, HashMap::from([(FieldId(2), 211)]));
        // The fields added since the file was written follow the saved ones, hidden.
        let conductor = grid
            .column_layout()
            .find(|&(field, _)| grid.field_key(field).as_deref() == Some("conductor"));
        assert!(matches!(conductor, Some((_, false))));
    }

    #[test]
    fn a_visible_r128_column_shows_the_corresponding_gain() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("columns.ini");
        let grid = grid(&Custom::default());
        fs::write(
            &path,
            "[Columns]\norder=r128-track-gain,replay-gain-track-gain\n\
        [r128-track-gain]\nvisible=true\nwidth=80\n\
        [replay-gain-track-gain]\nvisible=false\nwidth=120\n",
        )
        .unwrap();
        let layout = Layout::load(&path, &grid).unwrap();
        assert_eq!(layout.order.len(), 1);
        let (field, shown) = layout.order[0];
        assert!(shown);
        assert_eq!(
            grid.field_key(field).as_deref(),
            Some("replay-gain-track-gain")
        );
        assert_eq!(layout.widths[&field], 120);
        assert_eq!(visible_tags(&path), [Field::ReplayGainTrackGain]);
    }

    #[test]
    fn custom_tag_columns_are_saved_by_identity_and_ignored_once_removed() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("columns.ini");
        let mut saved = grid(&custom(&[3, 7]));
        let (three, seven) = (FieldId(COLUMNS.len()), FieldId(COLUMNS.len() + 1));
        assert_eq!(saved.field_key(seven).as_deref(), Some("custom-7"));
        // A custom tag's column starts shown, after the others.
        assert_eq!(saved.column_layout().last(), Some((seven, true)));
        let last = saved.columns() - 1;
        saved.move_column(last, 0);
        assert!(saved.set_column_visible(three, false));
        let widths = HashMap::from([(three, 90), (seven, 120)]);
        Layout::save(&saved, &widths, &path).unwrap();

        // The first tag has been removed and another added. The identities decide, not the
        // positions among the custom tags.
        let mut next = grid(&custom(&[7, 9]));
        let (seven, nine) = (FieldId(COLUMNS.len()), FieldId(COLUMNS.len() + 1));
        let layout = Layout::load(&path, &next).unwrap();
        assert_eq!(layout.order.first(), Some(&(seven, true)));
        assert_eq!(layout.order.len(), COLUMNS.len() + 1);
        assert_eq!(layout.widths[&seven], 120);
        assert!(!layout.widths.contains_key(&nine));
        next.set_column_layout(layout.order);
        assert_eq!(next.field(0), seven);
        assert_eq!(next.column_layout().last(), Some((nine, true)));

        // Without any custom tag the file still loads.
        let layout = Layout::load(&path, &grid(&Custom::default())).unwrap();
        assert_eq!(layout.order.len(), COLUMNS.len());
        assert_eq!(layout.widths.len(), COLUMNS.len());
    }

    #[test]
    fn missing_unreadable_and_invalid_layouts_fail_to_load() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("columns.ini");
        let grid = grid(&Custom::default());
        assert!(Layout::load(&path, &grid).is_err());
        assert!(Layout::load(directory.path(), &grid).is_err());
        fs::write(&path, "invalid INI").unwrap();
        assert!(Layout::load(&path, &grid).is_err());
        fs::write(
            &path,
            "[Columns]\norder=title\n[title]\nvisible=true\nwidth=-1\n",
        )
        .unwrap();
        assert!(Layout::load(&path, &grid).is_err());
    }

    #[test]
    fn hiding_a_tag_keeps_its_column_and_date_parts_in_the_saved_layout() {
        let mut tags = Custom::default();
        let mut grid = Grid::new(Box::new(Records::new(
            "music".into(),
            Vec::new(),
            tags.clone(),
        )));
        let field = |key| {
            (0..grid.fields())
                .map(FieldId)
                .find(|&f| grid.field_key(f).as_deref() == Some(key))
                .unwrap()
        };
        let date = field("date");
        let year = field("year");
        grid.set_column_layout([(year, true), (date, true)]);
        tags.set_hidden(Field::Date, true);
        grid.reshape_source(|files: &mut Records| files.set_custom(&tags));
        assert!(!grid.available(date) && !grid.available(year));
        assert_ne!(grid.field(0), year);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("columns.ini");
        Layout::save(&grid, &HashMap::from([(year, 124)]), &path).unwrap();
        let layout = Layout::load(&path, &grid).unwrap();
        assert_eq!(layout.widths[&year], 124);
        grid.set_column_layout(layout.order);
        tags.set_hidden(Field::Date, false);
        grid.reshape_source(|files: &mut Records| files.set_custom(&tags));
        assert_eq!([grid.field(0), grid.field(1)], [year, date]);
    }
}
