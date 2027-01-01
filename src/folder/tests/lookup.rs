use super::{
    super::lookup::{Choices, Preview, Selection},
    splits::{SPLIT, edits, songs},
    *,
};
use crate::musicbrainz::{Edition, Release, Track, Values};

fn album() -> Release {
    Release {
        edition: Edition {
            tags: Values::from([(Field::Album, vec!["Harbor".into()])]),
            ..Edition::default()
        },
        tracks: vec![
            Track {
                tags: Values::from([
                    (Field::Title, vec!["First".into()]),
                    (Field::Composer, vec!["A; B".into(), "C".into()]),
                    (Field::Artist, vec!["Nora Vale feat. Tom Reed".into()]),
                    (Field::ArtistSplit, vec![SPLIT.into()]),
                ]),
                ..Track::default()
            },
            Track {
                tags: Values::from([(Field::Title, vec!["Second".into()])]),
                ..Track::default()
            },
        ],
        incomplete: false,
    }
}

#[test]
fn preview_and_undo_count_a_split_and_its_text_once() {
    let mut grid = songs([&[(Field::Title, &["Old"])], &[(Field::Title, &["Removed"])]]);
    grid.select_all();
    let cleared = CellId {
        record: RecordId(1),
        field: field(Column::Tag(Field::Title)),
    };
    grid.edit(cleared, "");
    let selection = Selection::new(&grid);
    let mut choices = Choices::default();
    let matches = [Some(0), Some(1)];
    let preview = |grid: &Grid, choices: &Choices| {
        Preview::new(grid, &selection, &album(), &matches, 1, choices, None)
    };
    let first = preview(&grid, &choices);
    assert_eq!(first.rows[&Field::Composer].new, "");
    assert_eq!(first.rows[&Field::Title].changes, 0);
    assert_eq!(first.cells(), 4);
    assert_eq!(first.files, 2);
    assert_eq!(first.apply(&mut grid), 4);
    assert!(!edits(&grid).contains_key(&Field::ArtistSplit));
    assert_eq!(edits(&grid)[&Field::Composer], ["A; B", "C"]);
    assert_eq!(preview(&grid, &choices).cells(), 0);
    grid.undo();
    choices.overwrite = true;
    choices.take.insert(Field::ArtistSplit);
    let all = preview(&grid, &choices);
    assert_eq!(all.cells(), 6);
    assert_eq!(all.apply(&mut grid), 6);
    assert_eq!(edits(&grid)[&Field::ArtistSplit], [SPLIT]);
    assert_eq!(grid.value(cleared), "Second");
    grid.undo();
    assert!(edits(&grid).is_empty());
    assert!(grid.is_pending(cleared));
    assert_eq!(grid.value(cleared), "");
}

#[test]
fn selected_ids_match_the_same_track_after_a_save_even_if_the_recording_repeats() {
    use crate::{musicbrainz::match_tracks, tags};
    let release = "11111111-2222-3333-4444-555555555555";
    let track = "22222222-2222-3333-4444-555555555555";
    let recording = "33333333-2222-3333-4444-555555555555";
    let artists = [
        "44444444-2222-3333-4444-555555555555",
        "55555555-2222-3333-4444-555555555555",
    ];
    let mut album = album();
    album.edition.tags = Values::from([(Field::MbReleaseId, vec![release.into()])]);
    for song in &mut album.tracks {
        song.recording = recording.into();
    }
    album.tracks[1].id = track.into();
    album.tracks[1].tags = Values::from([
        (Field::MbReleaseTrackId, vec![track.into()]),
        (Field::MbRecordingId, vec![recording.into()]),
        (Field::MbArtistId, artists.map(String::from).to_vec()),
    ]);
    let mut grid = songs([&[]]);
    grid.select_all();
    let selection = Selection::new(&grid);
    let mut choices = Choices::default();
    let preview =
        |choices: &Choices| Preview::new(&grid, &selection, &album, &[Some(1)], 0, choices, None);
    assert_eq!(preview(&choices).cells(), 4);
    choices.take.remove(&Field::MbArtistId);
    assert_eq!(preview(&choices).cells(), 3);
    choices.take.insert(Field::MbArtistId);
    preview(&choices).apply(&mut grid);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.flac");
    fs::copy("tests/fixtures/tone.flac", &path).unwrap();
    tags::write(&path, &edits(&grid), &Custom::default()).unwrap();
    grid.undo();
    assert!(edits(&grid).is_empty());
    let saved = tags::read(&path, &Custom::default()).unwrap();
    assert_eq!(saved.fields[&Field::MbArtistId], artists);
    let mut records = Records::new(PathBuf::new(), vec![path], Custom::default());
    records.set(RecordId(0), Ok(saved));
    let mut reopened = Grid::new(Box::new(records));
    reopened.select_all();
    let selection = Selection::new(&reopened);
    assert_eq!(selection.id, release);
    let file = &selection.files[0].song;
    assert_eq!(file.recording, recording);
    assert_eq!(
        match_tracks(std::slice::from_ref(file), &album.tracks),
        [Some(1)]
    );
}

#[test]
fn keep_existing_splits_and_ignore_hidden_tags() {
    let mut grid = songs([&[
        (Field::Artist, &["Nora Vale feat. Tom Reed"]),
        (Field::ArtistSplit, &[SPLIT]),
        (
            Field::MbReleaseId,
            &["11111111-2222-3333-4444-555555555555"],
        ),
    ]]);
    let mut custom = Custom::default();
    custom.set_hidden(Field::Composer, true);
    grid.update_source::<Records, _>(|records| records.set_custom(&custom));
    grid.select_all();
    let selection = Selection::new(&grid);
    assert_eq!(selection.id, "11111111-2222-3333-4444-555555555555");
    let mut album = album();
    let tags = &mut album.tracks[0].tags;
    tags.insert(Field::Artist, vec!["Other".into()]);
    tags.remove(&Field::ArtistSplit);
    let choices = Choices {
        overwrite: true,
        ..Choices::default()
    };
    let preview = Preview::new(&grid, &selection, &album, &[Some(0)], 0, &choices, None);
    assert!(!preview.rows.contains_key(&Field::Composer));
    assert_eq!(preview.rows[&Field::Artist].changes, 0);
    preview.apply(&mut grid);
    assert!(!edits(&grid).contains_key(&Field::Artist));
}

#[test]
fn selected_subtracks_use_their_own_lengths_and_exclude_the_recording() {
    use crate::subtracks::{self, Beside};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.flac");
    let cue = "FILE \"live.flac\" WAVE\nTRACK 01 AUDIO\n TITLE \"One\"\n INDEX 01 00:01:00\nTRACK 02 AUDIO\n TITLE \"Two\"\n INDEX 01 03:00:00\n";
    fs::write(path.with_extension("cue"), cue).unwrap();
    let beside = Beside::read(&path).unwrap().unwrap();
    let data = metadata(Fields::default());
    let songs = subtracks::list(data.in_file(), Some(&beside), data.properties.duration());
    let opened = Opened {
        file: true,
        songs,
        expanded: true,
    };
    let mut records = Records::new(PathBuf::new(), vec![path], Custom::default())
        .with_library(vec![Some(Kept::default())])
        .with_songs(vec![opened]);
    records.set_sheet(RecordId(0), Some(beside));
    records.set(RecordId(0), Ok(data));
    let mut grid = Grid::new(Box::new(records));
    grid.set_expanded(RecordId(0), true);
    grid.select_all();
    let selection = Selection::new(&grid);
    assert_eq!(selection.files.len(), 2);
    assert_eq!(selection.files[0].song.length, Some(179_000));
    let preview = Preview::new(
        &grid,
        &selection,
        &album(),
        &[Some(0), None],
        0,
        &Choices::default(),
        None,
    );
    assert_eq!(preview.files, 1);
    assert_eq!(preview.rows[&Field::Album].library, 1);
    preview.apply(&mut grid);
    assert!(grid.changes().all(|(id, _)| id.record == RecordId(1)));
}
