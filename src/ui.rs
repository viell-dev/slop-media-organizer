mod benchmark;
mod canvas;

pub(crate) use benchmark::{Benchmark, run as run_benchmark};

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::grid::Grid;

use self::canvas::Canvas;

pub(crate) fn build(grid: Grid) -> gtk::Box {
    let (body, canvas) = viewport(grid);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    controls.set_margin_top(6);
    controls.set_margin_bottom(6);
    controls.set_margin_start(6);
    controls.set_margin_end(6);
    let actions = gio::SimpleActionGroup::new();
    for (label, name) in [
        ("Fill Down", "fill-down"),
        ("Sort Column", "sort-column"),
        ("Move Column Left", "move-column-left"),
        ("Move Column Right", "move-column-right"),
    ] {
        let action_name = format!("grid.{name}");
        controls.append(
            &gtk::Button::builder()
                .label(label)
                .action_name(&action_name)
                // Clicking a toolbar button keeps keyboard focus in the grid.
                .focus_on_click(false)
                .build(),
        );

        // The toolbar is a sibling of the canvas, so forward its actions to the widget.
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(glib::clone!(
            #[weak]
            canvas,
            move |_, _| {
                canvas
                    .activate_action(&action_name, None)
                    .expect("toolbar action is installed on the canvas");
            }
        ));
        actions.add_action(&action);
    }
    controls.insert_action_group("grid", Some(&actions));

    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    layout.append(&body);
    layout.append(&controls);
    canvas.connect_map(|canvas| {
        canvas.grab_focus();
    });
    layout
}

fn viewport(grid: Grid) -> (gtk::Grid, Canvas) {
    let canvas = Canvas::new(grid);
    let horizontal = gtk::Scrollbar::new(
        gtk::Orientation::Horizontal,
        Some(canvas.horizontal_adjustment()),
    );
    let vertical = gtk::Scrollbar::new(
        gtk::Orientation::Vertical,
        Some(canvas.vertical_adjustment()),
    );
    let body = gtk::Grid::new();
    body.attach(&canvas, 0, 0, 1, 1);
    body.attach(&vertical, 1, 0, 1, 1);
    body.attach(&horizontal, 0, 1, 1, 1);
    (body, canvas)
}
