//! **Settings**: the page about which tags a save writes, and what the tag editor says about them.

use std::{fs, path::Path};

use gtk::prelude::*;
use slop_media_organizer::{
    folder::{Column, Records},
    grid::{CellId, RecordId},
    tags::{self, Custom, Field, Fields, TagKind},
};

use super::{
    Library, build, field, paths,
    settings::Dialog,
    settled,
    tag_settings::{edit, open_editor},
    text, wait_for,
};

const TITLE: Column = Column::Tag(Field::Title);
const FILES: [&str; 3] = ["a.mp3", "b.mp3", "c.mp3"];
const LONG: &str = "A title of more than thirty characters";

/// The choices on the page, from the top: the version of new tags, then one for each other tag.
fn choices(dialog: &Dialog) -> Vec<u32> {
    let choices = dialog.page::<gtk::DropDown>().into_iter();
    choices.map(|choice| choice.selected()).collect()
}

fn open(library: &Library) -> Dialog {
    let dialog = Dialog::open(library);
    dialog.choose_advanced("Metadata in Files");
    dialog
}

fn choose(dialog: &Dialog, row: usize, choice: u32) {
    dialog.page::<gtk::DropDown>()[row].set_selected(choice);
}

/// The kind of tag that a file has, and the titles in it and in its `ID3v1` tag.
fn stored(path: &Path) -> (TagKind, String, Option<String>) {
    let data = tags::read(path, &Custom::default()).unwrap();
    let title = data.fields.get(&Field::Title);
    let title = title.map_or_else(String::new, |values| values.join("; "));
    let legacy = data.others.get(&TagKind::Id3v1);
    let legacy = legacy.map(|items| items.get("Title").join("; "));
    (data.tag, title, legacy)
}

/// Edit files with an `ID3v1` tag that agrees, with one that does not, and without any tag.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
    let fixture = fs::read(fixture).unwrap();
    let files = FILES.map(|name| music.join(name));
    for (path, legacy) in files.iter().zip(["Old", "Other title"]) {
        let mut tag = b"TAG".to_vec();
        tag.extend(legacy.as_bytes());
        tag.resize(128, 0);
        fs::write(path, [&fixture[..], &tag].concat()).unwrap();
        let title = Fields::from([(Field::Title, vec!["Old".to_owned()])]);
        tags::write(path, &title, &Custom::default()).unwrap();
    }
    // The fixture starts with an empty tag.
    fs::write(&files[2], &fixture[20..]).unwrap();

    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for(|| settled(&library, 3, 0));
    page(&library);
    saves(&library, &files);
    removes(&library, &files);
    window.close();
    wait_for(|| !window.is_visible());

    // The next start has the same choices.
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 3, 0));
    let dialog = open(&library);
    assert_eq!(choices(&dialog), [1, 3, 0, 0, 0]);
    dialog.button("_Close").emit_clicked();
    wait_for(|| !dialog.window.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}

/// Choices wait for **Apply**, also while another page is in view.
fn page(library: &Library) {
    let dialog = open(library);
    assert_eq!(choices(&dialog), [0; 5], "other tags are left untouched");
    assert!(!dialog.button("_Apply").is_sensitive());
    choose(&dialog, 2, 2);
    assert!(dialog.button("_Apply").is_sensitive());
    dialog.choose("Audio");
    dialog.choose("Metadata in Files");
    assert_eq!(choices(&dialog), [0, 0, 2, 0, 0]);
    dialog.button("_Cancel").emit_clicked();
    wait_for(|| !dialog.window.is_visible());

    let dialog = open(library);
    assert_eq!(choices(&dialog), [0; 5], "nothing was applied");
    choose(&dialog, 0, 1);
    choose(&dialog, 1, 2);
    dialog.button("_Reset Page").emit_clicked();
    assert_eq!(choices(&dialog), [0; 5]);
    assert!(!dialog.button("_Apply").is_sensitive());
    choose(&dialog, 0, 1);
    choose(&dialog, 1, 1);
    dialog.finish();
}

/// A save edits the `ID3v1` tags that are there, with what they have room for.
fn saves(library: &Library, files: &[std::path::PathBuf; 3]) {
    let short = &LONG[..30];
    let (window, _) = edit(library, 3, TITLE, LONG);
    wait_for(|| !window.is_visible());
    let with = |kind, legacy: Option<&str>| (kind, LONG.to_owned(), legacy.map(str::to_owned));
    assert_eq!(
        files.each_ref().map(|path| stored(path)),
        [
            with(TagKind::Id3v24, Some(short)),
            with(TagKind::Id3v24, Some(short)),
            with(TagKind::Id3v23, None),
        ],
        "only the file without a tag gets the chosen version"
    );
    wait_for(|| FILES.iter().all(|name| text(library, name, TITLE) == LONG));

    let (window, _) = edit(library, 3, TITLE, "New");
    wait_for(|| !window.is_visible());
    let legacy = files.each_ref().map(|path| stored(path).2);
    assert_eq!(
        legacy,
        [Some("New".to_owned()), Some("New".to_owned()), None]
    );
    wait_for(|| FILES.iter().all(|name| text(library, name, TITLE) == "New"));
}

/// A save takes the `ID3v1` tags out. The issues say before what only they have.
fn removes(library: &Library, files: &[std::path::PathBuf; 3]) {
    let dialog = open(library);
    choose(&dialog, 1, 3);
    dialog.finish();
    let (window, view) = open_editor(library, 3);
    assert_eq!(view.issues.count(), 0, "nothing is edited");
    for record in 0..3 {
        let cell = CellId {
            record: RecordId(record),
            field: field(TITLE),
        };
        view.canvas
            .with_grid(|grid| assert!(grid.edit(cell, "Last")));
        // The third file has no such tag.
        wait_for(|| view.issues.count() == [1, 2, 2][record as usize]);
    }
    let issues = view
        .canvas
        .read_grid(|grid| grid.source::<Records>().unwrap().issues());
    let (issue, record) = &issues[1];
    assert_eq!(*record, RecordId(1));
    assert_eq!(issue.title(), "Save removes values: b.mp3");
    assert_eq!(
        issue.reason(),
        "The ID3v1 tag is removed, with values that the editor does not show"
    );
    // The tags end in a zero, which is the number of a genre.
    assert_eq!(issue.detail().as_deref(), Some("Genre: Blues"));
    // The cell gets a value in its place, and loses it again.
    let genre = CellId {
        record: RecordId(1),
        field: field(Column::Tag(Field::Genre)),
    };
    view.canvas
        .with_grid(|grid| assert!(grid.edit(genre, "Jazz")));
    wait_for(|| view.issues.count() == 1);
    let action = |name| view.canvas.activate_action(name, None).unwrap();
    action("grid.undo");
    wait_for(|| view.issues.count() == 2);
    action("grid.undo");
    action("grid.undo");
    wait_for(|| view.issues.count() == 1);
    action("grid.redo");
    action("grid.redo");
    wait_for(|| view.issues.count() == 2);

    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
    for path in files {
        let (_, title, legacy) = stored(path);
        assert_eq!((&title[..], legacy), ("Last", None));
    }
    wait_for(|| {
        FILES
            .iter()
            .all(|name| text(library, name, TITLE) == "Last")
    });

    // Nothing is left to lose.
    let (window, view) = edit(library, 3, TITLE, "New");
    assert_eq!(view.issues.count(), 0);
    wait_for(|| !window.is_visible());
}
