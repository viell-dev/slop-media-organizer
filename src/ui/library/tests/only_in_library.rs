//! Values that the files cannot hold: edit them in the tag editor, see and find them in the
//! library, and lose none of them by accident.

use std::{fs, path::Path};

use gtk::prelude::*;
use slop_media_organizer::{
    folder::{COLUMNS, Column},
    grid::{CellId, FieldId, Position, RecordId},
    tags::{self, Custom, CustomTag, Field, TagKind},
};

use super::{
    Library, activate, build, field, names, opened, paths, refresh, respond, row, settled,
    tag_settings::{edit, listed, open_editor, press},
    text, wait_for,
};
use crate::ui::editor::conflicts;

const ALBUM_ARTIST: Column = Column::Tag(Field::AlbumArtist);
const BPM: Column = Column::Tag(Field::Bpm);

/// The values of a field in a file.
fn stored(path: &Path, field: Field) -> Vec<String> {
    let mut data = tags::read(path, &Custom::default()).unwrap();
    data.fields.remove(&field).unwrap_or_default()
}

/// What the list in view has to say about a value.
fn remark(library: &Library, name: &str, column: Column) -> Option<String> {
    let row = row(library, name);
    library.canvas.read_grid(|grid| {
        let record = grid.cell(Position { row, column: 0 }).record;
        let cell = CellId {
            record,
            field: field(column),
        };
        grid.remark(cell).map(std::borrow::Cow::into_owned)
    })
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let files = ["a.m4a", "b.wav"].map(|name| music.join(name));
    for path in &files {
        let fixture = Path::new("tone").with_extension(path.extension().unwrap());
        fs::copy(fixtures.join(fixture), path).unwrap();
    }
    // The folder is not empty without them, so that they can be missing from it.
    fs::write(music.join("notes.txt"), "").unwrap();
    let wave = tags::read(&files[1], &Custom::default()).unwrap();
    assert_eq!(wave.tag, TagKind::Riff);
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for(|| settled(&library, 2, 0));

    keep_what_does_not_fit(&library, &files);
    find_it(&library);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 2, 0));
    assert_eq!(text(&library, "b.wav", ALBUM_ARTIST), "Various");
    change_it(&library, &files);
    lose_nothing_unasked(&library, &files[1]);
    window.close();
    wait_for(|| !window.is_visible());
}

/// **Save** lists such values first, and the library keeps them.
fn keep_what_does_not_fit(library: &Library, files: &[std::path::PathBuf; 2]) {
    let folder = files[0].parent().unwrap().display();
    let before = files.each_ref().map(|path| fs::read(path).unwrap());
    let (window, view) = edit(library, 2, ALBUM_ARTIST, "Various");
    let question = opened(conflicts::KEPT.title);
    let no_place = "RIFF INFO has no place for this tag";
    assert_eq!(
        listed(&question),
        [
            "b.wav: Album artist",
            &format!("{folder}\nLibrary: Various\n{no_place}"),
        ]
    );
    press(&question, "_Cancel");
    wait_for(|| view.status.text() == "Save cancelled");
    let after = files.each_ref().map(|path| fs::read(path).unwrap());
    assert!(after == before, "nothing was written");

    let cell = |record, column| CellId {
        record: RecordId(record),
        field: field(column),
    };
    let only_kept = format!("Only in the library: {no_place}");
    view.canvas.with_grid(|grid| {
        let remarks = [0, 1].map(|record| grid.remark(cell(record, ALBUM_ARTIST)));
        assert_eq!(remarks, [None, Some(only_kept.as_str().into())]);
        assert!(grid.edit(cell(0, BPM), "120.6"));
        assert!(grid.edit(cell(1, Column::Tag(Field::Title)), "Wave"));
        // A mistake is one for the library too.
        assert!(grid.edit(cell(1, Column::Tag(Field::ReleaseDate)), "2004-02-31"));
        assert!(
            grid.invalid_reason(cell(1, Column::Tag(Field::ReleaseDate)))
                .is_some()
        );
        assert_eq!(grid.undo(), 1);
    });
    window.activate_action("batch.save", None).unwrap();
    let question = opened(conflicts::KEPT.title);
    let whole = "M4A stores BPM as a whole number from 1 to 32767";
    assert_eq!(
        listed(&question)[..2],
        [
            "a.m4a: BPM".to_owned(),
            format!("{folder}\nLibrary: 120.6\nFile: (empty) → 121\n{whole}"),
        ]
    );
    press(&question, "_Keep and Save");
    wait_for(|| !window.is_visible());
    assert_eq!(stored(&files[0], Field::AlbumArtist), ["Various"]);
    assert_eq!(stored(&files[0], Field::Bpm), ["121"]);
    assert_eq!(stored(&files[1], Field::Title), ["Wave"]);
    assert_eq!(stored(&files[1], Field::AlbumArtist), [""; 0]);

    wait_for(|| text(library, "b.wav", Column::Tag(Field::Title)) == "Wave");
    let shown = ["a.m4a", "b.wav"]
        .map(|name| [ALBUM_ARTIST, BPM, Column::Kept].map(|column| text(library, name, column)));
    assert_eq!(shown[0], ["Various", "120.6", "BPM"]);
    assert_eq!(shown[1], ["Various", "", "Album artist"]);
    assert_eq!(remark(library, "b.wav", ALBUM_ARTIST), Some(only_kept));
    assert_eq!(remark(library, "a.m4a", ALBUM_ARTIST), None);
}

/// A search takes these values for those of the files.
fn find_it(library: &Library) {
    library.search.set_text("various wav");
    wait_for(|| names(library) == ["b.wav"]);
    library.search.set_text("");
    wait_for(|| names(library) == ["a.m4a", "b.wav"]);
}

/// Further edits go where they fit, without asking again about a tag that is known to be only in
/// the library.
fn change_it(library: &Library, files: &[std::path::PathBuf; 2]) {
    let (window, _) = edit(library, 2, ALBUM_ARTIST, "Nobody");
    wait_for(|| !window.is_visible());
    let shown = || ["a.m4a", "b.wav"].map(|name| text(library, name, ALBUM_ARTIST));
    wait_for(|| shown() == ["Nobody", "Nobody"]);
    let (window, _) = edit(library, 2, BPM, "90");
    let question = opened(conflicts::KEPT.title);
    assert_eq!(listed(&question)[0], "b.wav: BPM", "the other one fits now");
    press(&question, "_Keep and Save");
    wait_for(|| !window.is_visible());
    assert_eq!(stored(&files[0], Field::Bpm), ["90"]);
    wait_for(|| text(library, "a.m4a", Column::Kept).is_empty());
    assert_eq!(text(library, "b.wav", Column::Kept), "Album artist; BPM");

    // A custom tag without fields is always in the library only, which needs no question.
    let mut custom = library.custom_tags.current();
    let notes = library.custom_tags.next_id().unwrap();
    custom.insert(CustomTag {
        id: notes,
        name: "Notes".to_owned(),
        keys: Default::default(),
    });
    library.custom_tags.replace(&custom).unwrap();
    let before = fs::read(&files[0]).unwrap();
    let notes = FieldId(COLUMNS.len());
    let (window, view) = open_editor(library, 2);
    view.canvas.with_grid(|grid| {
        let record = RecordId(0);
        let cell = CellId {
            record,
            field: notes,
        };
        assert!(grid.edit(cell, "Lent to a friend"));
    });
    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
    let shown = |record| {
        let record = RecordId(record);
        let cell = CellId {
            record,
            field: notes,
        };
        library
            .canvas
            .read_grid(|grid| grid.value(cell).into_owned())
    };
    wait_for(|| shown(0) == "Lent to a friend");
    assert_eq!(text(library, "a.m4a", Column::Kept), "Notes");
    assert!(
        fs::read(&files[0]).unwrap() == before,
        "it has no place for them"
    );
}

/// A missing file stays with values that only the library has until the user agrees.
fn lose_nothing_unasked(library: &Library, path: &Path) {
    fs::remove_file(path).unwrap();
    for (answer, files) in [("Keep", 2), ("Remove from Library", 1)] {
        activate(library, "refresh-all");
        refresh::tests::opened("Refresh All").refresh.emit_clicked();
        respond(answer);
        wait_for(|| settled(library, files, 0));
    }
    assert_eq!(names(library), ["a.m4a"]);
}
