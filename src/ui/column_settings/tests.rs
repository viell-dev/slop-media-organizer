use std::fs;

use slop_media_organizer::{
    folder::{COLUMNS, Column, Records},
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

/// The titles of the columns that a grid shows.
fn shown(grid: &Grid) -> Vec<String> {
    (0..grid.columns())
        .map(|column| grid.title(grid.field(column)).into_owned())
        .collect()
}

fn field(grid: &Grid, key: &str) -> FieldId {
    fields(grid)[key]
}

/// Save what `grid` shows, and read it for another grid.
fn round_trip(
    grid: &Grid,
    presets: &Presets<Arrangement>,
    widths: &HashMap<FieldId, i32>,
    next: &mut Grid,
) -> Layout {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings/columns.ini");
    Layout::save(&path, grid, presets, widths).unwrap();
    let layout = Layout::load(&path, Table::Files, next).unwrap();
    next.set_column_layout(layout.order.iter().copied());
    layout
}

#[test]
fn each_table_starts_with_its_default_preset() {
    let song = [
        "Artist",
        "Title",
        "Duration",
        "Album artist",
        "Album",
        "Year",
    ];
    let start = |table| {
        let mut grid = grid(&custom(&[3]));
        let layout = Layout::first(table, &grid);
        grid.set_column_layout(layout.order);
        assert!(!differs(&grid, &layout.presets));
        (shown(&grid), layout.presets.default_name().to_owned())
    };
    let (playlist, name) = start(Table::Playlist);
    assert_eq!(
        (playlist.as_slice(), &*name),
        (&song.map(String::from)[..], "Playlist Simple")
    );
    let (files, name) = start(Table::Files);
    assert_eq!(
        (&files[..6], &*name),
        (&song.map(String::from)[..], "Files Simple")
    );
    let more = [
        "Track",
        "Total tracks",
        "Disc",
        "Total discs",
        "Genre",
        "Folder",
        "File name",
    ];
    assert_eq!(files[6..], more);
    let (editor, name) = start(Table::EditTags);
    assert_eq!(
        (editor, &*name),
        (shown(&grid(&custom(&[3]))), "Edit Tags Advanced")
    );
}

#[test]
fn every_preset_has_known_columns_and_only_advanced_ones_show_custom_tags() {
    for table in [Table::Files, Table::Playlist, Table::EditTags] {
        for (index, custom_tags) in [(0, false), (1, true)] {
            let mut grid = grid(&custom(&[3]));
            let mut presets = table.presets();
            presets.choose(index);
            grid.set_column_layout(presets.chosen().layout(&grid));
            assert!(!differs(&grid, &presets), "{table:?} {index}");
            assert_eq!(shown(&grid).contains(&"Tag 3".to_owned()), custom_tags);
        }
    }
}

#[test]
fn changes_presets_and_widths_are_kept() {
    let mut saved = grid(&Custom::default());
    let mut presets = Table::Files.presets();
    saved.set_column_layout(presets.chosen().layout(&saved));
    let mut next = grid(&Custom::default());

    // Hidden columns keep their widths, and others have none.
    let composer = field(&saved, "composer");
    let widths = HashMap::from([(composer, 300)]);
    let layout = round_trip(&saved, &presets, &widths, &mut next);
    assert_eq!(layout.widths, widths);
    assert!(!differs(&next, &layout.presets));

    saved.move_column(0, 3);
    assert!(saved.set_column_visible(field(&saved, "title"), false));
    let layout = round_trip(&saved, &presets, &widths, &mut next);
    assert!(next.column_layout().eq(saved.column_layout()));
    assert!(differs(&next, &layout.presets));
    assert_eq!(layout.presets.own_name(), None);

    let name = "Mine; [and] = _yours_";
    presets.save("Other", Arrangement::of(&next));
    presets.save(name, Arrangement::of(&saved));
    let layout = round_trip(&saved, &presets, &widths, &mut next);
    assert_eq!(layout.presets.own_name(), Some(name));
    assert_eq!(layout.presets.own(), presets.own());
    assert!(!differs(&next, &layout.presets));

    assert!(saved.set_column_visible(composer, true));
    let layout = round_trip(&saved, &presets, &widths, &mut next);
    assert_eq!(layout.presets.own_name(), Some(name));
    assert!(differs(&next, &layout.presets));
    assert!(next.column_layout().eq(saved.column_layout()));
}

/// Someone can take a preset out of the file, or break one.
#[test]
fn presets_are_read_past_a_gap() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("columns.ini");
    let preset =
        |number, name| format!("[Preset {number}]\nname={name}\norder=title,artist\nshown=title\n");
    let broken = "[Preset 3]\nname=Broken\n";
    let text = [&preset(10, "Last"), broken, &preset(2, "First")].concat();
    fs::write(&path, text).unwrap();
    let layout = Layout::load(&path, Table::Files, &grid(&Custom::default())).unwrap();
    let names: Vec<_> = layout
        .presets
        .own()
        .iter()
        .map(|(name, _)| &**name)
        .collect();
    assert_eq!(names, ["First", "Last"]);
}

#[test]
fn custom_tag_columns_are_saved_by_identity_and_ignored_once_removed() {
    let mut saved = grid(&custom(&[3, 7]));
    let (three, seven) = (FieldId(COLUMNS.len()), FieldId(COLUMNS.len() + 1));
    let last = saved.columns() - 1;
    saved.move_column(last, 0);
    assert!(saved.set_column_visible(three, false));
    let widths = HashMap::from([(three, 90), (seven, 120)]);
    let mut presets = Table::Files.presets();
    presets.save("Mine", Arrangement::of(&saved));

    // The first tag has been removed and another added. The identities decide, not the positions
    // among the custom tags.
    let mut next = grid(&custom(&[7, 9]));
    let (seven, nine) = (FieldId(COLUMNS.len()), FieldId(COLUMNS.len() + 1));
    let layout = round_trip(&saved, &presets, &widths, &mut next);
    assert_eq!(layout.widths, HashMap::from([(seven, 120)]));
    assert_eq!(next.field(0), seven);
    // The new one is shown, as for the user's own preset, after the others.
    assert_eq!(next.column_layout().last(), Some((nine, true)));
    assert!(!differs(&next, &layout.presets));

    // Without any custom tag the file still loads.
    let mut next = grid(&Custom::default());
    let layout = round_trip(&saved, &presets, &widths, &mut next);
    assert_eq!(layout.widths, HashMap::new());
    assert!(!differs(&next, &layout.presets));
}

#[test]
fn files_of_earlier_builds_start_over_but_tell_which_tags_were_in_use() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("columns.ini");
    fs::write(
        &path,
        "[Columns]\norder=r128-track-gain,composer,title\n\
         [r128-track-gain]\nvisible=true\nwidth=80\n\
         [composer]\nvisible=true\nwidth=120\n[title]\nvisible=false\nwidth=154\n",
    )
    .unwrap();
    let grid = grid(&Custom::default());
    let layout = Layout::load(&path, Table::Files, &grid).unwrap();
    assert_eq!(layout.order, Layout::first(Table::Files, &grid).order);
    assert!(layout.widths.is_empty());
    assert_eq!(
        visible_tags(&path),
        [Field::ReplayGainTrackGain, Field::Composer]
    );
    assert_eq!(visible_tags(directory.path()), []);
}

#[test]
fn what_makes_no_sense_has_its_default() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("columns.ini");
    let grid = grid(&Custom::default());
    let load = || Layout::load(&path, Table::Files, &grid);
    assert!(load().is_err());
    fs::write(&path, "invalid INI").unwrap();
    assert!(load().is_err());
    fs::write(
        &path,
        "[Layout]\nown=Gone\norder=title,removed,title,artist\nshown=artist,removed\n\
         [Widths]\ntitle=-1\nartist=wide\nalbum=90\nremoved=90\n",
    )
    .unwrap();
    let layout = load().unwrap();
    assert_eq!(layout.presets.own_name(), None);
    let (title, artist) = (field(&grid, "title"), field(&grid, "artist"));
    assert_eq!(layout.order[..2], [(title, false), (artist, true)]);
    assert_eq!(layout.order.len(), grid.fields());
    assert_eq!(layout.widths, HashMap::from([(field(&grid, "album"), 90)]));
}

#[test]
fn hiding_a_tag_keeps_its_column_and_date_parts_in_the_saved_layout() {
    let mut tags = Custom::default();
    let mut grid = grid(&tags);
    let (date, year) = (field(&grid, "date"), field(&grid, "year"));
    grid.set_column_layout([(year, true), (date, true)]);
    tags.set_hidden(Field::Date, true);
    grid.reshape_source(|files: &mut Records| files.set_custom(&tags));
    assert!(!grid.available(date) && !grid.available(year));
    assert_ne!(grid.field(0), year);
    let mut next = Grid::new(Box::new(Records::new(
        "music".into(),
        Vec::new(),
        tags.clone(),
    )));
    let widths = HashMap::from([(year, 124)]);
    let layout = round_trip(&grid, &Table::Files.presets(), &widths, &mut next);
    assert_eq!(layout.widths, widths);
    tags.set_hidden(Field::Date, false);
    next.reshape_source(|files: &mut Records| files.set_custom(&tags));
    assert_eq!([next.field(0), next.field(1)], [year, date]);
}

#[test]
fn only_columns_with_short_texts_start_narrow() {
    let grid = grid(&custom(&[3]));
    let sample = |key: &str| grid.width_sample(field(&grid, key));
    for (key, expected) in [
        ("duration", "999:99"),
        ("track-total", "999"),
        ("disc-number", "99"),
        ("recording-date", "0000-00-00"),
        ("year", "0000"),
        ("day", "00"),
    ] {
        assert_eq!(sample(key), Some(expected), "{key}");
    }
    for column in [Column::FileName, Column::Tag(Field::Genre), Column::Size] {
        assert_eq!(sample(&column.key()), None);
    }
    assert_eq!(sample("custom-3"), None);
}
