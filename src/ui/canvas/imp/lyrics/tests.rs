//! Lyrics in cells and in their window.

use std::{path::Path, rc::Rc};

use gtk::{gdk, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::{Column, Records},
    grid::{Grid, Position, RecordId, Select},
    tags::{self, Custom, Field, Location, NativeKey, Use},
};

use super::{
    super::{Widget, tests::click},
    Asked, Dialog,
};
use crate::ui::{
    opened, press_key,
    testing::{button, respond},
    wait_for, widgets,
};

const LYRICS: usize = 1;

/// The lyrics of the songs One, Two and Three.
const SONGS: [&str; 3] = [
    "\r\n[00:01.00]Low water\r\n[00:03.50]Stones and salt",
    "La la",
    "",
];

fn songs(folder: &Path) -> Grid {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let names = ["One.flac", "Two.flac", "Three.flac"].map(Into::into);
    let mut custom = Custom::default();
    let field = NativeKey::new(Location::Vorbis, "LYRICS").with(Use::Write);
    custom.choose(Field::Lyrics, Some(vec![field]));
    let mut records = Records::new(folder.to_owned(), names.into(), custom.clone());
    for (record, lyrics) in (0..).map(RecordId).zip(SONGS) {
        let mut data = tags::read(&fixture, &custom).unwrap();
        data.fields.clear();
        if !lyrics.is_empty() {
            data.fields.insert(Field::Lyrics, vec![lyrics.to_owned()]);
        }
        records.set(record, Ok(data));
    }
    let shown = [Column::FileName, Column::Tag(Field::Lyrics)];
    let shown = shown.map(|column| records.columns().field(column).unwrap());
    let mut grid = Grid::new(Box::new(records));
    let others = grid.column_layout().map(|(field, _)| field);
    let others = others.filter(|field| !shown.contains(field));
    let layout = shown.into_iter().map(|field| (field, true));
    let layout: Vec<_> = layout.chain(others.map(|field| (field, false))).collect();
    grid.set_column_layout(layout);
    grid
}

const fn at(row: u32) -> Position {
    Position {
        row,
        column: LYRICS,
    }
}

fn press(widget: &impl IsA<gtk::Widget>, key: gdk::Key) -> bool {
    press_key(widget, key, gdk::ModifierType::empty())
}

/// The window for lyrics.
struct Shown(gtk::Window);

impl Shown {
    fn opened(of: &str) -> Self {
        Self(opened(&format!("Lyrics of {of}")))
    }

    fn buffer(&self) -> gtk::TextBuffer {
        widgets::<gtk::TextView>(&self.0).remove(0).buffer()
    }

    fn text(&self) -> String {
        let buffer = self.buffer();
        let (start, end) = buffer.bounds();
        buffer.text(&start, &end, true).into()
    }

    fn button(&self, label: &str) -> gtk::Button {
        button(self.0.upcast_ref(), label).unwrap()
    }

    fn says(&self, text: &str) -> bool {
        let mut labels = widgets::<gtk::Label>(&self.0).into_iter();
        labels.any(|label| label.is_visible() && label.text().contains(text))
    }

    fn closes(&self) {
        wait_for(|| !self.0.is_visible());
    }
}

pub(in crate::ui::canvas::imp) fn edit_lyrics() {
    let dir = tempfile::tempdir().unwrap();
    let view = crate::ui::build(songs(dir.path()));
    let window = gtk::Window::builder()
        .default_width(700)
        .default_height(400)
        .child(&view.layout)
        .build();
    window.present();
    let canvas = &view.canvas;
    wait_for(|| canvas.is_drawable());
    cells(canvas);
    one(canvas);
    several(canvas);
    paste(canvas);
    from_file(canvas, &dir.path().join("One.lrc"));
    window.close();
}

/// A cell has the first line, and a button that opens the window. Typing does not replace it all.
fn cells(canvas: &Widget) {
    let imp = canvas.imp();
    let shown = |row| canvas.read_grid(|grid| grid.shown(at(row)).into_owned());
    assert_eq!([0, 1, 2].map(shown), ["[00:01.00]Low water …", "La la", ""]);
    let (x, y, width) = imp.cell_bounds(at(0));
    let (right, middle) = (x + width - 5, y + 5);
    let tip = imp.tip_at(right, middle, false).map(|(text, _)| text);
    assert_eq!(tip.as_deref(), Some("Edit the lyrics (F4)"));
    click(canvas, 1, right, middle);
    let dialog = Shown::opened("“One.flac”");
    assert_eq!(
        dialog.text(),
        "\n[00:01.00]Low water\n[00:03.50]Stones and salt"
    );
    assert!(press(&dialog.0, gdk::Key::Escape));
    dialog.closes();
    assert_eq!(canvas.pending_edits(), 0);

    canvas.with_grid(|grid| grid.select(at(2), Select::Replace));
    press(canvas, gdk::Key::a);
    let status = imp.edit_status.upgrade().unwrap().text();
    assert_eq!(
        status,
        "Press Enter to edit the lyrics, or Delete to clear them"
    );
    assert!(imp.editor.borrow().is_none());
}

/// The text goes to the cell as it is in the window, and only if it was changed.
fn one(canvas: &Widget) {
    let imp = canvas.imp();
    let value = |row| canvas.read_grid(|grid| grid.text(at(row)).into_owned());
    canvas.with_grid(|grid| grid.select(at(0), Select::Replace));
    imp.start_edit();
    let dialog = Shown::opened("“One.flac”");
    dialog.button("_OK").emit_clicked();
    dialog.closes();
    assert_eq!((canvas.pending_edits(), &value(0)[..]), (0, SONGS[0]));

    imp.start_edit();
    let dialog = Shown::opened("“One.flac”");
    let remove = dialog.button("_Remove Times");
    remove.emit_clicked();
    assert_eq!(dialog.text(), "Low water\nStones and salt");
    assert!(!remove.is_sensitive());
    dialog.buffer().undo();
    assert!(dialog.text().contains("[00:03.50]") && remove.is_sensitive());
    remove.emit_clicked();
    // Escape does not throw away what was typed.
    assert!(press(&dialog.0, gdk::Key::Escape));
    respond("Cancel");
    assert!(dialog.0.is_visible());
    assert!(press_key(
        &dialog.0,
        gdk::Key::Return,
        gdk::ModifierType::CONTROL_MASK
    ));
    dialog.closes();
    assert_eq!(value(0), "Low water\nStones and salt");
    assert_eq!(canvas.pending_edits(), 1);
    canvas.with_grid(Grid::undo);
    assert_eq!(value(0), SONGS[0]);

    imp.start_edit();
    let dialog = Shown::opened("“One.flac”");
    dialog.buffer().set_text("Other");
    dialog.0.close();
    respond("Discard Changes");
    dialog.closes();
    imp.start_edit();
    let dialog = Shown::opened("“One.flac”");
    dialog.buffer().set_text("Other");
    dialog.button("_Cancel").emit_clicked();
    dialog.closes();
    assert_eq!(value(0), SONGS[0]);
}

/// The selected cells get the same text, in a single step.
fn several(canvas: &Widget) {
    let imp = canvas.imp();
    canvas.with_grid(|grid| {
        grid.select(at(1), Select::Replace);
        grid.select(at(2), Select::Extend);
    });
    imp.start_edit();
    let dialog = Shown::opened("2 Files");
    assert_eq!(dialog.text(), "La la", "the cell at the cursor is empty");
    assert!(dialog.says("These files have different lyrics now."));
    dialog.button("_OK").emit_clicked();
    dialog.closes();
    let values = || canvas.read_grid(|grid| [0, 1, 2].map(|row| grid.text(at(row)).into_owned()));
    assert_eq!(values(), [SONGS[0], "La la", "La la"]);
    imp.start_edit();
    let dialog = Shown::opened("2 Files");
    assert!(!dialog.says("different"));
    dialog.button("_Cancel").emit_clicked();
    dialog.closes();
    canvas.with_grid(Grid::undo);
    assert_eq!(values(), SONGS);
}

/// Lines from another program go into one cell. Copied cells stay apart.
fn paste(canvas: &Widget) {
    let imp = canvas.imp();
    let values = || canvas.read_grid(|grid| [0, 1, 2].map(|row| grid.text(at(row)).into_owned()));
    canvas.with_grid(|grid| grid.select(at(1), Select::Replace));
    for (text, first, second) in [
        ("One\r\n\r\n\"Two\"\r\n", "One\n\n\"Two\"", ""),
        ("One\t1\nTwo\t2", "One", "Two"),
        ("\"One\nmore\"\nTwo", "One\nmore", "Two"),
    ] {
        canvas.clipboard().set_text(text);
        imp.paste();
        wait_for(|| values()[1] != SONGS[1]);
        assert_eq!(values()[1..], [first, second]);
        canvas.with_grid(Grid::undo);
    }
    canvas.with_grid(|grid| {
        grid.select(at(0), Select::Replace);
        grid.select(at(1), Select::Extend);
    });
    imp.copy();
    canvas.with_grid(|grid| grid.select(at(1), Select::Replace));
    imp.paste();
    wait_for(|| values()[2] == SONGS[1]);
    assert_eq!(values(), [SONGS[0], SONGS[0], SONGS[1]]);
    canvas.with_grid(Grid::undo);
}

/// The text of a file takes the place of what is there. A file without a text changes nothing.
fn from_file(canvas: &Widget, file: &Path) {
    let asked = canvas.read_grid(|grid| Asked::at(grid, at(2)));
    let dialog = Dialog::open(canvas.imp(), asked.unwrap()).unwrap();
    let window = Shown::opened("“Three.flac”");
    let take = || gtk::glib::MainContext::default().block_on(dialog.take(file));
    std::fs::write(file, b"[00:01.00]Caf\xe9\r\n[00:02.00]Bar").unwrap();
    take();
    assert_eq!(window.text(), "[00:01.00]Café\n[00:02.00]Bar");
    std::fs::write(file, b"\x89PNG\0").unwrap();
    take();
    assert_eq!(window.text(), "[00:01.00]Café\n[00:02.00]Bar");
    assert!(window.says("Could not read the file: It has no lyrics"));
    window.buffer().set_text("");
    assert!(!window.says("Could not"));
    window.0.close();
    window.closes();
    drop(window);
    let last = Rc::downgrade(&dialog);
    drop(dialog);
    wait_for(|| last.upgrade().is_none());
}
