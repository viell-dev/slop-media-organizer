//! **Settings**: the page about the metadata in files, what a save does with that, and what the tag
//! editor says about it.

use std::{
    fs,
    path::{Path, PathBuf},
};

use gtk::{gdk, prelude::*};
use lofty::{
    ape::{ApeItem, ApeTag},
    config::WriteOptions,
    tag::{ItemValue, TagExt},
};
use media_organizer::{
    folder::{Column, Records},
    grid::{CellId, RecordId},
    tags::{self, Custom, CustomId, CustomTag, Field, Fields, Format, Location, TagKind},
};

use super::{
    Library, build, enabled, field, paths,
    settings::Dialog,
    settled,
    tag_dialog::{choose, chosen, options},
    tag_settings::{edit, open_editor},
    text, wait_for, wait_for_library,
};
use crate::ui::widgets;

const TITLE: Column = Column::Tag(Field::Title);
const FILES: [&str; 3] = ["a.mp3", "b.mp3", "c.mp3"];
const LONG: &str = "A title of more than thirty characters";
const UNMAPPED: &str = "Remove all unmapped fields";

fn open(library: &Library) -> Dialog {
    let dialog = Dialog::open(library);
    dialog.choose_advanced("Metadata in Files");
    dialog
}

/// The choices on the page, from the top.
fn choices(dialog: &Dialog) -> Vec<gtk::DropDown> {
    dialog.page()
}

/// What is chosen in each.
fn all(dialog: &Dialog) -> Vec<String> {
    choices(dialog).iter().map(chosen).collect()
}

/// The choice for a kind of metadata in a format. Those for metadata that does not belong and for
/// the version of `ID3v2` come after these.
fn choice(dialog: &Dialog, format: Format, location: Location) -> gtk::DropDown {
    let formats = Format::ALL.into_iter();
    let mut rows = formats.flat_map(|format| {
        let metadata = format.metadata().iter();
        metadata.map(move |(location, _)| (format, *location))
    });
    let row = rows.position(|row| row == (format, location));
    choices(dialog).remove(row.unwrap())
}

fn version(dialog: &Dialog) -> gtk::DropDown {
    choices(dialog).pop().unwrap()
}

/// The kind of `ID3v2` tag that a file has, and the titles in it and in its `ID3v1` tag.
fn stored(path: &Path) -> (TagKind, String, Option<String>) {
    let tags = tags::read(path, &Custom::default()).unwrap().tags;
    let title = |location, key| {
        let (kind, items) = tags.get(location)?;
        Some((kind, items.get(key).join("; ")))
    };
    let (kind, new) = title(Location::Id3, "TIT2").unwrap();
    (
        kind,
        new,
        title(Location::Id3v1, "Title").map(|(_, old)| old),
    )
}

/// How many values the first file has in a field that no tag has.
fn extra(path: &Path) -> usize {
    let tags = tags::read(path, &Custom::default()).unwrap().tags;
    tags.get(Location::Id3).unwrap().1.get("TXXX:EXTRA").len()
}

/// Files with an `ID3v1` tag that agrees, with one that does not, and without any tag. The first
/// also has a field that no tag has.
fn files(music: &Path) -> [PathBuf; 3] {
    fs::create_dir(music).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
    let fixture = fs::read(fixture).unwrap();
    let files = FILES.map(|name| music.join(name));
    let mut other = Custom::default();
    other.insert(CustomTag::named(CustomId(9), "EXTRA"));
    for (path, legacy) in files.iter().zip(["Old", "Other title"]) {
        let mut title = Fields::from([(Field::Title, vec!["Old".to_owned()])]);
        if *path == files[0] {
            title.insert(Field::Custom(CustomId(9)), vec!["Other program".to_owned()]);
        }
        fs::write(path, &fixture).unwrap();
        tags::write(path, &title, &other).unwrap();
        let mut tag = b"TAG".to_vec();
        tag.extend(legacy.as_bytes());
        tag.resize(128, 0);
        fs::write(path, [&fs::read(path).unwrap()[..], &tag].concat()).unwrap();
    }
    // The fixture starts with an empty tag.
    fs::write(&files[2], &fixture[20..]).unwrap();
    files
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let files = [dir.path().join("Music"), dir.path().join("Other")].map(|music| files(&music));
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(dir.path().join("Music")));
    window.present();
    wait_for_library(&library, 3, 0);
    page(&library);
    follows(&library);
    saves(&library, &files[0]);
    let first = files[0][0].parent().unwrap();
    fs::remove_dir_all(first).unwrap();
    fs::rename(files[1][0].parent().unwrap(), first).unwrap();
    window.close();
    wait_for(|| !window.is_visible());

    // The next start has the same choices, and finds the other files.
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| settled(&library, 3, 0) && text(&library, "a.mp3", TITLE) == "Old");
    let dialog = open(&library);
    assert_eq!(chosen(&version(&dialog)), "ID3v2.3");
    let old = choice(&dialog, Format::Mp3, Location::Id3v1);
    assert_eq!(chosen(&old), "Read and remove");
    choose(&old, "Remove");
    dialog.finish();
    removes(&library, &files[0]);
    strips(&library, &files[0]);
    moves(&library, &files[0]);
    window.close();
    wait_for(|| !window.is_visible());
}

/// Choices wait for **Apply**, also while another page is in view.
fn page(library: &Library) {
    let dialog = open(library);
    let usual = all(&dialog);
    let row = |location| choice(&dialog, Format::Mp3, location);
    let rows = Format::ALL.map(|format| format.metadata().len());
    assert_eq!(usual.len(), rows.iter().sum::<usize>() + 2);
    assert_eq!(
        chosen(&choice(&dialog, Format::OggFlac, Location::Vorbis)),
        "Read and write"
    );
    let tak = |location| chosen(&choice(&dialog, Format::Tak, location));
    assert_eq!(tak(Location::Ape), "Read and write");
    assert_eq!(tak(Location::Id3v1), "Read only");
    let tta = |location| chosen(&choice(&dialog, Format::Tta, location));
    assert_eq!(tta(Location::Id3), "Read and write");
    assert_eq!(tta(Location::Ape), "Read and update");
    for location in [Location::Id3, Location::Riff] {
        assert_eq!(
            chosen(&choice(&dialog, Format::Rf64, location)),
            "Read and write"
        );
    }
    assert_eq!(chosen(&row(Location::Id3)), "Read and write");
    assert_eq!(chosen(&row(Location::Id3v1)), "Read and update");
    let written = options(&row(Location::Id3v1));
    let others = options(&row(Location::Lyrics3));
    assert_eq!((written.len(), others.len()), (6, 4));
    assert_eq!(others, written[2..], "nothing writes such a tag");
    assert!(!dialog.button("_Apply").is_sensitive());
    choose(&row(Location::Lyrics3), "Remove");
    assert!(dialog.button("_Apply").is_sensitive());
    dialog.choose("Audio");
    dialog.choose("Metadata in Files");
    assert_eq!(chosen(&row(Location::Lyrics3)), "Remove");
    dialog.button("_Cancel").emit_clicked();
    wait_for(|| !dialog.window.is_visible());

    let dialog = open(library);
    assert_eq!(all(&dialog), usual, "nothing was applied");
    let unmapped = dialog.check(UNMAPPED);
    let label = widgets::<gtk::Label>(&unmapped).remove(0);
    assert_eq!(label.mnemonic_keyval(), gdk::Key::u);
    assert!(!unmapped.is_active());
    for choice in choices(&dialog) {
        choice.set_selected(u32::from(choice.selected() == 0));
    }
    unmapped.set_active(true);
    assert!(all(&dialog).iter().zip(&usual).all(|(new, old)| new != old));
    dialog.button("_Reset Page").emit_clicked();
    assert_eq!(all(&dialog), usual);
    assert!(!unmapped.is_active());
    assert!(!dialog.button("_Apply").is_sensitive());
    choose(&version(&dialog), "ID3v2.3");
    dialog.finish();
}

/// A search and the rows of the Navigation panel follow a choice that gives tags other values.
fn follows(library: &Library) {
    let apply = |usage| {
        let dialog = open(library);
        choose(&choice(&dialog, Format::Mp3, Location::Id3), usage);
        dialog.finish();
    };
    let summary = |text| wait_for(|| library.summary.text() == text);
    library.search.set_text("other title");
    summary("Music · 0 of 3 files found");
    apply("Ignore");
    summary("Music · 1 of 3 files found");
    assert_eq!(text(library, "b.mp3", TITLE), "Other title");
    apply("Read and write");
    summary("Music · 0 of 3 files found");
    library.search.set_text("");
    summary("Music · 3 files");
}

/// A save edits the `ID3v1` tags that are there, with what they have room for. Then one takes them
/// out.
fn saves(library: &Library, files: &[PathBuf; 3]) {
    let short = &LONG[..30];
    let expect = |title: &str, legacy: [Option<&str>; 3]| {
        wait_for(|| FILES.iter().all(|name| text(library, name, TITLE) == title));
        let legacy = legacy.map(|legacy| legacy.map(str::to_owned));
        let expected = legacy.map(|legacy| (TagKind::Id3v23, title.to_owned(), legacy));
        assert_eq!(files.each_ref().map(|path| stored(path)), expected);
    };
    let (window, _) = edit(library, 3, TITLE, LONG);
    wait_for(|| !window.is_visible());
    expect(LONG, [Some(short), Some(short), None]);
    let (window, _) = edit(library, 3, TITLE, "New");
    wait_for(|| !window.is_visible());
    expect("New", [Some("New"), Some("New"), None]);

    let dialog = open(library);
    let old = choice(&dialog, Format::Mp3, Location::Id3v1);
    choose(&old, "Read and remove");
    dialog.finish();
    let (window, view) = edit(library, 3, TITLE, "Newer");
    assert_eq!(view.frame.issues.count(), 0, "the other tag has all of it");
    wait_for(|| !window.is_visible());
    expect("Newer", [None; 3]);
}

/// A save takes the `ID3v1` tags out, whose values do not count, also from a file without an edit.
/// The issues say before what only they have.
fn removes(library: &Library, files: &[PathBuf; 3]) {
    let (window, view) = open_editor(library, 3);
    let changes = |text: &str| wait_for(|| view.frame.changes.text() == text);
    // The third file has no such tag.
    changes("Saving will change 2 files without an edit");
    assert_eq!(view.frame.issues.count(), 2);
    for (record, text) in [
        (0, "Saving will change 1 edited file and 1 other"),
        (2, "Saving will change 2 edited files and 1 other"),
    ] {
        let cell = CellId {
            record: RecordId(record),
            field: field(TITLE),
        };
        view.canvas
            .with_grid(|grid| assert!(grid.edit(cell, "Last")));
        changes(text);
    }
    assert_eq!(view.frame.issues.count(), 2);
    let issues = view
        .canvas
        .read_grid(|grid| grid.source::<Records>().unwrap().issues());
    let (issue, record) = &issues[1];
    assert_eq!(*record, RecordId(1));
    assert_eq!(issue.title(), "Save removes values: b.mp3");
    assert_eq!(
        issue.reason(),
        "The settings remove these values from the ID3v1 tag, and nothing else has them"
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
    wait_for(|| view.frame.issues.count() == 1);
    view.canvas.activate_action("grid.undo", None).unwrap();
    wait_for(|| view.frame.issues.count() == 2);

    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
    let titles = ["Last", "Old", "Last"];
    for (path, expected) in files.iter().zip(titles) {
        let (_, title, legacy) = stored(path);
        assert_eq!((&title[..], legacy), (expected, None));
    }
    wait_for(|| {
        let mut files = FILES.iter().zip(titles);
        files.all(|(name, title)| text(library, name, TITLE) == title)
    });

    // Nothing is left to lose.
    let (window, view) = edit(library, 3, TITLE, "New");
    assert_eq!(view.frame.issues.count(), 0);
    wait_for(|| !window.is_visible());
}

/// With the option, a save takes out what no tag has, also from a file without an edit.
fn strips(library: &Library, files: &[PathBuf; 3]) {
    assert_eq!(extra(&files[0]), 1);
    // The library takes in what the last save wrote first.
    wait_for(|| enabled(library, "settings"));
    let dialog = open(library);
    let unmapped = dialog.check(UNMAPPED);
    assert!(unmapped.mnemonic_activate(false));
    assert!(unmapped.is_active());
    dialog.finish();
    let (window, view) = open_editor(library, 3);
    wait_for(|| view.frame.changes.text() == "Saving will change 1 file without an edit");
    assert_eq!(view.frame.issues.count(), 1);
    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
    assert_eq!(extra(&files[0]), 0);
}

/// The cover in an APE tag goes to the `ID3v2` tag, or the issues say why it stays.
fn moves(library: &Library, files: &[PathBuf; 3]) {
    let cover = [b"\xff\xd8\xff\xe0", "A made-up picture".as_bytes()].concat();
    let front = "Cover Art (Front)";
    for (path, key) in files.iter().zip([front, "Lyrics"]) {
        let mut tag = ApeTag::new();
        let picture = [b"cover.jpg\0", &cover[..]].concat();
        let item = if key == front {
            ItemValue::Binary(picture)
        } else {
            ItemValue::Text("New".to_owned())
        };
        tag.insert(ApeItem::new(key.to_owned(), item).unwrap());
        tag.save_to_path(path, WriteOptions::new()).unwrap();
    }
    wait_for(|| enabled(library, "settings"));
    let dialog = open(library);
    let ape = choice(&dialog, Format::Mp3, Location::Ape);
    choose(&ape, "Read and remove");
    dialog.finish();
    let (window, view) = open_editor(library, 3);
    wait_for(|| view.frame.changes.text() == "Saving will change 2 files without an edit");
    assert_eq!(view.frame.issues.count(), 0);
    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
    let pictures = |path: &Path| {
        let mut found = Vec::new();
        tags::each_picture(path, |location, picture, bytes| {
            found.push((location, picture.name(), bytes.to_owned()));
        })
        .unwrap();
        found
    };
    let expected = (Location::Id3, "Cover (front) “cover.jpg”".to_owned(), cover);
    assert_eq!(pictures(&files[0]), [expected]);
    for path in files {
        let tags = tags::read(path, &Custom::default()).unwrap().tags;
        assert!(tags.get(Location::Ape).is_none());
    }

    // Now the ID3v2 tag has a cover, so that another one has no place.
    let mut tag = ApeTag::new();
    let picture = ItemValue::Binary(b"cover.jpg\0\xff\xd8\xff\xe0Another one".to_vec());
    tag.insert(ApeItem::new(front.to_owned(), picture).unwrap());
    tag.save_to_path(&files[0], WriteOptions::new()).unwrap();
    let (window, view) = open_editor(library, 3);
    wait_for(|| view.frame.issues.count() == 1);
    let issues = view
        .canvas
        .read_grid(|grid| grid.source::<Records>().unwrap().issues());
    assert_eq!(issues[0].0.title(), "Save leaves values: a.mp3");
    window.close();
    wait_for(|| !window.is_visible());
    assert_eq!(pictures(&files[0]).len(), 2);
}
