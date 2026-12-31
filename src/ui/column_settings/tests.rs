use std::fs;

use media_organizer::{
    folder::{COLUMNS, Column, Records},
    tags::{Custom, CustomId, CustomTag},
};

use super::*;
use crate::testing::Locked;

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
    save_presets(&path, presets).unwrap();
    let layout = Layout::load(&path, Table::Files, next).unwrap();
    next.set_column_layout(layout.order.iter().copied());
    layout
}

/// What `grid` shows with the built-in preset of a name.
fn shown_with(mut grid: Grid, name: &str) -> Vec<String> {
    let mut presets = Table::default().presets();
    let index = BUILT_IN.iter().position(|preset| preset.name == name);
    presets.choose(index.unwrap());
    grid.set_column_layout(presets.chosen().layout(&grid));
    assert!(!differs(&grid, &presets), "{name}");
    shown(&grid)
}

#[test]
fn each_table_starts_with_its_simple_preset_and_offers_all() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("columns.ini");
    for (table, name, columns) in [
        (
            Table::Files,
            "Files Simple",
            "Artist, Title, Duration, Track, Disc, Album, Release year, Album artist, Genre, \
             Favorite, Rating, Folder, File name",
        ),
        (
            Table::Playlist,
            "Playlist Simple",
            "Artist, Title, Duration, Album, Release year, Genre, Favorite, Rating",
        ),
        (
            Table::EditTags,
            "Tag Editor Simple",
            "Track, Disc, Artist, Title, Album artist, Album, Release date, Genre",
        ),
    ] {
        let mut grid = grid(&custom(&[3]));
        let layout = Layout::first(&path, table, &grid);
        grid.set_column_layout(layout.order);
        assert!(!differs(&grid, &layout.presets));
        assert_eq!(layout.presets.default_name(), name);
        assert_eq!(shown(&grid).join(", "), columns, "{table:?}");
        for (index, preset) in BUILT_IN.iter().enumerate() {
            let mut presets = table.presets();
            presets.choose(index);
            assert_eq!(*presets.chosen(), preset.arrangement(), "{table:?}");
        }
    }
}

#[test]
fn advanced_presets_show_custom_tags_after_their_columns() {
    let columns = shown_with(grid(&custom(&[3])), "Tag Editor Advanced");
    assert_eq!(
        columns.join(", "),
        "Track, Total tracks, Disc, Total discs, Artist, Title, Subtitle, Version, Album artist, \
         Album, Album subtitle, Album version, Release year, Release month, Release day, Genre, \
         Artist sort, Title sort, Album artist sort, Album sort, Release type, Catalog number, \
         Label, BPM, Track gain, Album gain, Lyrics, Tag 3"
    );
    let columns = shown_with(grid(&custom(&[3])), "Files Advanced");
    assert_eq!(
        columns.join(", "),
        "Artist, Title, Subtitle, Version, Album artist, Album, Album subtitle, Album version, \
         Release date, Track, Total tracks, Disc, Total discs, Genre, Favorite, Rating, Release type, \
         Catalog number, Label, BPM, Folder, File name, Tag 3"
    );
    let columns = shown_with(grid(&custom(&[3])), "Files Simple");
    assert!(!columns.contains(&"Tag 3".to_owned()));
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
    fs::write(presets_file(&path), text).unwrap();
    let names = || {
        let mut presets = Table::Files.presets();
        load_presets(&path, &mut presets);
        let names = presets.own().iter().map(|(name, _)| name.clone());
        (names.collect::<Vec<_>>(), presets)
    };
    let (before, mut presets) = names();
    assert_eq!(before, ["First", "Last"]);
    presets.save("New", Arrangement::of(&grid(&Custom::default())));
    save_presets(&path, &presets).unwrap();
    assert_eq!(names().0, ["First", "Last", "New"]);
}

/// All tables offer the user's own presets, and what one does to them leaves the columns of the
/// others alone.
#[test]
fn a_preset_of_the_users_own_is_there_for_all_tables() {
    let directory = tempfile::tempdir().unwrap();
    let [files, playlist] = ["files.ini", "playlist.ini"].map(|name| directory.path().join(name));
    let mut grid = grid(&Custom::default());
    let mut presets = Table::Files.presets();
    grid.set_column_layout([
        (field(&grid, "title"), true),
        (field(&grid, "artist"), true),
    ]);
    presets.save("Mine", Arrangement::of(&grid));
    save_presets(&files, &presets).unwrap();

    let mut others = Layout::first(&playlist, Table::Playlist, &grid).presets;
    assert_eq!(others.own(), presets.own());
    others.choose_named("Mine");
    Layout::save(&playlist, &grid, &others, &HashMap::new()).unwrap();

    let before: Vec<_> = grid.column_layout().collect();
    grid.move_column(0, 1);
    presets.save("Mine", Arrangement::of(&grid));
    save_presets(&files, &presets).unwrap();
    let mut load = || {
        let layout = Layout::load(&playlist, Table::Playlist, &grid).unwrap();
        assert_eq!(layout.order, before);
        grid.set_column_layout(layout.order);
        assert!(differs(&grid, &layout.presets));
        layout.presets.own_name().map(ToOwned::to_owned)
    };
    assert_eq!(load().as_deref(), Some("Mine"), "it shows as changed");
    presets.set_own(Vec::new());
    save_presets(&files, &presets).unwrap();
    assert_eq!(load(), None);
}

/// The tag editor offers the presets of the other tables, but it has no computed columns.
#[test]
fn a_preset_keeps_computed_columns_that_a_table_does_not_have() {
    let arrangement = |columns: &[(&str, bool)]| Arrangement {
        columns: columns
            .iter()
            .map(|(key, shown)| ((*key).to_owned(), *shown))
            .collect(),
        others: true,
    };
    let former = arrangement(&[
        ("computed-3", true),
        ("artist", true),
        ("computed-1", true),
        ("computed-2", false),
        ("custom-4", true),
        ("title", false),
        ("computed-5", true),
    ]);
    let current = arrangement(&[("title", true), ("genre", true), ("artist", false)]);
    let expected = [
        ("computed-3", true),
        ("title", true),
        ("computed-5", true),
        ("genre", true),
        ("artist", false),
        ("computed-1", true),
        ("computed-2", false),
    ];
    assert_eq!(current.with_computed_of(&former), arrangement(&expected));
    // One that is already there stays where it is now.
    let current = arrangement(&[("computed-1", false), ("title", true)]);
    let one = arrangement(&[("title", true), ("computed-1", true)]);
    assert_eq!(current.clone().with_computed_of(&one), current);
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
    assert_eq!(
        layout.order,
        Layout::first(&path, Table::Files, &grid).order
    );
    assert!(layout.widths.is_empty());
    assert_eq!(
        visible_tags(&path),
        [Field::ReplayGainTrackGain, Field::Composer]
    );
    assert_eq!(visible_tags(directory.path()), []);

    // One in which each table had two presets of its own.
    fs::write(&path, "[Layout]\nbuilt-in=advanced\n[Widths]\ntitle=90\n").unwrap();
    let layout = Layout::load(&path, Table::EditTags, &grid).unwrap();
    let first = Layout::first(&path, Table::EditTags, &grid);
    assert_eq!(layout.order, first.order);
    assert_eq!(layout.widths.len(), 1);

    // The user has saved another preset since, with the name of the one that was chosen then.
    let mut presets = Table::Files.presets();
    presets.save("Short", Arrangement::of(&grid));
    save_presets(&path, &presets).unwrap();
    let old = "[Preset 1]\nname=Short\norder=title\nshown=title\n[Layout]\nown=Short\n";
    fs::write(&path, old).unwrap();
    let layout = Layout::load(&path, Table::EditTags, &grid).unwrap();
    assert_eq!(layout.presets.own_name(), None);
    assert_eq!(layout.order, first.order);
    Layout::save(&path, &grid, &presets, &HashMap::new()).unwrap();
    let chosen = Layout::load(&path, Table::EditTags, &grid).unwrap();
    assert_eq!(chosen.presets.own_name(), Some("Short"));
}

#[test]
fn what_makes_no_sense_has_its_default() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("columns.ini");
    let grid = grid(&Custom::default());
    let load = || Layout::load(&path, Table::Files, &grid);
    let first = Layout::first(&path, Table::Files, &grid).order;
    assert_eq!(load().unwrap().order, first, "there is no file at first");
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

/// The release date has taken in the date of earlier builds, with its columns.
#[test]
fn columns_of_the_former_date_are_those_of_the_release_date() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("columns.ini");
    let grid = grid(&Custom::default());
    let load = |layout: &str| {
        std::fs::write(&path, layout).unwrap();
        Layout::load(&path, Table::Files, &grid).unwrap()
    };
    let [date, year, month, title] = [
        "release-date",
        "release-date-year",
        "release-date-month",
        "title",
    ]
    .map(|key| field(&grid, key));
    let layout = load(
        "[Layout]\nbuilt-in=files-simple\norder=month,title,year,release-date-month,date\n\
         shown=title,year,release-date-month\n[Widths]\nyear=90\ndate=80\nrelease-date=70\n",
    );
    let expected = [(month, true), (title, true), (year, true), (date, false)];
    assert_eq!(layout.order[..4], expected);
    assert_eq!(layout.widths, HashMap::from([(year, 90), (date, 70)]));
    assert_eq!(saved_tag("date"), Some(Field::ReleaseDate));
}

#[test]
fn hiding_a_tag_keeps_its_column_and_date_parts_in_the_saved_layout() {
    let mut tags = Custom::default();
    let mut grid = grid(&tags);
    let (date, year) = (
        field(&grid, "release-date"),
        field(&grid, "release-date-year"),
    );
    grid.set_column_layout([(year, true), (date, true)]);
    tags.set_hidden(Field::ReleaseDate, true);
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
    tags.set_hidden(Field::ReleaseDate, false);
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
        ("release-date-year", "0000"),
        ("release-date-day", "00"),
        ("replay-gain-track-gain", "-99.99 dB"),
        ("replay-gain-album-peak", "0.000000"),
    ] {
        assert_eq!(sample(key), Some(expected), "{key}");
    }
    for column in [Column::FileName, Column::Tag(Field::Genre), Column::Size] {
        assert_eq!(sample(&column.key()), None);
    }
    assert_eq!(sample("custom-3"), None);
}

/// Splitting the original layout takes its pending width, order and sort with it. An existing
/// library is independent of later changes and a newly created one takes the view on screen.
#[test]
fn separate_layouts_follow_libraries_and_keep_the_survivor() {
    use media_organizer::library::LibraryId;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library-columns.ini");
    let tags = custom(&[4]);
    let mut before = Grid::with_row_selection(Box::new(Records::new(
        "music".into(),
        Vec::new(),
        tags.clone(),
    )));
    let next = grid(&tags);
    let mut presets = Table::Files.presets();
    let title = field(&before, "title");
    let artist = field(&before, "artist");
    let tag = FieldId(COLUMNS.len());
    before.set_column_layout([(tag, true), (title, false), (artist, true)]);
    before.set_sorting([(artist, true), (tag, false)]);
    presets.save("One", Arrangement::of(&before));
    let widths = HashMap::from([(tag, 135), (title, 256)]);
    let current = Current {
        grid: &before,
        presets: &presets,
        widths: &widths,
    };
    let mut views = FileLayouts::default();
    let [a, b, c] = [1, 3, 5].map(LibraryId);
    let choose = |views: &mut FileLayouts, id, ids: &[LibraryId], from: &Current<'_>| {
        let view = FileView {
            additional: (id != ids[0]).then_some(id),
            libraries: ids.to_vec(),
        };
        views.choose(&path, view, from, &next).0.unwrap()
    };
    let same = |layout: &Layout| {
        assert_eq!(layout.widths, widths);
        assert!(layout.order.iter().copied().eq(before.column_layout()));
        assert_eq!(layout.sorting, [(artist, true), (tag, false)]);
        assert_eq!(layout.presets.own_name(), Some("One"));
    };
    same(&choose(&mut views, b, &[a, b], &current));
    let changed = Current {
        grid: &next,
        presets: &presets,
        widths: &HashMap::from([(artist, 82)]),
    };
    let third = choose(&mut views, c, &[a, b, c], &changed);
    assert_eq!(&third.widths, changed.widths);
    assert_eq!(third.sorting, []);
    same(&choose(&mut views, a, &[a, b, c], &changed));
    views.save(&path, &current).unwrap();
    // A session without an index can still change This device without losing other layouts.
    let mut offline = FileLayouts::default();
    let (device, _) = offline.choose(&path, FileView::default(), &current, &next);
    assert!(device.is_none());
    offline.save(&path, &changed).unwrap();
    let mut reopened = FileLayouts::default();
    let second = choose(&mut reopened, b, &[a, b, c], &changed);
    assert_eq!(&second.widths, changed.widths);
    assert_eq!(second.sorting, []);
    let first = choose(&mut reopened, a, &[a, c], &changed);
    assert_eq!(&first.widths, changed.widths);
    same(&choose(&mut reopened, a, &[a], &current));
    assert!(!reopened.separate());
    reopened.save(&path, &current).unwrap();
    let file = key_file::read(&path);
    assert!(!file.has_group("Layout Library 3"));
    assert_eq!(file.integer("Widths", "title").unwrap(), 256);
}

/// A beta.2 file can have columns for all the old views, and an even older shared layout.
#[test]
fn the_first_library_replaces_the_old_shared_columns() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library-columns.ini");
    let old = "[Layout]\nbuilt-in=files-simple\n[Widths]\nartist=155\n\
               [Layout Collection]\nbuilt-in=files-simple\n[Widths Collection]\ntitle=125\n\
               [Layout Library 2]\nbuilt-in=files-advanced\norder=title,artist\nshown=title\nsort=-title\n\
               [Widths Library 2]\ntitle=210\n\
               [Layout Library 4]\nbuilt-in=files-simple\nsort=artist,-album\n\
               [Widths Library 4]\nartist=240\n\
               [Layout Device]\nbuilt-in=files-simple\n[Widths Device]\ntitle=190\n\
               [Layout Tags]\nbuilt-in=files-simple\n[Widths Tags]\ntitle=180\n";
    fs::write(&path, old).unwrap();
    let grid = grid(&Custom::default());
    let first = LibraryId(2);
    let other = LibraryId(4);
    let artist = field(&grid, "artist");
    let title = field(&grid, "title");
    let album = field(&grid, "album");
    let mut views = FileLayouts::default();
    let view = FileView {
        additional: Some(other),
        libraries: vec![first, other],
    };
    let current = Current {
        grid: &grid,
        presets: &Table::Files.presets(),
        widths: &HashMap::new(),
    };
    // The first window opens directly in the additional library.
    let (layout, changed) = views.choose(&path, view, &current, &grid);
    assert!(changed);
    let layout = layout.unwrap();
    assert_eq!(layout.sorting, [(artist, false), (album, true)]);
    assert_eq!(layout.widths, HashMap::from([(artist, 240)]));
    let mut files = Grid::with_row_selection(Box::new(Records::new(
        "music".into(),
        Vec::new(),
        Custom::default(),
    )));
    files.start_with_layout(layout.order);
    files.set_sorting(layout.sorting);
    views
        .save(
            &path,
            &Current {
                grid: &files,
                presets: &layout.presets,
                widths: &layout.widths,
            },
        )
        .unwrap();
    let file = key_file::read(&path);
    assert_eq!(file.groups().len(), 4);
    assert!(file.has_group("Layout Library 4") && file.has_group("Widths Library 4"));
    assert_eq!(
        file.string("Layout Library 4", "sort").unwrap(),
        "artist,-album"
    );
    assert!(file.string("Layout", "sort").is_err());
    let shared = Layout::load(&path, Table::Files, &grid).unwrap();
    assert_eq!(shared.widths, HashMap::from([(title, 210)]));
    assert_eq!(shared.order[..2], [(title, true), (artist, false)]);
    assert_eq!(shared.sorting, []);
    assert_eq!(BUILT_IN[shared.presets.index()].key, "files-advanced");
}

#[test]
fn columns_that_could_not_be_read_stay() {
    let dir = tempfile::tempdir().unwrap();
    let grid = grid(&Custom::default());
    let mine = "[Layout]\norder=title,artist\nshown=title\n";
    let show = |path: &Path| {
        let layout = Layout::load(path, Table::Files, &grid);
        // The table shows the default ones instead, and one of them gets another width.
        let is_read = layout.is_ok();
        let layout = layout.unwrap_or_else(|_| Layout::first(path, Table::Files, &grid));
        let widths = HashMap::from([(field(&grid, "title"), 300)]);
        (is_read, Layout::save(path, &grid, &layout.presets, &widths))
    };

    let path = dir.path().join("library-columns.ini");
    fs::write(&path, mine).unwrap();
    let locked = Locked::new(&path);
    // Root can read it anyway.
    if locked.holds() {
        assert!(Layout::load(&path, Table::Files, &grid).is_err());
        drop(locked);
        let (_, saved) = show(&path);
        saved.unwrap_err();
        assert_eq!(fs::read_to_string(&path).unwrap(), mine);
    }

    // One that makes no sense is replaced, but not lost.
    let path = dir.path().join("columns.ini");
    let damaged = "order=title\n";
    fs::write(&path, damaged).unwrap();
    let (is_read, saved) = show(&path);
    assert!(!is_read && saved.is_ok());
    let copy = dir.path().join("columns.ini.damaged");
    assert_eq!(fs::read_to_string(copy).unwrap(), damaged);
    assert!(show(&path).0);
}
