mod recovery;
mod tempo;

use std::{fs, path::Path};

use lofty::{config::WriteOptions, ogg::tag::VorbisComments, prelude::*};
use media_organizer::{
    folder::Column,
    grid::{CellId, Position, RecordId, Select},
    tags::{Field, Version},
};

use super::*;
use crate::ui::{
    testing::{button, field, respond},
    wait_for,
};

/// Exercise successful saves, partial failures, and consent to discard unsaved edits.
pub(in crate::ui) fn open_files() {
    let dir = fixture_folder();
    save_information(dir.path());
    let (window, editor, view) = test_editor();
    reopen(&editor, &view, dir.path(), 2);
    loaded_cells(&view.canvas);
    crate::ui::canvas::assert_column_states(&view.canvas, "Edit Tags", false);
    partial_save(&window, &view, dir.path());

    let (window, editor, view) = test_editor();
    let others = fixture_folder();
    let linked = others.path().join("linked.mp3");
    fs::copy(others.path().join("Album/tone.mp3"), &linked).unwrap();
    set_version(&linked, 3);
    fs::hard_link(&linked, others.path().join("second name")).unwrap();
    reopen(&editor, &view, others.path(), 2);
    unedited_files(&window, &view, others.path());

    // It remembers the pattern of a dialog.
    let settings = dir.path().join("settings.ini");
    let (window, editor, view) = test_editor_with_settings(settings);
    conversions(&window, &editor, &view);

    let (window, editor, view) = test_editor();
    duplicate_targets(&window, &editor, &view);

    let (window, editor, view) = test_editor();
    changed_elsewhere(&window, &editor, &view);
    recovery::partial();
    recovery::unavailable();

    let (window, editor, view) = test_editor();
    reopen(&editor, &view, dir.path(), 1);
    unsaved_edits_need_consent(&window, &view);

    let (window, _, _) = test_editor();
    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());

    super::gain::tests::calculate();
    tempo::calculate();
}

pub(super) fn test_editor() -> (gtk::Window, Rc<Editor>, crate::ui::View) {
    test_editor_with_settings(PathBuf::new())
}

fn test_editor_with_settings(settings: PathBuf) -> (gtk::Window, Rc<Editor>, crate::ui::View) {
    // No test of the editor defines a custom tag, so the database is never opened.
    let custom_tags = CustomTags::new(PathBuf::new());
    let view = table(&custom_tags);
    let window = gtk::Window::builder()
        .default_width(900)
        .default_height(400)
        .child(&view.frame.layout)
        .build();
    let front = Box::new(view.canvas.clone());
    let chosen = Settings::default();
    let editor = Editor::new(&window, &view.frame, front, &custom_tags, &chosen, settings);
    editor.connect_close(&window);
    window.present();
    (window, editor, view)
}

/// The path follows the cursor, also as the order of the files changes, and cannot be changed.
fn file_path(view: &crate::ui::View, first: &Path, second: &Path) {
    let shown = |path: &Path| {
        let path = crate::testing::native(path);
        wait_for(|| view.frame.path.text() == path.to_str().unwrap());
    };
    assert!(!view.frame.path.is_editable());
    shown(first);
    let go = |row| {
        view.canvas
            .with_grid(|grid| grid.select(Position { row, column: 0 }, Select::Replace));
    };
    go(1);
    shown(second);
    assert_eq!(
        view.frame.path.position(),
        i32::from(view.frame.path.text_length())
    );
    // Sorting leaves the cursor on the file, which comes first then.
    let name = field(Column::FileName);
    view.canvas
        .with_grid(|grid| grid.set_sorting([(name, false)]));
    view.canvas
        .with_grid(|grid| assert_eq!(grid.cursor().unwrap().row, 0));
    shown(second);
    view.canvas.with_grid(|grid| grid.set_sorting([]));
    go(0);
}

/// The toggle filters whole files and the details of a file. Its setting survives reopening
/// the window, even when only changes to the files remain.
fn save_information(root: &Path) {
    use crate::ui::{canvas::assert_label, widgets};
    use tags::Id3Version;
    let settings = root.join("settings.ini");
    let (window, editor, view) = test_editor_with_settings(settings);
    let mp3 = root.join("Album/tone.mp3");
    let original = fs::read(&mp3).unwrap();
    set_version(&mp3, 3);
    let files = [mp3.clone(), root.join("Album/tone.m4a")];
    editor.open(
        files
            .into_iter()
            .zip(1..)
            .map(|(path, id)| File {
                indexed: Some((FileId(id), Kept::default())),
                ..path.into()
            })
            .collect(),
    );
    wait_for(|| view.frame.status.text().is_empty() && view.frame.info.count() == 1);
    file_path(&view, &mp3, &root.join("Album/tone.m4a"));
    let info = &view.frame.info.widget;
    let label = "Edits in hidden columns, pictures, values only in the library and other changes on \
                 save · 1 file";
    assert_eq!(info.tooltip_text().as_deref(), Some(label));
    assert_label(info, label);
    let open = || {
        info.emit_clicked();
        let list = issues::Opened::preview();
        let toggle = widgets::<gtk::CheckButton>(&list.window).remove(0);
        (list, toggle)
    };
    // These changes show at once, as there is nothing else.
    let (list, toggle) = open();
    assert!(toggle.is_active());
    assert_eq!(list.issues().len(), 1);
    toggle.set_active(false);
    assert_eq!(list.list.model().unwrap().n_items(), 0);
    assert!(!list.show.is_sensitive());
    assert_eq!(list.note.text(), "(1 file)");
    assert!(widgets::<gtk::Label>(&list.window).iter().any(
        |label| label.is_visible() && label.text().starts_with("There are no edits in hidden")
    ));
    toggle.set_active(true);
    let [title, _, text] = &list.issues()[0];
    assert!(text.contains("Convert ID3v2.3 to ID3v2.4"));
    list.select(0);
    let path = crate::testing::native(&mp3);
    let copied = format!("{title}\nPath: {}\n{text}", path.display());
    assert_eq!(list.copy(), copied);
    list.window.close();

    let track = CellId {
        record: RecordId(1),
        field: field(Column::Tag(Field::TrackNumber)),
    };
    view.canvas
        .with_grid(|grid| assert!(grid.edit(track, "02")));
    wait_for(|| view.frame.info.count() == 2);
    let (list, toggle) = open();
    assert!(toggle.is_active());
    assert_eq!(list.issues().len(), 2);
    assert!(list.issues()[1][2].contains("Track (MP4 · trkn): (empty) → “2”"));
    toggle.set_active(false);
    let rows = list.issues();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][0], "Only in the library: tone.m4a");
    assert!(rows[0][2].contains("Track: “02” · File: “2”"));
    assert!(!rows[0][2].contains("trkn"));
    list.window.close();

    // Hidden, the column no longer shows the edit.
    let show = |shown| {
        view.canvas
            .with_grid(|grid| assert!(grid.set_column_visible(track.field, shown)));
    };
    show(false);
    let (list, _) = open();
    let rows = list.issues();
    assert_eq!(rows[0][0], "Edits in hidden columns: tone.m4a");
    let first = "Track: (empty) → “02”\n\nOnly in the library\nTrack: “02” · File: “2”";
    assert!(rows[0][2].starts_with(first), "{}", rows[0][2]);
    show(true);
    list.select(0);
    list.show.emit_clicked();
    wait_for(|| !list.window.is_visible());
    view.canvas.with_grid(|grid| {
        assert!(grid.is_selected(Position { row: 1, column: 0 }));
        assert!(!grid.is_selected(Position { row: 0, column: 0 }));
        assert_eq!(grid.undo(), 1);
    });
    wait_for(|| view.frame.info.count() == 1);
    let mut custom = Custom::default();
    let mut rules = custom.rules().clone();
    rules.id3 = Id3Version::Same;
    custom.set_rules(rules);
    editor.custom_tags.set(&custom);
    wait_for(|| !info.is_sensitive());
    assert_label(info, "Saving does nothing beyond the edits that are shown");
    editor.custom_tags.set(&Custom::default());
    wait_for(|| view.frame.info.count() == 1);
    window.close();
    wait_for(|| !window.is_visible());
    fs::write(mp3, original).unwrap();
}

/// A folder with the fixtures in one subfolder, and in another one an unreadable file and a FLAC file
/// whose title contains a NUL character. An unrelated file is beside them.
fn fixture_folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("Album");
    fs::create_dir(&album).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for entry in fs::read_dir(&fixtures).unwrap() {
        let path = entry.unwrap().path();
        // The checks know the files by their places in the list, which has none of these.
        let others = [
            "sh", "py", "aac", "dff", "dsf", "mpc", "oga", "spx", "tak", "tta", "wma",
        ]
        .map(Some);
        if !others.contains(&path.extension().and_then(|extension| extension.to_str())) {
            fs::copy(&path, album.join(path.file_name().unwrap())).unwrap();
        }
    }
    let odd = dir.path().join("Odd");
    fs::create_dir(&odd).unwrap();
    fs::write(odd.join("broken.mp3"), b"not audio").unwrap();
    // A v2.2 title exercises the upgrade question and both responses.
    let wav = album.join("tone.wav");
    let mut bytes = fs::read(&wav).unwrap();
    bytes.extend(b"ID3 \x15\0\0\0ID3\x02\0\0\0\0\0\x0bTT2\0\0\x05\0Wave\0");
    let size = u32::try_from(bytes.len() - 8).unwrap();
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    fs::write(wav, bytes).unwrap();
    fs::write(dir.path().join("notes.txt"), b"not listed").unwrap();
    // Vorbis comments may contain NUL characters, which GTK text cannot hold.
    let nul = odd.join("nul.flac");
    fs::copy(fixtures.join("tone.flac"), &nul).unwrap();
    let mut comments = VorbisComments::default();
    comments.insert("TITLE".into(), "foo\0bar".into());
    comments
        .save_to_path(&nul, WriteOptions::default())
        .unwrap();

    dir
}

/// Loaded values appear, and only tag cells the file can store are editable.
fn loaded_cells(canvas: &Canvas) {
    let title = field(Column::Tag(Field::Title));
    let format = field(Column::Format);
    let (first, broken) = canvas.with_grid(|grid| {
        (
            grid.value(CellId {
                record: RecordId(0),
                field: format,
            })
            .into_owned(),
            grid.editable(CellId {
                record: RecordId(11),
                field: title,
            }),
        )
    });
    assert_eq!(first, "AIFF", "the first file, Album/tone.aiff, has loaded");
    assert!(!broken, "a file that failed to load stays read-only");
    assert!(canvas.with_grid(|grid| {
        grid.editable(CellId {
            record: RecordId(0),
            field: title,
        }) && !grid.editable(CellId {
            record: RecordId(0),
            field: format,
        })
    }));

    let nul_title = Position {
        row: 12,
        column: title.0,
    };
    canvas.with_grid(|grid| grid.select(nul_title, Select::Replace));
    canvas.activate_action("grid.edit", None).unwrap();
    assert!(canvas.editor().is_none(), "no editor for NUL text");
    assert_eq!(
        canvas.with_grid(|grid| grid.text(nul_title).into_owned()),
        "foo\u{2400}bar"
    );
}

fn partial_save(window: &gtk::Window, view: &crate::ui::View, root: &Path) {
    use gtk::subclass::prelude::ObjectSubclassIsExt;
    use media_organizer::tags;
    let canvas = &view.canvas;
    let artist = CellId {
        record: RecordId(1),
        field: field(Column::Tag(Field::Artist)),
    };
    let artist_text = || canvas.read_grid(|grid| grid.value(artist).into_owned());
    let path = root.join("Album/tone.flac");
    let invalid = CellId {
        record: RecordId(2),
        field: field(Column::Tag(Field::TrackNumber)),
    };
    canvas.with_grid(|grid| {
        assert!(grid.edit(invalid, "01"));
        grid.select(
            Position {
                row: 1,
                column: artist.field.0,
            },
            Select::Replace,
        );
    });
    // That is an issue already, beside the file that could not be read.
    wait_for(|| view.frame.issues.count() == 2);
    let (_, paste_during_save) = canvas.imp().paste_request();
    let (_, paste_after_failure) = canvas.imp().paste_request();
    canvas.activate_action("grid.edit", None).unwrap();
    let entry = canvas.editor().expect("cell editor");
    entry.set_text("First; Second");
    canvas.activate_action("batch.save", None).unwrap();
    wait_for(|| view.frame.status.text().starts_with("Saving "));
    assert!(!canvas.is_sensitive());
    assert!(!view.frame.changes.is_visible());
    for label in ["Undo", "Save"] {
        assert!(button(window.upcast_ref(), label).is_some_and(|button| !button.is_sensitive()));
    }
    assert!(button(window.upcast_ref(), "Stop").is_some_and(|stop| stop.is_sensitive()));
    paste_during_save(Ok(Some("Late clipboard text".into())), true);
    assert_eq!(artist_text(), "First; Second");
    window.close();
    assert_eq!(
        view.frame.status.text(),
        "Wait for the save to finish, or stop it, before closing"
    );
    assert!(window.is_visible());
    // A save converts the tag of one other file, and adds a field to two.
    wait_for(|| view.frame.status.text().starts_with("Saved"));
    assert_eq!(view.frame.status.text(), "Saved 4 of 5 · 1 failed");
    for label in ["Undo", "Cancel", "Save"] {
        assert!(button(window.upcast_ref(), label).is_some_and(|button| button.is_sensitive()));
    }
    // Only the edit that no save can take is left.
    assert!(!view.frame.changes.is_visible());
    assert!(canvas.is_sensitive());
    paste_after_failure(Ok(Some("Another late clipboard result".into())), true);
    assert_eq!(artist_text(), "First; Second");
    assert_eq!(
        canvas.cells().status().text(),
        "Paste discarded because a save started"
    );
    assert_eq!(
        tags::read(&path, &Custom::default()).unwrap().fields[&Field::Artist],
        ["First; Second"]
    );
    assert_eq!(canvas.pending_edits(), 1);
    canvas.with_grid(|grid| {
        assert_eq!(grid.value(invalid), "01");
        assert_eq!(
            grid.invalid_reason(invalid),
            Some("M4A stores numbers without leading zeros")
        );
    });
    assert!(window.is_visible());
    issues(view, invalid.record);
    canvas.with_grid(|grid| {
        assert!(grid.edit(invalid, "1"));
        assert_eq!(grid.invalid_reason(invalid), None);
        let records = grid.source::<Records>().unwrap();
        records.review(grid.changes());
        assert_eq!(records.issue_count(), 1);
        assert_eq!(grid.undo(), 1);
        assert_eq!(grid.value(invalid), "01");
        assert_eq!(grid.redo(), 1);
    });
    assert_eq!(canvas.pending_edits(), 1);
    let (_, paste_after_close) = canvas.imp().paste_request();
    canvas.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
    paste_after_close(Ok(Some("Clipboard result after close".into())), true);
    assert_eq!(view.frame.status.text(), "Saved 1 of 1 · 0 failed");
    assert_eq!(canvas.pending_edits(), 0);
    assert_eq!(
        tags::read(&root.join("Album/tone.m4a"), &Custom::default())
            .unwrap()
            .fields[&Field::TrackNumber],
        ["1"]
    );
}

/// The button counts the file that could not be read and the one that could not be saved.
/// Its window leads to the rows of both. `unsaved` is the latter.
fn issues(view: &crate::ui::View, unsaved: RecordId) {
    wait_for(|| view.frame.issues.count() == 2);
    assert_eq!(view.frame.issues.widget.tooltip_text().unwrap(), "2 issues");
    view.frame.issues.widget.emit_clicked();
    let opened = issues::Opened::editor();
    let issues = opened.issues();
    let [unsaved_file, unread] = &issues[..] else {
        panic!("two issues, not {issues:?}");
    };
    assert_eq!(unsaved_file[0], "Failed to save: tone.m4a");
    assert_eq!(
        unsaved_file[2],
        "Track: M4A stores numbers without leading zeros"
    );
    assert!(unread[0].starts_with("Failed to read: "), "{unread:?}");
    assert_eq!(unread[2], "Not a recognized audio file");
    opened.list.model().unwrap().select_all();
    wait_for(|| opened.show.is_sensitive());
    let text = opened.copy();
    let entries: Vec<_> = text.split("\n\n").collect();
    assert_eq!(entries.len(), 2);
    assert!(entries[0].ends_with(&unsaved_file[2]), "{text}");
    assert!(entries[1].starts_with(&unread[0]), "{text}");
    opened.show.emit_clicked();
    wait_for(|| !opened.window.is_visible());
    view.canvas.with_grid(|grid| {
        let cell = |column| {
            grid.cell(Position {
                row: unsaved.0,
                column,
            })
            .record
        };
        assert_eq!(cell(0), unsaved, "the rows are in their first order");
        let selected: Vec<_> = (0..grid.rows())
            .filter(|&row| grid.is_selected(Position { row, column: 1 }))
            .collect();
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0], unsaved.0);
    });
    assert!(view.canvas.is_focus());
}

/// Give the `ID3v2` tag that a file starts with another minor version.
fn set_version(path: &Path, version: u8) {
    let mut bytes = fs::read(path).unwrap();
    assert_eq!(&bytes[..3], b"ID3");
    bytes[3] = version;
    fs::write(path, bytes).unwrap();
}

/// A save also writes files without an edit in which the settings change something, and no
/// others. The window says so before that. The next save tries one again that failed, and Cancel leaves
/// that as it is.
fn unedited_files(window: &gtk::Window, view: &crate::ui::View, root: &Path) {
    let [ogg, opus, converted] =
        ["ogg", "opus", "wav"].map(|ext| root.join(format!("Album/tone.{ext}")));
    let files = || {
        let files = folder::scan(root, true).unwrap().files.into_iter();
        let files = files.map(|file| root.join(file));
        let files = files.map(|path| (Version::at(&path).unwrap().file_id, path));
        files.collect::<Vec<_>>()
    };
    let before = files();
    let changes =
        |text| wait_for(|| view.frame.changes.is_visible() && view.frame.changes.text() == text);
    let titles = || {
        let issues = |grid: &Grid| grid.source::<Records>().unwrap().issues();
        let issues = view.canvas.read_grid(issues).into_iter();
        let titles = issues.map(|(issue, _)| issue.title());
        titles.filter(|title| !title.starts_with("Failed to read"))
    };
    let action = |name| view.canvas.activate_action(name, None).unwrap();
    changes("Saving will change 4 files without an edit");
    assert!(titles().eq(["Save converts the tag: tone.wav"]));
    let comment = CellId {
        record: RecordId(7),
        field: field(Column::Tag(Field::Comment)),
    };
    view.canvas
        .with_grid(|grid| assert!(grid.edit(comment, "x; y")));
    changes("Saving will change 1 edited file and 3 others");
    action("grid.undo");
    changes("Saving will change 4 files without an edit");

    action("batch.save");
    wait_for(|| view.frame.status.text() == "Saved 3 of 4 · 1 failed");
    changes("Saving will change 1 file without an edit");
    assert_eq!(view.frame.info.count(), 1);
    assert!(titles().eq(["Failed to save: linked.mp3"]));
    let after = files();
    let written = before.iter().zip(&after).filter(|(old, new)| old != new);
    let written: Vec<_> = written.map(|(_, (_, path))| path).collect();
    assert_eq!(written, [&ogg, &opus, &converted]);
    let tags = tags::read(&converted, &Custom::default()).unwrap();
    let id3 = tags.tags.get(tags::Location::Id3);
    assert_eq!(id3.unwrap().0, tags::TagKind::Id3v24);
    assert_eq!(tags.fields[&Field::Title], ["Wave"]);

    action("batch.save");
    wait_for(|| view.frame.status.text() == "Saved 0 of 1 · 1 failed");
    assert!(window.is_visible());
    button(window.upcast_ref(), "Cancel")
        .unwrap()
        .emit_clicked();
    wait_for(|| !window.is_visible());
    assert_eq!(files(), after);
}

/// Open the audio files in `folder` and its subfolders and wait until they are read, when
/// this number of `issues` is left.
fn reopen(editor: &Rc<Editor>, view: &crate::ui::View, folder: &Path, issues: usize) {
    let files = folder::scan(folder, true)
        .unwrap()
        .files
        .into_iter()
        .map(|file| folder.join(file).into())
        .collect();
    editor.open(files);
    assert!(view.frame.status.text().starts_with("Reading tags: 0 of "));
    wait_for(|| view.frame.status.text().is_empty());
    wait_for(|| view.frame.issues.count() == issues);
}

fn conversions(window: &gtk::Window, editor: &Rc<Editor>, view: &crate::ui::View) {
    use crate::ui::apply_dialog;
    use media_organizer::tags;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = root.join("01 - First.flac");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"),
        &original,
    )
    .unwrap();
    fs::copy(&original, root.join("Other.flac")).unwrap();
    fs::copy(&original, root.join("02 - Unselected.flac")).unwrap();
    reopen(editor, view, root, 0);
    let canvas = &view.canvas;
    let action = |name| canvas.activate_action(name, None).unwrap();
    let text = |row, column| {
        // The fields that start hidden put later columns left of their field's number.
        let field = field(column);
        canvas.with_grid(|grid| {
            let column = (0..grid.columns())
                .find(|&column| grid.field(column) == field)
                .expect("the column is shown");
            grid.text(Position { row, column }).into_owned()
        })
    };
    let album = |row| Position {
        row,
        column: field(Column::Tag(Field::Album)).0,
    };
    canvas.with_grid(|grid| {
        assert!(!grid.edit(
            CellId {
                record: RecordId(0),
                field: field(Column::FileName)
            },
            "renamed.flac"
        ));
        grid.select(album(0), Select::Replace);
        grid.select(album(2), Select::Add);
    });
    let import = || {
        apply_dialog(
            canvas,
            "grid.from-name",
            "Tags from File Name",
            "%track% - %title%",
        );
    };
    import();
    assert_eq!(
        canvas.cells().status().text(),
        "2 cells changed · 1 file skipped"
    );
    assert_eq!(canvas.pending_edits(), 2);
    assert_eq!(text(0, Column::Tag(Field::TrackNumber)), "1");
    assert_eq!(text(0, Column::Tag(Field::Title)), "First");
    assert_eq!(text(1, Column::Tag(Field::Title)), "");
    wait_for(|| view.frame.issues.count() == 1);
    view.frame.issues.widget.emit_clicked();
    let opened = issues::Opened::editor();
    let issues = opened.issues();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0][0], "Skipped: Other.flac");
    assert_eq!(issues[0][2], "Name does not match pattern");
    opened.right_click();
    opened.show.emit_clicked();
    wait_for(|| !opened.window.is_visible());
    canvas.with_grid(|grid| {
        assert_eq!(grid.cursor(), Some(Position { row: 2, column: 0 }));
        let selected = (0..3).map(|row| grid.is_selected(Position { row, column: 3 }));
        assert_eq!(selected.collect::<Vec<_>>(), [false, false, true]);
        grid.select(album(0), Select::Replace);
        grid.select(album(2), Select::Add);
    });
    action("grid.undo");
    assert_eq!(canvas.pending_edits(), 0);
    import();
    action("batch.save");
    wait_for(|| !window.is_visible());
    assert_eq!(canvas.pending_edits(), 0);
    assert_eq!(
        tags::read(&original, &Custom::default()).unwrap().fields[&Field::Title],
        ["First"]
    );
}

fn duplicate_targets(window: &gtk::Window, editor: &Rc<Editor>, view: &crate::ui::View) {
    use media_organizer::tags;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let album = root.join("sub");
    fs::create_dir(&album).unwrap();
    let first = root.join("a.flac");
    let second = album.join("b.flac");
    let alias = root.join("alias.flac");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac"),
        &first,
    )
    .unwrap();
    fs::copy(&first, &second).unwrap();
    crate::testing::symlink(&first, &alias).unwrap();
    let original = fs::read(&first).unwrap();
    let title = |row| CellId {
        record: RecordId(row),
        field: field(Column::Tag(Field::Title)),
    };
    reopen(editor, view, root, 0);
    let action = |name| view.canvas.activate_action(name, None).unwrap();
    view.canvas.with_grid(|grid| {
        assert!(grid.edit(title(0), "First"));
        assert!(grid.edit(title(1), "Alias"));
    });
    action("batch.save");
    wait_for(|| view.frame.status.text() == "Saved 0 of 2 · 2 failed");
    assert_eq!(fs::read(&first).unwrap(), original);
    assert_eq!(view.canvas.pending_edits(), 2);
    view.canvas.with_grid(|grid| {
        let issues = grid.source::<Records>().unwrap().issues();
        let files: Vec<_> = issues.iter().map(|(_, record)| *record).collect();
        assert_eq!(files, [RecordId(0), RecordId(1)]);
        for (issue, _) in issues {
            assert_eq!(
                issue.reason(),
                "Multiple edited rows point to this file. Edit only one"
            );
        }
        assert!(grid.edit(title(1), ""));
        assert!(grid.edit(title(2), "Second"));
    });
    action("batch.save");
    wait_for(|| !window.is_visible());
    assert_eq!(view.frame.status.text(), "Saved 2 of 2 · 0 failed");
    assert_eq!(
        tags::read(&first, &Custom::default()).unwrap().fields[&Field::Title],
        ["First"]
    );
    assert_eq!(
        tags::read(&second, &Custom::default()).unwrap().fields[&Field::Title],
        ["Second"]
    );
}

/// Another program saves a file while it is open. The first save refuses to overwrite that, and shows
/// it instead. The edits are still there, and the next save writes them.
fn changed_elsewhere(window: &gtk::Window, editor: &Rc<Editor>, view: &crate::ui::View) {
    use media_organizer::tags;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.flac");
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::copy(fixtures.join("tone.flac"), &path).unwrap();
    reopen(editor, view, dir.path(), 0);
    let cell = |tag| CellId {
        record: RecordId(0),
        field: field(Column::Tag(tag)),
    };
    let texts = || {
        let text = |tag| {
            view.canvas
                .read_grid(|grid| grid.value(cell(tag)).into_owned())
        };
        [Field::Artist, Field::Title].map(text)
    };
    let action = |name| view.canvas.activate_action(name, None).unwrap();
    let edit = |grid: &mut Grid| assert!(grid.edit(cell(Field::Title), "Mine"));
    view.canvas.with_grid(edit);
    let others = [(Field::Artist, "Theirs"), (Field::Title, "Their title")];
    let others = others.map(|(tag, text)| (tag, vec![text.to_owned()]));
    tags::write(&path, &others.into(), &Custom::default()).unwrap();

    action("batch.save");
    wait_for(|| view.frame.status.text() == "Saved 0 of 1 · 1 failed");
    assert_eq!(texts(), ["Theirs", "Mine"]);
    assert_eq!(view.canvas.pending_edits(), 1);
    let issues = |grid: &Grid| grid.source::<Records>().unwrap().issues();
    let (issue, _) = view.canvas.read_grid(issues).remove(0);
    assert_eq!(issue.title(), "Failed to save: a.flac");
    let reason =
        "Another program has changed this file. Try again to save your changes on top of that";
    assert_eq!(issue.reason(), reason);
    recovery::choose_value(window, view, &path);
    action("grid.undo");
    assert_eq!(texts(), ["Theirs", "Their title"]);
    action("grid.redo");

    action("batch.save");
    wait_for(|| !window.is_visible());
    let saved = tags::read(&path, &Custom::default()).unwrap().fields;
    assert_eq!(saved[&Field::Artist], ["Theirs"]);
    assert_eq!(saved[&Field::Title], ["Mine"]);
}

/// Text typed into an open cell editor counts as an unsaved edit when the window closes.
fn unsaved_edits_need_consent(window: &gtk::Window, view: &crate::ui::View) {
    let title = field(Column::Tag(Field::Title));
    let first_title = Position {
        row: 0,
        column: title.0,
    };
    view.canvas
        .with_grid(|grid| grid.select(first_title, Select::Replace));
    view.canvas.activate_action("grid.edit", None).unwrap();
    let entry = view.canvas.editor().expect("cell editor");
    entry.set_text("Typed");
    assert_eq!(view.canvas.pending_edits(), 0);
    window.close();
    respond("Cancel");
    wait_for(|| view.canvas.pending_edits() == 1);
    assert!(window.is_visible());
    assert_eq!(
        view.canvas
            .with_grid(|grid| grid.text(first_title).into_owned()),
        "Typed"
    );
    view.canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(view.canvas.pending_edits(), 0);
}

fn progress(loaded: u32, failed: u32, total: u32) -> Progress {
    Progress {
        loaded,
        failed,
        total,
    }
}

#[test]
fn status_reports_progress_until_every_file_is_read() {
    assert_eq!(status(progress(0, 0, 0)), "");
    assert_eq!(status(progress(0, 0, 1)), "Reading tags: 0 of 1 file");
    assert_eq!(status(progress(3, 1, 10)), "Reading tags: 4 of 10 files");
    assert_eq!(status(progress(8, 2, 10)), "");
}

#[test]
fn common_folder_is_the_deepest_shared_one() {
    let paths = |paths: &[&str]| paths.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(common_folder(&[]), PathBuf::new());
    assert_eq!(common_folder(&paths(&["/a/b/c.flac"])), Path::new("/a/b"));
    assert_eq!(
        common_folder(&paths(&["/a/b/c.flac", "/a/b/d/e.flac", "/a/x.flac"])),
        Path::new("/a")
    );
    assert_eq!(
        common_folder(&paths(&["/a/c.flac", "/b/d.flac"])),
        Path::new("/")
    );
}
