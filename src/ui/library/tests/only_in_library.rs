//! Values that the files cannot hold: edit them in the tag editor, see and find them in the
//! library, and lose none of them by accident.

use std::{fs, path::Path};

use gtk::prelude::*;
use media_organizer::{
    folder::{COLUMNS, Column},
    grid::{CellId, FieldId, Position, RecordId},
    tags::{self, Custom, CustomTag, Field, Fields, Format, Location, NativeKey, Use},
};

use super::{
    Library, activate, build, field, forgetting, input, names, paths, refresh, respond, row,
    tag_settings::{edit, open_editor},
    text, wait_for, wait_for_library,
};

const ALBUM_ARTIST: Column = Column::Tag(Field::AlbumArtist);
const BPM: Column = Column::Tag(Field::Bpm);
const PERFORMER: Column = Column::Tag(Field::Performer);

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
    keep_performers_through_an_upgrade(app);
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
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, 2, 0);

    // RIFF INFO has no place for most tags, so WAV files usually get an ID3v2 tag too.
    let mut custom = library.custom_tags.current();
    let mut rules = custom.rules().clone();
    rules.choose(Format::Wav, Location::Id3, Use::Read);
    custom.set_rules(rules);
    library.custom_tags.replace(&custom).unwrap();
    keep_what_does_not_fit(&library, &files);
    find_it(&library);
    window.close();
    wait_for(|| !window.is_visible());

    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 2, 0);
    assert_eq!(text(&library, "b.wav", ALBUM_ARTIST), "Various");
    change_it(&library, &files);
    lose_nothing_unasked(&library, &files[1]);
    move_and_remove(&library);
    window.close();
    wait_for(|| !window.is_visible());
}

/// An index before version 18 did not know the order of the musicians in an ID3 tag. That the file
/// has another one is no reason to drop performers that only the library has.
fn keep_performers_through_an_upgrade(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let file = music.join("a.mp3");
    let fixture = "tests/fixtures/tone.mp3";
    fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join(fixture), &file).unwrap();
    let mut alone = Custom::default();
    let list = NativeKey::new(Location::Id3, "TMCL");
    alone.choose(Field::Performer, Some(vec![list]));
    let musicians = ["Tess (piano)", "Nia (bass)"].map(str::to_owned);
    let edits = Fields::from([(Field::Performer, musicians.into())]);
    tags::write(&file, &edits, &alone).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, 1, 0);
    let mut custom = library.custom_tags.current();
    let mut rules = custom.rules().clone();
    rules.choose(Format::Mp3, Location::Id3, Use::Read);
    custom.set_rules(rules);
    library.custom_tags.replace(&custom).unwrap();
    let (editor, _) = edit(&library, 1, PERFORMER, "June");
    wait_for(|| !editor.is_visible());
    wait_for(|| text(&library, "a.mp3", PERFORMER) == "June");
    window.close();
    wait_for(|| !window.is_visible());

    let index = rusqlite::Connection::open(&paths.database).unwrap();
    crate::testing::separate_musicians(&index, &[("bass", "Nia"), ("piano", "Tess")]);
    // No tag had the musicians either, so that the file had nothing in place of the value.
    let known = "DELETE FROM kept WHERE in_file = 1";
    assert_eq!(index.execute(known, []).unwrap(), 2);
    crate::testing::go_back(&index, 17);
    drop(index);
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 1, 0);
    assert_eq!(text(&library, "a.mp3", PERFORMER), "June");
    let title = Column::Tag(Field::Title);
    let (editor, _) = edit(&library, 1, title, "New");
    wait_for(|| !editor.is_visible());
    wait_for(|| text(&library, "a.mp3", title) == "New");
    assert_eq!(text(&library, "a.mp3", PERFORMER), "June");
    assert_eq!(text(&library, "a.mp3", Column::Kept), "Title; Performer");
    window.close();
    wait_for(|| !window.is_visible());
}

/// Such values have a mark before **Save**, and the library keeps them.
fn keep_what_does_not_fit(library: &Library, files: &[std::path::PathBuf; 2]) {
    // The app knows a field of RIFF INFO that one other program has.
    let no_place = "A save only updates the fields of this tag, and the file has none of them";
    let (window, view) = open_editor(library, 2);
    let cell = |record, column| CellId {
        record: RecordId(record),
        field: field(column),
    };
    let only_kept = format!("Only in the library: {no_place}");
    view.canvas.with_grid(|grid| {
        for record in [0, 1] {
            assert!(grid.edit(cell(record, ALBUM_ARTIST), "Various"));
        }
        let remarks = [0, 1].map(|record| grid.remark(cell(record, ALBUM_ARTIST)));
        assert_eq!(remarks, [None, Some(only_kept.as_str().into())]);
        assert!(grid.edit(cell(0, BPM), "120.6"));
        let whole = "Only in the library: M4A stores this only as a whole number";
        assert_eq!(grid.remark(cell(0, BPM)).as_deref(), Some(whole));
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

/// Further edits go where they fit.
fn change_it(library: &Library, files: &[std::path::PathBuf; 2]) {
    let (window, _) = edit(library, 2, ALBUM_ARTIST, "Nobody");
    wait_for(|| !window.is_visible());
    let shown = || ["a.m4a", "b.wav"].map(|name| text(library, name, ALBUM_ARTIST));
    wait_for(|| shown() == ["Nobody", "Nobody"]);
    let (window, _) = edit(library, 2, BPM, "90");
    wait_for(|| !window.is_visible());
    assert_eq!(stored(&files[0], Field::Bpm), ["90"]);
    wait_for(|| text(library, "a.m4a", Column::Kept).is_empty());
    assert_eq!(text(library, "b.wav", Column::Kept), "Album artist; BPM");

    // A custom tag without fields is always in the library only.
    let mut custom = library.custom_tags.current();
    let notes = library.custom_tags.next_id().unwrap();
    custom.insert(CustomTag {
        id: notes,
        name: "Notes".to_owned(),
        keys: Vec::new(),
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
        activate(library, "refresh");
        refresh::tests::opened("Refresh All").refresh.emit_clicked();
        respond(answer);
        wait_for_library(library, files, 0);
        if files == 2 {
            let gone = row(library, "b.wav");
            input::right_click_row(&library.canvas, gone).popdown();
            let detail = "The library forgets this file. Nothing on your drives changes.\n\nOnly \
                          the library has some values of 1 file. They are lost, and do not come \
                          back with a refresh.";
            forgetting::answer(library, "1 unavailable file", detail, "Cancel");
        }
    }
    assert_eq!(names(library), ["a.m4a"]);
}

/// The note kept in the index follows the folder, and the library warns about it on removal.
fn move_and_remove(library: &Library) {
    use super::{libraries::command, opened, widgets};

    command(library, 0, "My Library", "New Library");
    widgets::<gtk::Entry>(&opened("New Library"))[0].set_text("Live");
    respond("Create");
    wait_for(|| library.navigation.name() == "Live");
    command(library, 1, "Music", "Move to Library");
    respond("Move");
    wait_for(|| library.navigation.below(&["Live"]) == ["Music"]);
    assert_eq!(text(library, "a.m4a", Column::Kept), "Notes");
    command(library, 0, "Live", "Rename Library");
    widgets::<gtk::Entry>(&opened("Rename Library"))[0].set_text("Concerts");
    respond("Rename");
    wait_for(|| library.navigation.name() == "Concerts");
    assert_eq!(library.navigation.below(&["Concerts"]), ["Music"]);
    command(library, 0, "Concerts", "Remove Library");
    wait_for(|| {
        gtk::Window::list_toplevels().iter().any(|window| {
            widgets::<gtk::Label>(window).iter().any(|label| {
                label
                    .text()
                    .contains("Only the library has some values of 1 file. They are lost.")
            })
        })
    });
    respond("Cancel");
    assert_eq!(text(library, "a.m4a", Column::Kept), "Notes");
}
