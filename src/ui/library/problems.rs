//! The Problem Files window: the files that are missing or could not be read, each with a
//! short reason, and a way to them in the library.

use gtk::{accessible::Property, gdk, glib, prelude::*};
use slop_media_organizer::{
    grid::{Grid, RecordId},
    library::{FileId, Problems},
};

use super::super::{canvas::Canvas, editor::count};

pub(super) const TITLE: &str = "Problem Files";

/// The initial width of the file name and folder columns, which leaves room beside them for the
/// reason, the column that matters most here.
const NAME_WIDTH: i32 = 250;

/// List `problems`, the first of `total` there are, in a window over `parent`. **Show in
/// Library** closes it and passes the selected files to `show`, in the order listed. Closing it
/// any other way changes nothing.
pub(super) fn open(
    parent: &gtk::Window,
    problems: Problems,
    total: usize,
    show: impl Fn(Vec<FileId>) + 'static,
) -> gtk::Window {
    let mut grid = Grid::with_row_selection(Box::new(problems));
    let listed = grid.rows() as usize;
    // One problem file is the common case, and Enter then shows it.
    grid.select_records([RecordId(0)], Some(RecordId(0)));
    let canvas = Canvas::new(grid);
    // The grid's own description, with its size and keys, stays.
    canvas.update_property(&[Property::Label("Problem files")]);
    for field in [Problems::FILE_NAME, Problems::FOLDER] {
        canvas.set_column_width(field, NAME_WIDTH);
    }
    canvas.connect_realize(|canvas| canvas.fit_column(Problems::REASON.0));
    let list = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&canvas)
        .build();
    let files = match total {
        1 => "1 file is".to_owned(),
        total if total > listed => {
            format!("This list has the first {listed} of {total} files that are")
        }
        total => format!("{} are", count(total, "file", "files")),
    };
    let note = gtk::Label::builder()
        .label(format!(
            "{files} missing or could not be read. Rest the pointer on a reason for the full \
             message."
        ))
        .xalign(0.0)
        .wrap(true)
        .hexpand(true)
        .build();
    let close = gtk::Button::builder()
        .label("_Close")
        .use_underline(true)
        .build();
    let show_button = gtk::Button::builder()
        .label("_Show in Library")
        .use_underline(true)
        .tooltip_text("Close this list and select the chosen files in the library")
        .css_classes(["suggested-action"])
        .build();
    let controls = gtk::Box::builder()
        .spacing(6)
        .margin_start(8)
        .margin_end(8)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    controls.append(&note);
    controls.append(&close);
    controls.append(&show_button);
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    layout.append(&list);
    layout.append(&controls);

    let window = gtk::Window::builder()
        .title(TITLE)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(900)
        .default_height(420)
        .child(&layout)
        .build();
    window.set_default_widget(Some(&show_button));
    close.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    connect_show(&window, &canvas, &show_button, show);
    canvas.connect_map(|canvas| {
        canvas.grab_focus();
    });
    window.present();
    window
}

/// Make the button, and Enter in the list, close the window and pass the selected files to
/// `show`. Escape closes the window.
fn connect_show(
    window: &gtk::Window,
    canvas: &Canvas,
    button: &gtk::Button,
    show: impl Fn(Vec<FileId>) + 'static,
) {
    canvas.connect_grid_changed(glib::clone!(
        #[weak]
        canvas,
        #[weak]
        button,
        move || button.set_sensitive(canvas.read_grid(Grid::selected_count) > 0)
    ));
    button.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        canvas,
        move |_| {
            let files: Vec<_> = canvas.read_grid(|grid| {
                let problems = grid.source::<Problems>();
                let selected = grid.selected_records().into_iter();
                selected
                    .filter_map(|record| Some(problems?.file(record)))
                    .collect()
            });
            // Enter reaches this even while the button is insensitive.
            if !files.is_empty() {
                window.close();
                show(files);
            }
        }
    ));
    // Before the list sees the key, which it would otherwise keep.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        window,
        #[weak]
        canvas,
        #[weak]
        button,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| match key {
            gdk::Key::Escape => {
                window.close();
                glib::Propagation::Stop
            }
            gdk::Key::Return | gdk::Key::KP_Enter if canvas.has_focus() => {
                button.emit_clicked();
                glib::Propagation::Stop
            }
            _ => glib::Propagation::Proceed,
        }
    ));
    window.add_controller(keys);
}
