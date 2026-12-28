//! Lyrics in cells and in their window.

use std::{path::Path, rc::Rc};

use gtk::{gdk, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::{Column, Records},
    grid::{Grid, Position, RecordId, Select},
    tags::{self, Custom, Field, Location, NativeKey, Use},
};

use super::{Widget, click};
use crate::ui::{
    cells::{self, Asked},
    opened, press_key,
    testing::{button, respond},
    wait_for, widgets,
};

const LYRICS: usize = 1;
const TITLE: usize = 2;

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
    let songs = SONGS.into_iter().zip(["One", "Two", "Three"]);
    for (record, (lyrics, title)) in (0..).map(RecordId).zip(songs) {
        let mut data = tags::read(&fixture, &custom).unwrap();
        data.fields.clear();
        data.fields.insert(Field::Title, vec![title.to_owned()]);
        if !lyrics.is_empty() {
            data.fields.insert(Field::Lyrics, vec![lyrics.to_owned()]);
        }
        records.set(record, Ok(data));
    }
    let tags = [Field::Lyrics, Field::Title].map(Column::Tag);
    let shown = [Column::FileName, tags[0], tags[1]];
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

pub(super) fn edit_lyrics() {
    let dir = tempfile::tempdir().unwrap();
    let view = crate::ui::build(songs(dir.path()));
    let window = gtk::Window::builder()
        .default_width(700)
        .default_height(400)
        .child(&view.frame.layout)
        .build();
    window.present();
    let canvas = &view.canvas;
    wait_for(|| canvas.is_drawable());
    cells(canvas);
    one(canvas);
    several(canvas);
    beside_others(canvas);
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
    let dialog = Shown::opened("“One”");
    assert_eq!(
        dialog.text(),
        "\n[00:01.00]Low water\n[00:03.50]Stones and salt"
    );
    assert!(press(&dialog.0, gdk::Key::Escape));
    dialog.closes();
    assert_eq!(canvas.pending_edits(), 0);

    canvas.with_grid(|grid| grid.select(at(2), Select::Replace));
    press(canvas, gdk::Key::a);
    let status = imp.cells.status().text();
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
    let dialog = Shown::opened("“One”");
    dialog.button("_OK").emit_clicked();
    dialog.closes();
    assert_eq!((canvas.pending_edits(), &value(0)[..]), (0, SONGS[0]));

    imp.start_edit();
    let dialog = Shown::opened("“One”");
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
    let dialog = Shown::opened("“One”");
    dialog.buffer().set_text("Other");
    dialog.0.close();
    respond("Discard Changes");
    dialog.closes();
    imp.start_edit();
    let dialog = Shown::opened("“One”");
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

/// The button is about its own cell and those of its column, wherever the cursor is.
fn beside_others(canvas: &Widget) {
    let imp = canvas.imp();
    let title = |row| Position {
        column: TITLE,
        ..at(row)
    };
    canvas.with_grid(|grid| {
        grid.select(at(0), Select::Replace);
        grid.select(title(1), Select::Extend);
    });
    let (x, y, width) = imp.cell_bounds(at(0));
    click(canvas, 1, x + width - 5, y + 5);
    let dialog = Shown::opened("2 Files");
    dialog.buffer().set_text("Both");
    dialog.button("_OK").emit_clicked();
    dialog.closes();
    let changed = || {
        canvas.read_grid(|grid| {
            [at(0), at(1), title(0), title(1)].map(|at| grid.text(at).into_owned())
        })
    };
    assert_eq!(changed(), ["Both", "Both", "One", "Two"]);
    canvas.with_grid(Grid::undo);

    // So it is with lines that are pasted.
    canvas.with_grid(|grid| {
        grid.select(title(1), Select::Replace);
        grid.select(at(0), Select::Extend);
    });
    canvas.clipboard().set_text("One\nTwo");
    imp.paste();
    wait_for(|| canvas.pending_edits() > 0);
    assert_eq!(changed(), ["One\nTwo", "One\nTwo", "One", "Two"]);
    canvas.with_grid(Grid::undo);
}

/// Put a text on the clipboard that is a part of a page.
fn copy_page(canvas: &Widget, text: &str, page: &str) {
    let text = gdk::ContentProvider::for_value(&text.to_value());
    let page = glib::Bytes::from(page.as_bytes());
    let page = gdk::ContentProvider::for_bytes("text/html", &page);
    let content = gdk::ContentProvider::new_union(&[page, text]);
    canvas.clipboard().set_content(Some(&content)).unwrap();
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
    for (page, first, second) in [
        ("<p>One<br>Two</p>", "One\nTwo", ""),
        ("<TABLE border=0><tr><td>One</td></tr>", "One", "Two"),
        ("<\0t\0a\0b\0l\0e\0>", "One", "Two"),
    ] {
        copy_page(canvas, "One\r\nTwo\r\n", page);
        imp.paste();
        wait_for(|| values()[1] != SONGS[1]);
        assert_eq!(values()[1..], [first, second], "{page}");
        canvas.with_grid(Grid::undo);
    }
    canvas.clipboard().set_text("");
    imp.paste();
    canvas.clipboard().set_text("Late");
    imp.paste();
    // The window has what the cell had, so nothing may come to the cell now.
    imp.start_edit();
    let dialog = Shown::opened("“Two”");
    for _ in 0..50 {
        glib::MainContext::default().iteration(false);
    }
    dialog.button("_OK").emit_clicked();
    dialog.closes();
    assert_eq!(values(), SONGS);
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
    let parent = canvas.root().and_downcast::<gtk::Window>().unwrap();
    let dialog = cells::edit_lyrics(canvas.cells(), &parent, asked.unwrap());
    let window = Shown::opened("“Three”");
    let text = &dialog.text;
    let take = || {
        let read = glib::MainContext::default().block_on(text.read(file));
        read.inspect(|read| text.replace(read));
    };
    std::fs::write(file, b"[00:01.00]Caf\xe9\r\n[00:02.00]Bar").unwrap();
    take();
    assert_eq!(window.text(), "[00:01.00]Café\n[00:02.00]Bar");
    // Until the text is there, nothing else changes it or takes it.
    text.wait(true);
    let [ok, open] = ["_OK", "Open _File…"].map(|label| window.button(label));
    assert!(!ok.is_sensitive() && !open.is_sensitive());
    press_key(&window.0, gdk::Key::Return, gdk::ModifierType::CONTROL_MASK);
    assert!(window.0.is_visible());
    text.wait(false);
    assert!(ok.is_sensitive() && open.is_sensitive());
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
