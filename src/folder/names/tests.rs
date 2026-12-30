use std::{collections::HashSet, path::PathBuf};

use super::{
    super::tests::{broken, field, metadata, paths, tagged},
    *,
};
use crate::{
    tags::{CustomId, CustomTag, Fields, Location, NativeKey, TagKind},
    testing::not_text,
};

/// Options without a cleanup.
fn plain(folders: bool) -> Options {
    Options {
        cleanup: false,
        folders,
        ..Options::default()
    }
}

/// Custom tags with these names, stored in Vorbis comments.
fn custom(names: &[&str]) -> Custom {
    let tags = (0..).zip(names).map(|(id, name)| {
        let mut tag = CustomTag::named(CustomId(id), name);
        tag.keys = vec![NativeKey::new(Location::Vorbis, format!("KEY{id}"))];
        tag
    });
    tags.collect()
}

/// A grid of files whose tags are read, all selected.
fn grid(files: Vec<PathBuf>, tags: &[Fields], custom: Custom) -> Grid {
    let mut records = Records::new("/music".into(), files, custom);
    for (record, fields) in (0..).zip(tags) {
        records.set(RecordId(record), Ok(metadata(fields.clone())));
    }
    let mut grid = Grid::new(Box::new(records));
    grid.select_all();
    grid
}

fn title(text: &str) -> Fields {
    Fields::from([(Field::Title, vec![text.to_owned()])])
}

#[test]
fn match_literals_and_non_greedy_fields() {
    let parse = |pattern, folders| Pattern::parse(pattern, folders, &Custom::default());
    let values = |pattern, names: &[&str]| {
        let names: Vec<_> = names.iter().map(|&name| name.to_owned()).collect();
        let pattern = parse(pattern, true).unwrap();
        assert_eq!(pattern.names.len(), names.len());
        let values = pattern.values(&names)?.into_iter();
        Some(
            values
                .map(|(field, text)| (field, text.to_owned()))
                .collect::<Vec<_>>(),
        )
    };
    let found = |field, text: &str| (field, text.to_owned());
    let pattern = "%artist% [%%] %title%";
    assert_eq!(
        values(pattern, &["A [%] B [%] C"]).unwrap(),
        [found(Field::Artist, "A"), found(Field::Title, "B [%] C")]
    );
    assert_eq!(values(pattern, &["A % B"]), None);
    // Every name is matched as a whole.
    assert_eq!(
        values(
            "%album% (%date%)/CD %disc%/%track%%%%title%",
            &["A (2004)", "CD 02", "01%C"]
        ),
        Some(vec![
            found(Field::Album, "A"),
            found(Field::ReleaseDate, "2004"),
            found(Field::DiscNumber, "2"),
            found(Field::TrackNumber, "1"),
            found(Field::Title, "C"),
        ])
    );
    assert_eq!(values("Live/%title%", &["Live at home", "A"]), None);

    for bad in [
        "%unknown%",
        "%artist",
        "%%",
        "",
        "a/b",
        "%title%%title%",
        "%track:2%",
    ] {
        assert!(parse(bad, true).is_err(), "{bad}");
    }
    for bad in ["/%title%", "%title%/", "%album%//%title%"] {
        assert!(
            matches!(parse(bad, true), Err(PatternError::EmptyName)),
            "{bad}"
        );
    }
    assert!(matches!(
        parse("%album%/%title%", false),
        Err(PatternError::Folders)
    ));
}

#[test]
fn numbers_lose_leading_zeros() {
    for (text, expected) in [("007", "7"), ("00", "0"), ("7a", "7a"), ("A07", "A07")] {
        assert_eq!(strip_zeros(Field::TrackNumber, text), expected);
    }
    assert_eq!(strip_zeros(Field::Title, "007"), "007");
}

#[test]
fn every_text_column_has_a_placeholder() {
    let mut custom = custom(&[
        "Occasion",
        "Live set",
        "Liveset",
        "Liveset 2",
        "Track total",
        "albumartist",
        "Mood %",
        "%",
        "100% live/mono",
    ]);
    // They are listed in the user's order, which does not change them.
    custom.move_field(custom.order().len() - 1, 0);
    let mut all = HashSet::new();
    assert!(custom.columns().any(|field| field == Field::Pictures));
    assert!(!placeholders(&custom).any(|(name, _)| name == "Pictures"));
    assert_eq!(placeholders(&custom).count(), custom.text_columns().count());
    for (field, (name, placeholder)) in custom.text_columns().zip(placeholders(&custom)) {
        assert_eq!(name, custom.name(field));
        let pattern = Pattern::parse(&placeholder, false, &custom).unwrap();
        assert_eq!(pattern.fields, [field], "{placeholder}");
        assert!(all.insert(placeholder));
    }
    let built_in = |key, field| (key, field);
    let added = |key, id| (key, Field::Custom(CustomId(id)));
    for (key, expected) in [
        built_in("albumartist", Field::AlbumArtist),
        built_in("track", Field::TrackNumber),
        built_in("tracktotal", Field::TrackTotal),
        built_in("catalognumber", Field::CatalogNumber),
        added("occasion", 0),
        added("liveset", 1),
        // Each has its name if no other tag has it.
        added("liveset3", 2),
        added("liveset2", 3),
        added("tracktotal2", 4),
        added("albumartist2", 5),
        added("mood2", 6),
        added("tag", 7),
    ] {
        assert!(all.contains(&format!("%{key}%")), "{key}");
        assert_eq!(find(key, &custom), Some(expected), "{key}");
    }
    for (key, expected) in [
        built_in("Catalog number", Field::CatalogNumber),
        built_in("TITLE", Field::Title),
        built_in("totaltracks", Field::TrackTotal),
        // A custom tag with this name does not take it over.
        built_in("ALBUMARTIST", Field::AlbumArtist),
        added("OCCASION", 0),
        added("100 Live/Mono", 8),
    ] {
        assert_eq!(find(key, &custom), Some(expected), "{key}");
    }
    assert_eq!(find("", &custom), None);
    assert_eq!(find(" ", &custom), None);
    // A slash in a placeholder is not one between folders.
    let pattern = Pattern::parse("%100live/mono%", false, &custom).unwrap();
    assert_eq!(pattern.fields, [Field::Custom(CustomId(8))]);
}

#[test]
fn names_are_cleaned_up_and_read_from_the_end_of_the_path() {
    let rule = |action, text: &str| Rule {
        enabled: true,
        action,
        text: text.into(),
        replacement: " ".into(),
    };
    let mut options = Options {
        folders: true,
        ..Options::default()
    };
    options.rules.extend([
        rule(Action::StripEnd, " live"),
        // Only after the first rule has made the space.
        rule(Action::StripStart, "The "),
    ]);
    let files = paths(&["The_Artist/An_Album/01_-_A_Song_live.flac", "02_-_B.flac"]);
    let grid = grid(files, &[Fields::new(), Fields::new()], Custom::default());
    let pattern = "%artist%/%album%/%track% - %title%";
    let reader = Reader::new(&grid, pattern, options.clone()).unwrap();
    let reading = reader.read(&grid, RecordId(0)).unwrap();
    assert_eq!(
        reading.names,
        Names {
            original: "The_Artist/An_Album/01_-_A_Song_live".into(),
            cleaned: "Artist/An Album/01 - A Song".into(),
        }
    );
    let found = reading.found.unwrap();
    let texts: Vec<_> = found.iter().map(|found| found.new.as_str()).collect();
    assert_eq!(texts, ["Artist", "An Album", "1", "A Song"]);
    // The second is only in `/music`.
    let reading = reader.read(&grid, RecordId(1)).unwrap();
    assert_eq!(reading.found, Err(Skip::TooFewFolders));
    assert_eq!(reading.names.original, "music/02_-_B");

    // The names alone, without a pattern or the cleanup.
    options.cleanup = false;
    let reading = Reader::without_pattern(options)
        .read(&grid, RecordId(0))
        .unwrap();
    let name = "01_-_A_Song_live".to_owned();
    assert_eq!(
        reading,
        Reading {
            names: Names {
                original: name.clone(),
                cleaned: name
            },
            found: Ok(Vec::new())
        }
    );
}

/// A date does not show a month without its year, but has a value.
#[test]
fn a_month_that_is_known_is_not_replaced_unasked() {
    let month = Fields::from([(Field::ReleaseDate, vec!["XXXX-05".to_owned()])]);
    let files = paths(&["2004-06.flac", "2004.flac", "204.flac"]);
    let mut grid = grid(files, &[(); 3].map(|()| month.clone()), Custom::default());
    for (overwrite, expected) in [
        (
            false,
            [("2004-06", Outcome::Keep), ("2004-05", Outcome::Keep)],
        ),
        (
            true,
            [("2004-06", Outcome::Change), ("2004-05", Outcome::Change)],
        ),
    ] {
        let options = Options {
            overwrite,
            ..plain(false)
        };
        let reader = Reader::new(&grid, "%date%", options).unwrap();
        let read = |record| {
            let reading = reader.read(&grid, RecordId(record)).unwrap();
            let found = reading.found.unwrap().remove(0);
            assert_eq!(found.old, "");
            (found.new, found.outcome)
        };
        assert_eq!(
            [0, 1].map(read),
            expected.map(|(new, outcome)| (new.to_owned(), outcome))
        );
        assert_eq!(read(2), ("204".to_owned(), Outcome::Keep), "it is no date");
        let result = apply(&reader, &mut grid);
        assert_eq!(result.changed, if overwrite { 2 } else { 0 });
    }
    let mut dates: Vec<_> = grid.changes().collect();
    dates.sort_unstable_by_key(|(cell, _)| cell.record);
    let dates: Vec<_> = dates.into_iter().map(|(_, date)| date).collect();
    assert_eq!(dates, ["2004-06", "2004-05"], "as it said before");
}

#[test]
fn values_fill_empty_cells_unless_they_may_replace_others() {
    let files = paths(&[
        "1 - A.flac",
        "2 - B.flac",
        "3 - C.flac",
        "4 - D.flac",
        "5.flac",
    ]);
    let tags = [
        Fields::new(),
        title("Old"),
        title("Old"),
        title("D"),
        Fields::new(),
    ];
    let mut grid = grid(files, &tags, Custom::default());
    let cell = |record, field_of| CellId {
        record: RecordId(record),
        field: field(Column::Tag(field_of)),
    };
    let titles = |grid: &Grid| {
        (0..5)
            .map(|record| grid.value(cell(record, Field::Title)).into_owned())
            .collect::<Vec<_>>()
    };
    // An unsaved edit is kept, also one that cleared the cell.
    assert!(grid.edit(cell(2, Field::Title), ""));
    assert!(grid.edit(cell(0, Field::TrackNumber), "9"));
    let before = titles(&grid);
    let pattern = "%track% - %title%";
    let options = |overwrite| Options {
        overwrite,
        ..plain(false)
    };
    let outcomes = |grid: &Grid, reader: &Reader| -> Vec<_> {
        let readings = (0..5).map(|record| reader.read(grid, RecordId(record)).unwrap());
        let found = readings.map(|reading| reading.found);
        found
            .map(|found| found.map(|found| found.iter().map(|f| f.outcome).collect::<Vec<_>>()))
            .collect()
    };
    let reader = Reader::new(&grid, pattern, options(false)).unwrap();
    assert_eq!(reader.fields(), [Field::TrackNumber, Field::Title]);
    assert_eq!(
        outcomes(&grid, &reader),
        [
            Ok(vec![Outcome::Keep, Outcome::Change]),
            Ok(vec![Outcome::Change, Outcome::Keep]),
            Ok(vec![Outcome::Change, Outcome::Keep]),
            Ok(vec![Outcome::Change, Outcome::Same]),
            Err(Skip::NoMatch),
        ]
    );
    assert_eq!(titles(&grid), before, "reading changes nothing");
    let result = apply(&reader, &mut grid);
    assert_eq!((result.changed, result.kept, result.skipped), (4, 3, 1));
    assert_eq!(titles(&grid), ["A", "Old", "", "D", ""]);
    assert_eq!(grid.value(cell(0, Field::TrackNumber)), "9");
    assert_eq!(grid.undo(), 4);
    assert_eq!(titles(&grid), before);

    let reader = Reader::new(&grid, pattern, options(true)).unwrap();
    let result = apply(&reader, &mut grid);
    assert_eq!((result.changed, result.kept, result.skipped), (7, 0, 1));
    assert_eq!(titles(&grid), ["A", "B", "C", "D", ""]);
    assert_eq!(grid.value(cell(0, Field::TrackNumber)), "1");
    assert_eq!(grid.undo(), 7);
    assert_eq!(titles(&grid), before);
}

#[test]
fn files_that_cannot_take_values_say_why() {
    let mut files = paths(&["a.wav", "loading.flac", "unread.flac"]);
    files.push(not_text("b", ".flac").into());
    files.push(PathBuf::from(not_text("c", "")).join("d.flac"));
    let mut records = Records::new("/music".into(), files, custom(&["Occasion"]));
    records.set(RecordId(0), Ok(tagged(TagKind::Riff, Fields::new())));
    records.set(RecordId(2), Err(broken()));
    for record in [3, 4] {
        records.set(RecordId(record), Ok(metadata(Fields::new())));
    }
    let mut grid = Grid::new(Box::new(records));
    grid.select_all();
    let reader = Reader::new(&grid, "%Occasion%", plain(true)).unwrap();
    let found = |grid: &Grid, reader: &Reader, record| {
        let found = reader.read(grid, RecordId(record)).unwrap().found;
        found.map(|found| found[0].outcome)
    };
    assert_eq!(found(&grid, &reader, 0), Ok(Outcome::NoPlace));
    assert_eq!(found(&grid, &reader, 1), Err(Skip::Loading));
    assert_eq!(found(&grid, &reader, 2), Err(Skip::Unreadable));
    assert_eq!(found(&grid, &reader, 3), Err(Skip::NotText));
    // Only names that the pattern reads have to be text.
    assert_eq!(found(&grid, &reader, 4), Ok(Outcome::Change));
    let folders = Reader::new(&grid, "%album%/%occasion%", plain(true)).unwrap();
    assert_eq!(found(&grid, &folders, 4), Err(Skip::NotText));

    let result = apply(&reader, &mut grid);
    assert_eq!((result.changed, result.skipped), (1, 3));
    // That a file could not be read is listed already.
    let records = grid.source::<Records>().unwrap();
    let issues = records.issues();
    let issues: Vec<_> = issues
        .iter()
        .map(|(issue, record)| (issue.reason().into_owned(), record.0))
        .collect();
    assert_eq!(issues.len(), 3);
    assert_eq!(issues[0], (Skip::Loading.reason().to_owned(), 1));
    assert_eq!(issues[2], (Skip::NotText.reason().to_owned(), 3));

    // The others are left alone.
    let reader = Reader::new(&grid, "%title%", plain(false)).unwrap();
    let result = reader.apply(&mut grid, &[RecordId(4)]);
    assert_eq!((result.changed, result.skipped), (1, 0));
}

/// Set the tags of the selected files.
fn apply(reader: &Reader, grid: &mut Grid) -> Conversion {
    let records = grid.touched_records();
    reader.apply(grid, &records)
}

#[test]
fn old_custom_tags_keep_their_placeholders() {
    for (name, field) in [
        ("Rating", Field::Rating),
        ("Track gain", Field::ReplayGainTrackGain),
        ("Album subtitle", Field::AlbumSubtitle),
        ("Album version", Field::AlbumVersion),
        ("Recording website", Field::RecordingWebsite),
        ("Source website", Field::SourceWebsite),
        ("Label website", Field::LabelWebsite),
        ("Radio station website", Field::RadioWebsite),
        ("Purchase information", Field::PurchaseInfo),
        ("Payment website", Field::PaymentWebsite),
        ("Release series", Field::ReleaseSeries),
    ] {
        let mut custom = custom(&[name]);
        custom.set_hidden(field, false);
        assert_eq!(find(name, &custom), Some(Field::Custom(CustomId(0))));
        assert_eq!(find(&format!("{name}2"), &custom), Some(field));
    }
}

#[test]
fn hidden_tags_are_neither_offered_nor_accepted() {
    let mut tags = Custom::default();
    tags.set_hidden(Field::Artist, true);
    assert!(!placeholders(&tags).any(|(name, _)| name == "Artist"));
    assert_eq!(find("artist", &tags), None);
    tags.set_hidden(Field::Artist, false);
    assert_eq!(find("artist", &tags), Some(Field::Artist));
}
