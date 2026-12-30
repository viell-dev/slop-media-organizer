//! **Settings**: the page about file names, and **Tags from File Name** in the tag editor.

use std::{
    fs,
    path::{Path, PathBuf},
};

use gtk::{gdk, prelude::*};
use media_organizer::{
    folder::Column,
    grid::{CellId, Position, RecordId, Select},
    tags::{self, Custom, Field, Fields},
};

use super::{
    Library, activate, build, editor_dialog, enabled, field, opened, paths, settings::Dialog,
    wait_for, wait_for_library,
};
use crate::ui::{canvas::Canvas, press_key, testing::button, widgets};

const COMMAND: &str = "Tags from File Name";

/// Import tags from the names of these files, by the settings and by other choices for one run.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("Music/The_Band/Blue_Album");
    fs::create_dir_all(&album).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let names = ["01_-_First_[x]", "02_-_Second_[x]", "Other"];
    let files = names.map(|name| album.join(format!("{name}.flac")));
    for path in &files {
        fs::copy(&fixture, path).unwrap();
        tags::write(path, &title("Old"), &Custom::default()).unwrap();
    }
    tags::write(&files[0], &title(""), &Custom::default()).unwrap();

    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(dir.path().join("Music")));
    window.present();
    wait_for_library(&library, 3, 0);
    page(&library);
    convert(&library, &files[2]);
    let title = |path: &PathBuf| {
        let fields = tags::read(path, &Custom::default()).unwrap().fields;
        fields[&Field::Title].join("; ")
    };
    wait_for_library(&library, 3, 0);
    assert_eq!(files.each_ref().map(title), ["First", "Second", "Old"]);
    window.close();
    wait_for(|| !window.is_visible());

    // The next start has the same rules and defaults.
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for_library(&library, 3, 0);
    let dialog = settings(&library);
    assert_eq!(rules(&dialog), RULES);
    assert_eq!(defaults(&dialog), [true, false, false]);
    dialog.button("_Close").emit_clicked();
    wait_for(|| !dialog.window.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}

const RULES: [&str; 3] = [
    "Strip “_[x]” from the end",
    "Replace “_” with 1 space",
    "-Strip “0” from the start",
];

fn title(text: &str) -> Fields {
    let values = [text].into_iter().filter(|text| !text.is_empty());
    Fields::from([(Field::Title, values.map(str::to_owned).collect())])
}

fn settings(library: &Library) -> Dialog {
    let dialog = Dialog::open(library);
    dialog.choose("File Names");
    dialog
}

/// The rules in their order, with a minus before those that are off.
fn rules(dialog: &Dialog) -> Vec<String> {
    let rows = widgets::<gtk::ListBoxRow>(&dialog.page::<gtk::ListBox>()[0]).into_iter();
    rows.map(|row| {
        let on = widgets::<gtk::CheckButton>(&row)[0].is_active();
        let text = widgets::<gtk::Label>(&row)[0].text();
        format!("{}{text}", if on { "" } else { "-" })
    })
    .collect()
}

/// Whether names are cleaned up, folders are included and values are replaced.
fn defaults(dialog: &Dialog) -> [bool; 3] {
    [
        "Apply cleanup rules",
        "Include parent folders",
        "Overwrite existing values",
    ]
    .map(|name| dialog.check(name).is_active())
}

/// Add a rule: the place of its action in the list of them, and its text.
fn add(dialog: &Dialog, action: u32, text: &str) {
    dialog.button("Add").emit_clicked();
    dialog.page::<gtk::DropDown>()[0].set_selected(action);
    dialog.page::<gtk::Entry>()[0].set_text(text);
}

/// Put the rules together, which waits for **Apply**.
fn page(library: &Library) {
    let dialog = settings(library);
    assert_eq!(rules(&dialog), ["Replace “_” with 1 space"]);
    assert_eq!(defaults(&dialog), [true, false, false]);
    let replacement = || dialog.page::<gtk::Entry>()[1].clone();
    assert_eq!(replacement().text(), " ");
    replacement().set_text("");
    assert_eq!(rules(&dialog), ["Replace “_” with nothing"]);
    assert!(dialog.button("_Apply").is_sensitive());
    dialog.button("_Reset Page").emit_clicked();
    assert_eq!(rules(&dialog), ["Replace “_” with 1 space"]);
    assert!(!dialog.button("_Apply").is_sensitive());
    dialog.button("Remove").emit_clicked();
    assert_eq!(rules(&dialog), [""; 0]);
    assert!(!replacement().is_sensitive(), "there is no rule to edit");
    dialog.button("_Cancel").emit_clicked();
    wait_for(|| !dialog.window.is_visible());

    let dialog = settings(library);
    add(&dialog, 3, "_[x]");
    let entries = dialog.page::<gtk::Entry>();
    assert_eq!(entries[0].text(), "_[x]");
    assert!(
        !WidgetExt::is_visible(&entries[1]),
        "only a replacement has one"
    );
    let list = dialog.page::<gtk::ListBox>().remove(0);
    assert!(press_key(&list, gdk::Key::Up, gdk::ModifierType::ALT_MASK));
    assert_eq!(entries[0].text(), "_[x]", "the moved rule stays selected");
    add(&dialog, 2, "0");
    let row = list.selected_row().unwrap();
    widgets::<gtk::CheckButton>(&row)[0].set_active(false);
    // Selecting another rule changes neither.
    list.select_row(list.row_at_index(1).as_ref());
    assert_eq!(entries[0].text(), "_");
    dialog.choose("Audio");
    dialog.choose("File Names");
    assert_eq!(rules(&dialog), RULES);
    dialog.finish();
}

/// The dialog of the command.
struct Run {
    window: gtk::Window,
    pattern: gtk::Entry,
}

impl Run {
    fn open(canvas: &Canvas) -> Self {
        canvas.activate_action("grid.from-name", None).unwrap();
        let window = opened(COMMAND);
        let pattern = widgets::<gtk::Entry>(&window).remove(0);
        Self { window, pattern }
    }

    fn button(&self, label: &str) -> gtk::Button {
        button(self.window.upcast_ref(), label).unwrap()
    }

    fn check(&self, label: &str) -> gtk::CheckButton {
        let checks = widgets::<gtk::CheckButton>(&self.window).into_iter();
        let mut checks = checks.filter(|check| widgets::<gtk::Label>(check)[0].text() == label);
        checks.next().unwrap()
    }

    /// Whether a label says this.
    fn says(&self, text: &str) -> bool {
        let labels = widgets::<gtk::Label>(&self.window).into_iter();
        labels.map(|label| label.text()).any(|label| label == text)
    }

    /// The preview, row by row, with the titles of its columns first.
    fn preview(&self) -> Vec<String> {
        let list = widgets::<gtk::ColumnView>(&self.window).remove(0);
        let columns = list.columns().snapshot().into_iter();
        let columns = columns.map(|column| column.downcast::<gtk::ColumnViewColumn>().unwrap());
        let titles: Vec<_> = columns
            .filter(gtk::ColumnViewColumn::is_visible)
            .filter_map(|column| column.title())
            .map(String::from)
            .collect();
        let labels = widgets::<gtk::Label>(&list).into_iter();
        let labels = labels.filter(WidgetExt::is_mapped);
        let texts: Vec<String> = labels.map(|label| label.text().into()).collect();
        let rows = texts.chunks(titles.len());
        rows.map(|row| row.join(" | ")).collect()
    }

    fn close(self, button: &str) {
        let kept = [
            self.window.upcast_ref::<gtk::Widget>(),
            self.pattern.upcast_ref(),
            self.check("Apply cleanup rules").upcast_ref(),
            widgets::<gtk::ColumnView>(&self.window)[0].upcast_ref(),
        ]
        .map(ObjectExt::downgrade);
        wait_for(|| self.button(button).is_sensitive());
        self.button(button).emit_clicked();
        wait_for(|| !self.window.is_visible());
        drop(self);
        wait_for(|| kept.iter().all(|widget| widget.upgrade().is_none()));
    }
}

/// Import into the editor of the three files, the last of which fits no pattern.
fn convert(library: &Library, other: &Path) {
    let canvas = &library.canvas;
    canvas.activate_action("grid.select-all", None).unwrap();
    wait_for(|| enabled(library, "edit-tags"));
    activate(library, "edit-tags");
    let (window, view) = editor_dialog("Edit Tags of 3 Files");
    wait_for(|| view.frame.status.text().is_empty());
    let canvas = &view.canvas;
    let value = |record, tag| {
        let cell = CellId {
            record: RecordId(record),
            field: field(Column::Tag(tag)),
        };
        canvas.read_grid(|grid| grid.value(cell).into_owned())
    };
    let status = || canvas.cells().status().text();

    let run = start(canvas);
    run.pattern.set_text("%track% - %titel%");
    assert!(run.says("Unknown placeholder %titel%."));
    run.pattern.set_text("%album%/%track% - %title%");
    assert!(run.says("A slash needs Include parent folders."));
    assert!(!run.button("Apply").is_sensitive());
    run.check("Include parent folders").set_active(true);
    run.check("Overwrite existing values").set_active(true);
    wait_for(|| run.says("6 cells would change · 1 file skipped"));
    assert!(run.button("Apply").is_sensitive());
    assert_eq!(
        run.preview()[2..],
        [
            "Blue_Album/02_-_Second_[x] | Blue Album/02 - Second | 3 changes | Blue Album | 2 | Old → Second",
            "Blue_Album/Other | Blue Album/Other | Skipped: Name does not match pattern |  |  | ",
        ]
    );
    run.close("Cancel");
    assert_eq!(canvas.pending_edits(), 0);

    // The choices were for that run. A cell that was cleared stays empty, like one with a value.
    let cleared = CellId {
        record: RecordId(1),
        field: field(Column::Tag(Field::Title)),
    };
    assert!(canvas.with_grid(|grid| grid.edit(cleared, "")));
    let run = Run::open(canvas);
    assert!(!run.check("Include parent folders").is_active());
    assert!(!run.check("Overwrite existing values").is_active());
    assert_eq!(run.pattern.text(), "%track% - %title%");
    // Enter takes the tag that was found for what is in the field now.
    run.pattern.set_text("");
    let search = widgets::<gtk::SearchEntry>(&run.window).remove(0);
    for (text, pattern) in [
        ("total tr", "%tracktotal%"),
        ("TITLE", "%tracktotal%%title%"),
    ] {
        search.set_text(text);
        search.emit_by_name::<()>("activate", &[]);
        assert_eq!(run.pattern.text(), pattern);
    }
    run.pattern.set_text("%track% - %title%");
    wait_for(|| run.says("3 cells would change · 1 value kept · 1 file skipped"));
    assert!(run.button("Apply").is_sensitive());
    // Another change to the grid, such as a file that was read, holds Apply back until it shows.
    let empty = CellId {
        record: RecordId(0),
        ..cleared
    };
    assert!(canvas.with_grid(|grid| grid.edit(empty, "New")));
    assert!(!run.button("Apply").is_sensitive());
    wait_for(|| run.button("Apply").is_sensitive());
    wait_for(|| run.says("2 cells would change · 2 values kept · 1 file skipped"));
    assert!(canvas.with_grid(|grid| grid.edit(empty, "")));
    wait_for(|| run.says("3 cells would change · 1 value kept · 1 file skipped"));
    assert!(run.preview()[2].ends_with("1 change · 1 kept | 2 | Second · stays empty"));
    run.check("Apply cleanup rules").set_active(false);
    wait_for(|| run.says("No cells would change · 3 files skipped"));
    assert!(!run.preview()[0].contains("After cleanup"));
    run.check("Apply cleanup rules").set_active(true);
    run.check("Overwrite existing values").set_active(true);
    run.close("Apply");
    assert_eq!(status(), "4 cells changed · 1 file skipped");
    assert_eq!(
        [value(0, Field::Title), value(1, Field::Title)],
        ["First", "Second"]
    );
    assert_eq!(
        value(2, Field::Title),
        "Old",
        "a skipped file stays as it is"
    );

    // One step takes all of it back, and only a save writes.
    canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!([value(0, Field::Title), value(1, Field::Title)], ["", ""]);
    canvas.activate_action("grid.redo", None).unwrap();

    choose_patterns(canvas);

    let before = fs::read(other).unwrap();
    window.activate_action("batch.save", None).unwrap();
    wait_for(|| !window.is_visible());
    assert!(fs::read(other).unwrap() == before);
}

/// A whole row is for its file, and one cell for all files. Without a pattern there are only the
/// names.
fn start(canvas: &Canvas) -> Run {
    canvas.with_grid(|grid| grid.select_row_at(Position { row: 1, column: 0 }, Select::Replace));
    let run = Run::open(canvas);
    wait_for(|| run.says("1 cell would change · 1 value kept"));
    run.close("Cancel");
    canvas.with_grid(|grid| grid.select(Position { row: 1, column: 1 }, Select::Replace));
    let run = Run::open(canvas);
    assert_eq!(run.pattern.text(), "%track% - %title%");
    wait_for(|| run.says("3 cells would change · 1 value kept · 1 file skipped"));
    run.pattern.set_text("");
    assert!(!run.button("Apply").is_sensitive());
    assert!(run.says("3 files"));
    wait_for(|| {
        run.preview()
            == [
                "File name | After cleanup | Result",
                "01_-_First_[x] | 01 - First | ",
                "02_-_Second_[x] | 02 - Second | ",
                "Other | Other | ",
            ]
    });
    run
}

/// The pattern that was used last is there again, with the folders that it needs, and common ones
/// are in a menu.
fn choose_patterns(canvas: &Canvas) {
    let folders = "%album%/%track% - %title%";
    let run = Run::open(canvas);
    run.check("Include parent folders").set_active(true);
    run.pattern.set_text(folders);
    wait_for(|| run.says("2 cells would change · 1 file skipped"));
    run.close("Apply");
    canvas.activate_action("grid.undo", None).unwrap();
    let run = Run::open(canvas);
    assert_eq!(run.pattern.text(), folders);
    assert!(run.check("Include parent folders").is_active());
    let common = widgets::<gtk::MenuButton>(&run.window).remove(0);
    assert_eq!(common.menu_model().unwrap().n_items(), 5);
    let other = "%artist% - %title%";
    common
        .activate_action("pattern.use", Some(&other.to_variant()))
        .unwrap();
    assert_eq!(run.pattern.text(), other);
    drop(common);
    run.close("Cancel");
}
