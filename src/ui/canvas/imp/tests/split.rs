//! Split cells in a window.

use std::{cell::RefCell, path::Path, rc::Rc};

use gtk::{gdk, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::{Column, Records, splitting},
    grid::{Grid, Position, RecordId, Select},
    tags::{self, Custom, Field},
};

use super::{Widget, click};
use crate::ui::{opened, press_key, wait_for, widgets};

const ARTIST: usize = 0;
const SORT: usize = 1;

/// The tags of the songs: the title, the artists, and the sort order.
const SONGS: [(&str, &[&str], &str); 4] = [
    (
        "One",
        &["Nora Vale ft. Tom Reed"],
        "Vale, Nora ft. Reed, Tom",
    ),
    ("Two", &["Nora Vale", "Tom Reed"], ""),
    ("Three", &["Paper & Glass feat. Kim"], ""),
    ("Four", &["Kim"], ""),
];

/// A grid with the songs, of which it shows the artist, the sort order and the format.
fn songs() -> Grid {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let names = SONGS.map(|(title, ..)| format!("{title}.flac").into());
    let mut records = Records::new("music".into(), names.into(), Custom::default());
    for (record, (title, artists, sort)) in (0..).map(RecordId).zip(SONGS) {
        let mut data = tags::read(&fixture, &Custom::default()).unwrap();
        for (field, values) in [
            (Field::Title, &[title][..]),
            (Field::Artist, artists),
            (Field::ArtistSort, &[sort]),
            (Field::Genre, &["Rock/Pop;R&B/Hip-Hop"]),
        ] {
            let values = values.iter().map(|&value| value.to_owned());
            data.fields
                .insert(field, values.filter(|value| !value.is_empty()).collect());
        }
        records.set(record, Ok(data));
    }
    let shown = [
        Column::Tag(Field::Artist),
        Column::Tag(Field::ArtistSort),
        Column::Format,
        Column::Tag(Field::Genre),
    ];
    let shown = shown.map(|column| records.columns().field(column).unwrap());
    let mut grid = Grid::new(Box::new(records));
    let others = grid.column_layout().map(|(field, _)| field);
    let others = others.filter(|field| !shown.contains(field));
    let layout = shown.into_iter().map(|field| (field, true));
    let layout: Vec<_> = layout.chain(others.map(|field| (field, false))).collect();
    grid.set_column_layout(layout);
    grid
}

const fn at(row: u32, column: usize) -> Position {
    Position { row, column }
}

/// The window of a canvas, in which a dialog of the cell at the cursor can be opened.
struct Window {
    canvas: Widget,
    window: gtk::Window,
}

impl Window {
    fn select(&self, position: Position) {
        self.canvas
            .with_grid(|grid| grid.select(position, Select::Replace));
    }

    fn run(&self, action: &str) {
        self.canvas.activate_action(action, None).unwrap();
    }

    fn status(&self) -> String {
        let status = self.canvas.cells().status();
        status.text().into()
    }

    fn text(&self, position: Position) -> String {
        self.canvas
            .read_grid(|grid| grid.text(position).into_owned())
    }

    /// The split of a cell, with bars around the names.
    fn split(&self, position: Position) -> Option<String> {
        self.canvas.read_grid(|grid| {
            let split = grid.split(grid.cell(position))?;
            Some(split.replace('␟', "|"))
        })
    }
}

/// A dialog with a list of rows, such as the one that splits a cell.
pub(super) struct Dialog(pub(super) gtk::Window);

impl Dialog {
    fn opened(column: &str, song: &str) -> Self {
        Self(opened(&format!("Split {column} of “{song}”")))
    }

    /// The texts before the names and the names, with a bar between them.
    fn rows(&self) -> String {
        let entries = widgets::<gtk::Entry>(&self.0).into_iter();
        let entries: Vec<_> = entries.map(|entry| entry.text()).collect();
        entries.join("|")
    }

    pub(super) fn entry(&self, index: usize) -> gtk::Entry {
        widgets::<gtk::Entry>(&self.0).remove(index)
    }

    pub(super) fn select(&self, row: i32) {
        let list = widgets::<gtk::ListBox>(&self.0).remove(0);
        list.select_row(list.row_at_index(row).as_ref());
    }

    pub(super) fn button(&self, label: &str) -> gtk::Button {
        let buttons = widgets::<gtk::Button>(&self.0).into_iter();
        let mut buttons = buttons.filter(|button| button.label().is_some_and(|l| l == label));
        buttons.next().expect(label)
    }

    /// Whether the text before the name of a row can be changed.
    fn takes_text_before(&self, row: usize) -> bool {
        self.entry(2 * row).is_sensitive()
    }

    /// The buttons with these labels that can be pressed.
    pub(super) fn sensitive<'a>(&self, labels: &[&'a str]) -> Vec<&'a str> {
        let labels = labels.iter().copied();
        labels
            .filter(|label| self.button(label).is_sensitive())
            .collect()
    }

    fn origin(&self) -> gtk::DropDown {
        widgets::<gtk::DropDown>(&self.0).remove(0)
    }

    fn replace(&self) -> gtk::CheckButton {
        let checks = widgets::<gtk::CheckButton>(&self.0).into_iter();
        let mut checks = checks.filter(|check| check.label().is_some());
        checks.next().unwrap()
    }

    /// What is wrong, if anything is.
    fn message(&self) -> Option<String> {
        let mut labels = widgets::<gtk::Label>(&self.0).into_iter();
        let label = labels.find(|label| label.has_css_class("error"))?;
        label.is_visible().then(|| label.text().into())
    }

    pub(super) fn says(&self, text: &str) -> bool {
        let mut labels = widgets::<gtk::Label>(&self.0).into_iter();
        labels.any(|label| label.text() == text && label.is_visible())
    }

    pub(super) fn press(self, label: &str) {
        self.button(label).emit_clicked();
        wait_for(|| !self.0.is_visible());
        let window = self.0.downgrade();
        drop(self);
        wait_for(|| window.upgrade().is_none());
    }
}

pub(super) fn split_cells() {
    let view = crate::ui::build(songs());
    let window = gtk::Window::builder()
        .default_width(700)
        .default_height(400)
        .child(&view.frame.layout)
        .build();
    window.present();
    let window = Window {
        canvas: view.canvas,
        window,
    };
    wait_for(|| window.canvas.is_drawable());
    button(&window);
    change_a_split(&window);
    separate_values(&window);
    copy(&window);
    never_split(&window);
    many(&window);
    sort_order(&window);
    value_list(&window);
    window.window.close();
}

/// The button is in the cell at the cursor and the one below the pointer, if it can be split.
fn button(window: &Window) {
    let canvas = window.canvas.imp();
    window.select(at(0, 2));
    let (x, y, width) = canvas.cell_bounds(at(0, ARTIST));
    let (right, middle) = (x + width - 5, y + 5);
    canvas.point_at(Some((x + 5, middle)));
    assert_eq!(canvas.pointed_cell(), Some(at(0, ARTIST)));
    assert_eq!(canvas.pointed_button(), None);
    canvas.point_at(Some((right, middle)));
    assert_eq!(canvas.pointed_button(), Some(at(0, ARTIST)));
    let tip = |x| canvas.tip_at(x, middle, false).map(|(text, _)| text);
    assert_eq!(tip(right).as_deref(), Some("Split (F4)"));
    assert_eq!(tip(x + 5), None);
    let (x, _, width) = canvas.cell_bounds(at(0, 2));
    canvas.point_at(Some((x + width - 5, middle)));
    assert_eq!(canvas.pointed_cell(), None, "the format is no such tag");
    canvas.point_at(None);

    window.run("grid.split");
    assert_eq!(
        window.status(),
        "Choose a cell of artists, or of a tag with several values such as Genre or Label"
    );
    click(&window.canvas, 1, right, middle);
    let dialog = Dialog::opened("Artist", "One");
    assert_eq!(window.canvas.read_grid(Grid::cursor), Some(at(0, ARTIST)));
    assert!(press_key(
        &dialog.0,
        gdk::Key::Escape,
        gdk::ModifierType::empty()
    ));
    wait_for(|| !dialog.0.is_visible());
    assert_eq!(window.canvas.pending_edits(), 0);
}

fn change_a_split(window: &Window) {
    let artist = at(0, ARTIST);
    window.run("grid.split");
    let dialog = Dialog::opened("Artist", "One");
    assert_eq!(dialog.rows(), "|Nora Vale| ft. |Tom Reed");
    assert!(!dialog.takes_text_before(0), "the first name joins nothing");
    assert!(dialog.takes_text_before(1));
    assert!(!dialog.origin().is_sensitive(), "there is a single guess");
    assert!(!dialog.button("Remove Spl_it").is_visible());
    let moves = ["Move _Up", "Move _Down", "_Join with Previous"];
    assert_eq!(dialog.sensitive(&moves), ["Move _Down"]);
    dialog.replace().set_active(true);
    assert_eq!(dialog.rows(), "|Nora Vale| feat. |Tom Reed");
    assert!(dialog.says("Nora Vale ft. Tom Reed"), "the tag now");
    assert!(dialog.says("Nora Vale feat. Tom Reed"), "and afterwards");
    dialog.replace().set_active(false);
    assert_eq!(dialog.rows(), "|Nora Vale| ft. |Tom Reed");
    dialog.replace().set_active(true);
    dialog.press("_Split");
    assert_eq!(window.status(), "1 cell changed");
    assert_eq!(window.text(artist), "Nora Vale feat. Tom Reed");
    let split = || window.split(artist);
    assert_eq!(split().as_deref(), Some("|Nora Vale| feat. |Tom Reed|"));

    // Neither typing nor other text changes the names of a split.
    press_key(&window.canvas, gdk::Key::x, gdk::ModifierType::empty());
    assert!(window.canvas.editor().is_none());
    assert!(window.status().starts_with("This cell is split."));
    window.canvas.imp().run_bulk(|grid| grid.fill("Kim"));
    assert_eq!(
        window.status(),
        "No cells changed. A split cell was skipped"
    );

    window.run("grid.open");
    let dialog = Dialog::opened("Artist", "One");
    assert!(window.canvas.editor().is_none());
    assert!(!dialog.replace().is_active());
    assert!(dialog.origin().is_sensitive());
    dialog.button("_Add").emit_clicked();
    assert_eq!(dialog.rows(), "|Nora Vale||| feat. |Tom Reed");
    let message = dialog.message().unwrap();
    assert_eq!(message, "Enter the text before name 2, such as a joiner.");
    assert!(!dialog.button("_Split").is_sensitive());
    dialog.entry(2).set_text(", ");
    dialog.entry(3).set_text("Kim");
    assert_eq!(dialog.message(), None);
    assert_eq!(dialog.sensitive(&moves), moves);
    dialog.button("Move _Up").emit_clicked();
    assert_eq!(dialog.rows(), "|Kim|, |Nora Vale| feat. |Tom Reed");
    assert!(!dialog.takes_text_before(0), "the name that is first now");
    assert!(dialog.takes_text_before(1));
    dialog.select(2);
    dialog.button("_Remove").emit_clicked();
    assert_eq!(dialog.rows(), "|Kim|, |Nora Vale");
    dialog.press("_Split");
    assert_eq!(split().as_deref(), Some("|Kim|, |Nora Vale|"));

    window.run("grid.edit");
    let dialog = Dialog::opened("Artist", "One");
    dialog.press("Remove Spl_it");
    assert_eq!(split(), None);
    assert_eq!(window.text(artist), "Kim, Nora Vale");
    for _ in 0..2 {
        window.run("grid.undo");
    }
    assert_eq!(split().as_deref(), Some("|Nora Vale| feat. |Tom Reed|"));

    // Text that the tag does start with can be taken out.
    window.canvas.imp().run_bulk(|grid| {
        let bracketed = "(␟Nora Vale␟ & ␟Kim␟".to_owned();
        grid.resplit([(grid.cell(artist), bracketed)])
    });
    window.run("grid.split");
    let dialog = Dialog::opened("Artist", "One");
    assert_eq!(dialog.rows(), "(|Nora Vale| & |Kim");
    assert!(dialog.takes_text_before(0));
    dialog.entry(0).set_text("");
    dialog.press("_Split");
    assert_eq!(split().as_deref(), Some("|Nora Vale| & |Kim|"));
    for _ in 0..2 {
        window.run("grid.undo");
    }

    // Nothing is wrong with an empty cell until the user has added a row.
    let empty = [(artist, String::new())];
    window.canvas.imp().run_bulk(|grid| {
        let cells = empty.map(|(position, text)| (grid.cell(position), text));
        grid.resplit(cells)
    });
    window.run("grid.split");
    let dialog = Dialog::opened("Artist", "One");
    assert_eq!(dialog.rows(), "|");
    assert_eq!(dialog.message(), None);
    assert!(!dialog.button("_Split").is_sensitive());
    dialog.button("_Add").emit_clicked();
    assert!(dialog.message().is_some());
    dialog.press("_Cancel");
    window.run("grid.undo");
}

/// Nothing says what belongs between the values, so the user has to.
fn separate_values(window: &Window) {
    let artist = at(1, ARTIST);
    window.select(artist);
    assert_eq!(window.text(artist), "Nora Vale; Tom Reed");
    window.run("grid.split");
    let dialog = Dialog::opened("Artist", "Two");
    assert_eq!(dialog.rows(), "|Nora Vale||Tom Reed");
    let message =
        "Enter the text between “Nora Vale” and “Tom Reed”, such as “ & ” with its spaces.";
    assert_eq!(dialog.message().as_deref(), Some(message));
    assert!(!dialog.button("_Split").is_sensitive());
    assert!(dialog.entry(2).has_css_class("error"));
    dialog.entry(2).set_text(" & ");
    assert!(!dialog.entry(2).has_css_class("error"));
    dialog.press("_Split");
    assert_eq!(
        window.split(artist).as_deref(),
        Some("|Nora Vale| & |Tom Reed|")
    );
}

/// A copied split stays one in this app.
fn copy(window: &Window) {
    window.run("grid.copy");
    let last = at(3, ARTIST);
    window.select(last);
    window.run("grid.paste");
    wait_for(|| window.split(last).as_deref() == Some("|Nora Vale| & |Tom Reed|"));
    window.run("grid.cut");
    assert_eq!(
        (window.text(last), window.split(last)),
        (String::new(), None)
    );
    window.run("grid.undo");
    window.run("grid.undo");
    assert_eq!(window.text(last), "Kim");
}

fn never_split(window: &Window) {
    let kept = Rc::new(RefCell::new(Vec::new()));
    let keep = {
        let kept = Rc::clone(&kept);
        move |name: &str| {
            if name == "Glass" {
                return Err("The settings cannot be stored".to_owned());
            }
            kept.borrow_mut().push(name.to_owned());
            Ok(())
        }
    };
    window.canvas.cells().connect_never_split(keep);
    window.select(at(2, ARTIST));
    window.run("grid.split");
    let dialog = Dialog::opened("Artist", "Three");
    assert_eq!(dialog.rows(), "|Paper| & |Glass| feat. |Kim");
    let ask = || {
        dialog.button("_Never Split").emit_clicked();
        Dialog(opened("Never Split"))
    };
    // A name without a joiner is never split anyway, so this suggests the whole text.
    let prompt = ask();
    assert_eq!(prompt.entry(0).text(), "Paper & Glass feat. Kim");
    prompt.entry(0).set_text("Glass");
    prompt.button("_Never Split").emit_clicked();
    let message = prompt.message();
    assert_eq!(message.as_deref(), Some("The settings cannot be stored"));
    prompt.press("_Cancel");

    dialog.select(1);
    dialog.button("_Join with Previous").emit_clicked();
    assert_eq!(dialog.rows(), "|Paper & Glass| feat. |Kim");
    let prompt = ask();
    assert_eq!(prompt.entry(0).text(), "Paper & Glass");
    prompt.press("_Never Split");
    assert_eq!(*kept.borrow(), ["Paper & Glass"]);
    assert_eq!(dialog.rows(), "|Paper & Glass| feat. |Kim", "a new guess");
    dialog.press("_Cancel");
}

/// The command splits what is not split yet, and leaves separate values to the dialog.
fn many(window: &Window) {
    let artist = window.canvas.read_grid(|grid| grid.cell(at(1, ARTIST)));
    let values = "Nora Vale; Tom Reed".to_owned();
    window
        .canvas
        .with_grid(|grid| grid.resplit([(artist, values)]));
    window.run("grid.select-all");
    window.run("grid.split-selected");
    assert_eq!(
        window.status(),
        "6 cells split, 2 of them with artists. 1 cell with separate values skipped, as these need \
         the dialog"
    );
    let split = window.split(at(2, ARTIST));
    assert_eq!(split.as_deref(), Some("|Paper & Glass| feat. |Kim|"));
    let split = window.split(at(0, SORT));
    assert_eq!(split.as_deref(), Some("|Vale, Nora| ft. |Reed, Tom|"));
    window.run("grid.split-selected");
    assert!(window.status().starts_with("No cells split. 1 cell with"));
}

/// The dialog of a sort order also shows the names that it is for.
fn sort_order(window: &Window) {
    window.run("grid.undo");
    window.select(at(0, SORT));
    window.run("grid.split");
    let dialog = Dialog::opened("Artist sort", "One");
    assert_eq!(dialog.rows(), "|Vale, Nora| ft. |Reed, Tom");
    let list = widgets::<gtk::ListBox>(&dialog.0).remove(0);
    let names = widgets::<gtk::Label>(&list).into_iter();
    let names: Vec<_> = names.map(|name| name.text()).collect();
    assert_eq!(names, ["Nora Vale", "Tom Reed"]);
    let uneven = "Artist has 2 names. The library only uses a sort order with as many names.";
    assert!(!dialog.says(uneven));
    dialog.select(1);
    dialog.button("_Join with Previous").emit_clicked();
    assert_eq!(dialog.rows(), "|Vale, Nora ft. Reed, Tom");
    let names = widgets::<gtk::Label>(&list).len();
    assert!(dialog.says(uneven) && names == 2, "it shows both names");
    dialog.press("_Cancel");

    // The names are only a guess while the artist itself is not split.
    let artist = window.canvas.read_grid(|grid| grid.cell(at(0, ARTIST)));
    let text = "Nora Vale ft. Tom Reed".to_owned();
    window
        .canvas
        .with_grid(|grid| grid.resplit([(artist, text)]));
    window.run("grid.split");
    let dialog = Dialog::opened("Artist sort", "One");
    let not_split = "Artist is not split. The library only uses a sort order with as many names.";
    assert_eq!(dialog.rows(), "|Vale, Nora| ft. |Reed, Tom");
    assert!(dialog.says(not_split));
    dialog.select(1);
    dialog.button("_Join with Previous").emit_clicked();
    assert!(!dialog.says(not_split), "both are a single name");
    dialog.press("_Cancel");
    window.run("grid.undo");

    window.run("grid.split");
    let dialog = Dialog::opened("Artist sort", "One");
    dialog.press("_Split");
    let split = window.split(at(0, SORT));
    assert_eq!(split.as_deref(), Some("|Vale, Nora| ft. |Reed, Tom|"));
}

/// A list edits one cell, and the command without a dialog edits the selection in one step.
fn value_list(window: &Window) {
    let first = at(0, 3);
    window.select(first);
    window.canvas.imp().reveal_cursor();
    let (x, y, width) = window.canvas.imp().cell_bounds(first);
    let (x, y) = (x + width - 5, y + 5);
    assert_eq!(
        window.canvas.imp().tip_at(x, y, false).unwrap().0,
        "Split (F4)"
    );
    click(&window.canvas, 1, x, y);
    let dialog = Dialog::opened("Genre", "One");
    assert_eq!(dialog.rows(), "|Rock|; |Pop|; |R&B/Hip-Hop");
    assert!((0..3).all(|row| !dialog.takes_text_before(row)));
    assert!(!dialog.replace().is_visible());
    dialog.select(1);
    dialog.button("Move _Up").emit_clicked();
    assert_eq!(dialog.rows(), "|Pop|; |Rock|; |R&B/Hip-Hop");
    assert!(dialog.button("_Remove").is_sensitive());
    dialog.button("_Add").emit_clicked();
    assert_eq!(dialog.rows(), "|Pop|; ||; |Rock|; |R&B/Hip-Hop");
    assert!(!dialog.button("_Split").is_sensitive());
    let message = dialog.message();
    assert_eq!(message.as_deref(), Some("Fill in row 2, or remove it."));
    dialog.entry(3).set_text("Soul");
    dialog.select(2);
    dialog.button("_Remove").emit_clicked();
    assert_eq!(dialog.rows(), "|Pop|; |Soul|; |R&B/Hip-Hop");
    assert!(dialog.says("Pop; Soul; R&B/Hip-Hop"));
    assert!(!dialog.button("Remove Spl_it").is_visible());
    dialog.press("_Split");
    assert_eq!(window.text(first), "Pop; Soul; R&B/Hip-Hop");
    assert!(press_key(
        &window.canvas,
        gdk::Key::F4,
        gdk::ModifierType::empty()
    ));
    let dialog = Dialog::opened("Genre", "One");
    assert_eq!(dialog.rows(), "|Pop|; |Soul|; |R&B/Hip-Hop");
    dialog.entry(3).set_text("Another");
    dialog.press("_Cancel");
    assert_eq!(window.text(first), "Pop; Soul; R&B/Hip-Hop");
    let canvas = &window.canvas;
    let is_split = || canvas.read_grid(|grid| splitting::split(grid, grid.cell(first)).is_some());
    assert!(is_split());
    window.run("grid.split");
    let dialog = Dialog::opened("Genre", "One");
    dialog.press("Remove Spl_it");
    assert_eq!(window.text(first), "Pop; Soul; R&B/Hip-Hop");
    assert!(!is_split());
    // Copy the single genre just made with Remove Split. Its semicolons are part of the name.
    let next = at(1, 3);
    window.run("grid.copy");
    window.select(next);
    window.run("grid.paste");
    wait_for(|| window.text(next) == window.text(first));
    assert!(canvas.read_grid(|grid| splitting::split(grid, grid.cell(next)).is_none()));
    window.run("grid.undo");
    window.run("grid.undo");
    window.run("grid.undo");
    window.select(first);
    window
        .canvas
        .with_grid(|grid| grid.select(at(1, 3), Select::Extend));
    window.run("grid.split-selected");
    assert_eq!(window.text(first), "Rock; Pop; R&B/Hip-Hop");
    assert_eq!(window.text(at(1, 3)), window.text(first));
    window.run("grid.undo");
    assert_eq!(window.text(first), "Rock/Pop;R&B/Hip-Hop");
    assert_eq!(window.text(at(1, 3)), window.text(first));
}
