use std::path::Path;

use gtk::{
    AccessibleTristate::{False, Mixed, True},
    gdk,
    prelude::*,
    subclass::prelude::*,
};
use slop_media_organizer::{
    folder::{Column, Records},
    grid::{Grid, Position, RecordId, Select},
    tags::{self, Custom, Field},
};

use super::super::tests::{assert_label, click};
use crate::ui::{press_key, wait_for, widgets};

fn songs() -> Grid {
    use Field::{Medium, ReleaseStatus, ReleaseType, Title};
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.flac");
    let songs = [
        ["Glass Harbor", "Album; live", "official", "CD"],
        ["Last Light", "ep", "bootleg", "Digital Media"],
        ["Rain on Slate", "album; best of", "", "CD"],
    ];
    let columns = [Title, ReleaseType, ReleaseStatus, Medium];
    let files = songs.map(|[name, ..]| format!("{name}.flac").into());
    let mut records = Records::new("music".into(), files.into(), Custom::default());
    for (record, song) in (0..).map(RecordId).zip(songs) {
        let mut data = tags::read(&fixture, &Custom::default()).unwrap();
        for (field, text) in columns.into_iter().zip(song) {
            let values = text
                .split(tags::SEPARATOR)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            data.fields.insert(field, values.collect());
        }
        records.set(record, Ok(data));
    }
    let shown = columns.map(|field| records.columns().field(Column::Tag(field)).unwrap());
    let mut grid = Grid::new(Box::new(records));
    let others = grid
        .column_layout()
        .map(|(field, _)| field)
        .filter(|field| !shown.contains(field));
    let layout: Vec<_> = shown
        .into_iter()
        .map(|field| (field, true))
        .chain(others.map(|field| (field, false)))
        .collect();
    grid.set_column_layout(layout);
    grid
}

fn choice(popup: &gtk::Popover, word: &str) -> gtk::CheckButton {
    let label = widgets::<gtk::Label>(popup)
        .into_iter()
        .find(|label| label.text() == word)
        .unwrap();
    label.parent().and_downcast().unwrap()
}

pub(in crate::ui::canvas::imp) fn release_cells() {
    let view = crate::ui::build(songs());
    let window = gtk::Window::builder()
        .default_width(730)
        .default_height(320)
        .child(&view.layout)
        .build();
    let canvas = &view.canvas;
    canvas.connect_library_words(|words| {
        if words.field == Field::ReleaseType {
            words.count("encore");
        }
    });
    window.present();
    wait_for(|| canvas.is_drawable() && canvas.width() > 0);
    let at = |row, column| Position { row, column };
    let text = |row, column| canvas.read_grid(|grid| grid.text(at(row, column)).into_owned());
    let select =
        |row, column| canvas.with_grid(|grid| grid.select(at(row, column), Select::Replace));
    select(0, 1);
    canvas.with_grid(|grid| grid.select(at(1, 2), Select::Extend));
    let imp = canvas.imp();
    let (x, y, w) = imp.cell_bounds(at(0, 1));
    let (x, y) = (x + w - 6, y + 5);
    imp.point_at(Some((x, y)));
    assert_eq!(imp.pointed_button(), Some(at(0, 1)));
    assert_eq!(
        imp.tip_at(x, y, false).unwrap().0,
        "Choose a value (Alt+Down)"
    );
    click(canvas, 1, x, y);
    let popup = imp.chooser.get().unwrap();
    wait_for(|| popup.is_visible());
    assert!(
        widgets::<gtk::Label>(popup)
            .iter()
            .any(|label| label.text() == "Release type · 2 cells")
    );
    assert_label(popup, "Release type · 2 cells");
    let scroll = widgets::<gtk::ScrolledWindow>(popup).remove(0);
    wait_for(|| scroll.vadjustment().upper() > scroll.vadjustment().page_size());
    let album = choice(popup, "album");
    let ep = choice(popup, "ep");
    let live = choice(popup, "live");
    assert!(album.is_inconsistent() && ep.is_inconsistent() && live.is_inconsistent());
    assert_label(&album, "album");
    assert_label(&album.parent().unwrap(), "Main type");
    assert_label(&live.parent().unwrap(), "Further types");
    assert_checked(&album, Mixed);
    assert_checked(&live, Mixed);
    album.emit_activate();
    assert_checked(&album, True);
    assert_checked(&ep, False);
    assert!(album.is_active() && !album.is_inconsistent() && !ep.is_inconsistent());
    assert!(live.is_inconsistent());
    assert_eq!(text(0, 1), "Album; live");
    assert_eq!(text(1, 1), "album");
    live.emit_activate();
    assert_eq!(text(1, 1), "album; live");
    assert!(!live.is_inconsistent());
    assert_checked(&live, True);
    choice(popup, "encore").emit_activate();
    assert_eq!(text(0, 1), "Album; live; encore");
    assert_eq!(text(1, 1), "album; live; encore");
    assert_eq!(text(2, 1), "album; best of");
    assert_eq!(text(1, 2), "bootleg");
    assert!(popup.is_visible());
    popup.popdown();
    wait_for(|| canvas.has_focus());
    canvas.activate_action("grid.undo", None).unwrap();
    assert_eq!(text(0, 1), "Album; live");
    assert_eq!(text(1, 1), "album; live");
    select(0, 2);
    assert!(press_key(
        canvas,
        gdk::Key::Down,
        gdk::ModifierType::ALT_MASK
    ));
    assert!(choice(popup, "official").is_active());
    choice(popup, "promotion").set_active(true);
    wait_for(|| !popup.is_visible() && canvas.has_focus());
    assert_eq!(text(0, 2), "promotion");
    select(0, 3);
    canvas.activate_action("grid.choose", None).unwrap();
    assert!(choice(popup, "CD").is_active());
    choice(popup, "None").emit_activate();
    wait_for(|| !popup.is_visible());
    assert_eq!(text(0, 3), "");
    // A value at the end of the list is in view when the list opens.
    canvas.with_grid(|grid| grid.edit(grid.cell(at(0, 3)), "two\nlines"));
    canvas.activate_action("grid.choose", None).unwrap();
    let last = choice(popup, "two\nlines");
    let scroll = widgets::<gtk::ScrolledWindow>(popup).remove(0);
    wait_for(|| {
        let bounds = last.compute_bounds(&scroll).unwrap();
        let end = bounds.y() + bounds.height();
        last.has_focus() && bounds.height() > 0.0 && f64::from(end) <= f64::from(scroll.height())
    });
    // The mark for a line break can come from another font, which can be a bit higher.
    assert!(last.height() < 2 * choice(popup, "CD").height());
    popup.popdown();
    window.close();
}

#[expect(unsafe_code, reason = "GTK exposes its state value check only in C")]
fn assert_checked(button: &gtk::CheckButton, expected: gtk::AccessibleTristate) {
    use gtk::glib::{
        self,
        translate::{IntoGlib, ToGlibPtr, from_glib_full},
    };

    let accessible: &gtk::Accessible = button.upcast_ref();
    // SAFETY: The live button supplies a valid accessible. Checked takes a GtkAccessibleTristate,
    // and GTK returns an owned GLib string on mismatch, or NULL.
    let mismatch: Option<glib::GString> = unsafe {
        from_glib_full(gtk::ffi::gtk_test_accessible_check_state(
            accessible.to_glib_none().0,
            gtk::AccessibleState::Checked.into_glib(),
            expected.into_glib(),
        ))
    };
    assert!(mismatch.is_none(), "expected {expected:?}: {mismatch:?}");
}
