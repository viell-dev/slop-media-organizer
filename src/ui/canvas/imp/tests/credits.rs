//! The credits of songs in a window.

use std::path::Path;

use gtk::prelude::*;
use media_organizer::{
    folder::{Column, Records},
    grid::{CellId, Grid, Position, RecordId, Select},
    tags::{self, Custom, Field},
};

use super::{Widget, split::Dialog};
use crate::ui::{cells::credits, opened, testing::field, wait_for, widgets};

type Tags = &'static [(Field, &'static [&'static str])];

const SONGS: [Tags; 3] = [
    &[
        (Field::Title, &["Harbor Lights"]),
        (Field::Composer, &["Nora Vale"]),
        (
            Field::Performer,
            &["Nora Vale (guitar)", "Tom Reed (drums)"],
        ),
        (Field::Producer, &["Ida Holm"]),
    ],
    &[
        (Field::Title, &["Low Tide"]),
        (Field::Composer, &["Tom Reed"]),
        (Field::Performer, &["Tom Reed (drums)", "Kim (bass)"]),
        (Field::Producer, &["Ida Holm"]),
    ],
    &[(Field::Title, &["Night Ferry"])],
];

/// A grid with the songs and a file that cannot be read. It only shows their titles and producers.
fn songs() -> Grid {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let names = ["1.flac", "2.flac", "3.flac", "4.flac"].map(Into::into);
    let mut records = Records::new("music".into(), names.into(), Custom::default());
    for (record, song) in (0..).map(RecordId).zip(SONGS) {
        let mut data = tags::read(&fixture, &Custom::default()).unwrap();
        for (tag, values) in song {
            let values = values.iter().map(|&value| value.to_owned());
            data.fields.insert(*tag, values.collect());
        }
        records.set(record, Ok(data));
    }
    let missing = tags::read(Path::new("missing.flac"), &Custom::default());
    records.set(RecordId(3), missing);
    let shown = [Field::Title, Field::Producer].map(|tag| field(Column::Tag(tag)));
    let mut grid = Grid::new(Box::new(records));
    let others = grid.column_layout().map(|(field, _)| field);
    let others = others.filter(|field| !shown.contains(field));
    let layout = shown.into_iter().map(|field| (field, true));
    let layout: Vec<_> = layout.chain(others.map(|field| (field, false))).collect();
    grid.set_column_layout(layout);
    grid
}

/// A row as `Performer: Nora Vale, guitar`. Only a role with instruments has a comma.
fn rows(dialog: &Dialog) -> Vec<String> {
    let roles = widgets::<gtk::DropDown>(&dialog.0);
    let entries = widgets::<gtk::Entry>(&dialog.0);
    assert_eq!(entries.len(), 2 * roles.len());
    let rows = roles.iter().zip(entries.chunks(2));
    rows.map(|(role, entries)| {
        let role = role.selected_item().and_downcast::<gtk::StringObject>();
        let (role, name) = (role.unwrap().string(), entries[0].text());
        if WidgetExt::is_visible(&entries[1]) {
            format!("{role}: {name}, {}", entries[1].text())
        } else {
            format!("{role}: {name}")
        }
    })
    .collect()
}

/// Choose a role in a row, as from its list.
fn choose(dialog: &Dialog, row: usize, role: &str) {
    let list = widgets::<gtk::DropDown>(&dialog.0).remove(row);
    let roles = list.model().unwrap();
    let mut places = (0..roles.n_items()).filter(|place| {
        let known = roles.item(*place).and_downcast::<gtk::StringObject>();
        known.unwrap().string() == role
    });
    list.set_selected(places.next().unwrap());
}

pub(super) fn edit_credits() {
    let view = crate::ui::build(songs());
    let window = gtk::Window::builder()
        .default_width(700)
        .default_height(400)
        .child(&view.frame.layout)
        .build();
    window.present();
    let canvas = view.canvas;
    wait_for(|| canvas.is_drawable());
    one_song(&canvas);
    several_songs(&canvas);
    nothing_to_edit(&canvas);
    alike(&canvas, &window);
    window.close();
}

/// The value of a song, also in a column that is not shown.
fn value(canvas: &Widget, song: u32, tag: Field) -> String {
    canvas.read_grid(|grid| grid.value(cell(song, tag)).into_owned())
}

fn cell(song: u32, tag: Field) -> CellId {
    CellId {
        record: RecordId(song),
        field: field(Column::Tag(tag)),
    }
}

fn select(canvas: &Widget, rows: [u32; 2], column: usize) {
    canvas.with_grid(|grid| {
        let [first, last] = rows.map(|row| Position { row, column });
        grid.select(first, Select::Replace);
        grid.select(last, Select::Extend);
    });
}

fn status(canvas: &Widget) -> String {
    canvas.cells().status().text().into()
}

fn one_song(canvas: &Widget) {
    let open = |column| {
        select(canvas, [0, 0], column);
        canvas.activate_action("grid.credits", None).unwrap();
        Dialog(opened("Edit Credits of “Harbor Lights”"))
    };
    let dialog = open(1);
    let people = [
        "Composer: Nora Vale",
        "Performer: Nora Vale, guitar",
        "Performer: Tom Reed, drums",
        "Producer: Ida Holm",
    ];
    assert_eq!(rows(&dialog), people);
    let list = widgets::<gtk::ListBox>(&dialog.0).remove(0);
    let selected = || list.selected_row().map(|row| row.index());
    assert_eq!(selected(), Some(3), "the role of the column");
    assert!(dialog.says("The order counts among people with the same role."));
    let moves = ["_Remove", "Move _Up", "Move _Down", "_Apply"];
    assert_eq!(dialog.sensitive(&moves), ["_Remove", "Move _Up", "_Apply"]);

    dialog.select(1);
    let height = dialog.0.height();
    dialog.button("_Add").emit_clicked();
    wait_for(|| dialog.0.height() > height);
    assert_eq!(rows(&dialog)[2], "Performer: , ", "the role above");
    assert_eq!(selected(), Some(2));
    assert!(dialog.says("Enter a name in each row, or remove the row."));
    assert!(!dialog.button("_Apply").is_sensitive());
    dialog.entry(4).set_text("Nora Vale");
    dialog.entry(5).set_text("lead vocals");
    dialog.button("Move _Up").emit_clicked();
    choose(&dialog, 4, "Mixer");
    choose(&dialog, 3, "Engineer");
    assert_eq!(
        rows(&dialog),
        [
            "Composer: Nora Vale",
            "Performer: Nora Vale, lead vocals",
            "Performer: Nora Vale, guitar",
            "Engineer: Tom Reed",
            "Mixer: Ida Holm",
        ]
    );
    // The instrument comes back with a role that has one.
    choose(&dialog, 3, "Performer");
    assert_eq!(rows(&dialog)[3], "Performer: Tom Reed, drums");
    choose(&dialog, 3, "Engineer");
    dialog.press("_Apply");
    assert_eq!(status(canvas), "4 cells changed");
    let performers = "Nora Vale (lead vocals); Nora Vale (guitar)";
    assert_eq!(value(canvas, 0, Field::Performer), performers);
    assert_eq!(value(canvas, 0, Field::Engineer), "Tom Reed");
    assert_eq!(value(canvas, 0, Field::Mixer), "Ida Holm");
    assert_eq!(value(canvas, 0, Field::Producer), "");
    canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(canvas.pending_edits(), 0, "one step");

    let dialog = open(0);
    assert_eq!(rows(&dialog), people);
    assert_eq!(
        widgets::<gtk::ListBox>(&dialog.0)[0]
            .selected_row()
            .unwrap()
            .index(),
        0
    );
    for _ in people {
        dialog.button("_Remove").emit_clicked();
    }
    assert!(dialog.says("Apply removes everyone who was in this list."));
    dialog.press("Cancel");
    assert_eq!(canvas.pending_edits(), 0);
}

fn several_songs(canvas: &Widget) {
    let open = |last, title| {
        select(canvas, [0, last], 1);
        canvas.activate_action("grid.credits", None).unwrap();
        Dialog(opened(title))
    };
    let dialog = open(1, "Edit Credits of 2 Files");
    assert_eq!(
        rows(&dialog),
        ["Performer: Tom Reed, drums", "Producer: Ida Holm"]
    );
    assert!(
        dialog
            .says("This list is for all files. They also have other people, who stay as they are.")
    );
    dialog.entry(2).set_text("Ann Birch");
    dialog.press("_Apply");
    assert_eq!(status(canvas), "2 cells changed");
    for song in [0, 1] {
        assert_eq!(value(canvas, song, Field::Producer), "Ann Birch");
    }
    assert_eq!(
        value(canvas, 1, Field::Performer),
        "Tom Reed (drums); Kim (bass)"
    );
    canvas.activate_action("grid.undo", None).unwrap();

    // The last one has no tags, and the file after it cannot be read.
    let dialog = open(3, "Edit Credits of 4 Files");
    assert_eq!(rows(&dialog), ["Producer: "], "the role of the column");
    assert!(dialog.says(
        "This list is for all files. 2 of the 3 also have other people, who stay as they are. \
         1 more file has not been read, and stays as it is."
    ));
    assert!(!dialog.button("_Apply").is_sensitive());
    dialog.entry(0).set_text("Ann Birch");
    assert!(dialog.says(
        "This list is for all files. 2 of the 3 also have other people, who stay as they are. \
         1 more file has not been read, and stays as it is."
    ));
    dialog.press("_Apply");
    assert_eq!(status(canvas), "3 cells changed");
    assert_eq!(value(canvas, 0, Field::Producer), "Ida Holm; Ann Birch");
    assert_eq!(value(canvas, 2, Field::Producer), "Ann Birch");
    canvas.activate_action("grid.undo", None).unwrap();
}

fn nothing_to_edit(canvas: &Widget) {
    select(canvas, [3, 3], 0);
    canvas.activate_action("grid.credits", None).unwrap();
    assert_eq!(
        status(canvas),
        "The tags are not read yet, or cannot be read"
    );
}

/// The cells of other songs get what one song has, as for a tag that is the same in all of them.
fn alike(canvas: &Widget, window: &gtk::Window) {
    let targets = [0, 1, 2].map(|song| cell(song, Field::Producer));
    let at = cell(2, Field::Lyricist);
    credits::open_for(canvas.cells(), window, at, targets.into());
    let dialog = Dialog(opened("Edit Credits of “Night Ferry”"));
    assert_eq!(rows(&dialog), ["Lyricist: "]);
    dialog.entry(0).set_text("Kim");
    assert!(dialog.says(
        "The order counts among people with the same role. Locked tags get the same people in all \
         files."
    ));
    dialog.button("_Add").emit_clicked();
    dialog.entry(2).set_text("Ann Birch");
    choose(&dialog, 1, "Producer");
    dialog.press("_Apply");
    assert_eq!(status(canvas), "4 cells changed");
    for song in [0, 1, 2] {
        assert_eq!(value(canvas, song, Field::Producer), "Ann Birch");
    }
    assert_eq!(value(canvas, 1, Field::Lyricist), "");
    assert_eq!(value(canvas, 2, Field::Lyricist), "Kim");
    canvas.activate_action("grid.undo", None).unwrap();
}
