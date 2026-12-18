//! The GTK interface: the library window, the tag editor it opens, and the grid they share.

mod canvas;
mod column_settings;
mod editor;
mod form;
mod library;

pub(crate) use canvas::MAX_ROWS;

use std::path::PathBuf;

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{grid::Grid, synthetic::Synthetic};

use self::{canvas::Canvas, editor::APP_NAME};

/// What the window shows when it opens.
#[derive(Clone, Debug)]
pub(crate) enum Start {
    /// The library.
    Empty,
    /// The library, showing this folder. It is added to the library if necessary.
    Folder(PathBuf),
    /// Generated rows for trying out the grid.
    Synthetic(u32),
}

/// The grid, its toolbar, and the status line.
pub(crate) struct View {
    pub(crate) layout: gtk::Box,
    pub(crate) canvas: Canvas,
    pub(crate) status: gtk::Label,
}

/// Build the main window.
pub(crate) fn window(app: &gtk::Application, start: Start) -> gtk::ApplicationWindow {
    let folder = match start {
        Start::Synthetic(rows) => return synthetic(app, rows),
        Start::Empty => None,
        Start::Folder(folder) => Some(folder),
    };
    library::window(app, &library::Paths::user(), folder)
}

/// The grid editor on generated rows, without files.
fn synthetic(app: &gtk::Application, rows: u32) -> gtk::ApplicationWindow {
    let view = build(Grid::new(Box::new(Synthetic::new(rows))));
    view.status
        .set_text(&format!("Synthetic demo with {rows} rows"));
    gtk::ApplicationWindow::builder()
        .application(app)
        .title(APP_NAME)
        .default_width(1180)
        .default_height(720)
        .child(&view.layout)
        .build()
}

/// Add an action to `actions` that runs the canvas action `grid.<name>`, and return its full
/// name. Toolbars and menus outside the canvas use it to reach the grid's commands.
fn forward(canvas: &Canvas, actions: &gio::SimpleActionGroup, name: &str) -> String {
    let action_name = format!("grid.{name}");
    let action = gio::SimpleAction::new(name, None);
    action.connect_activate(glib::clone!(
        #[weak]
        canvas,
        #[strong]
        action_name,
        move |_, _| {
            // Menu buttons take focus on click. Give shortcuts back to the grid
            // before running the command, even when it opens a dialog.
            canvas.grab_focus();
            canvas
                .activate_action(&action_name, None)
                .expect("forwarded action is installed on the canvas");
        }
    ));
    actions.add_action(&action);
    action_name
}

/// Build the grid with its toolbar and status line.
pub(crate) fn build(grid: Grid) -> View {
    let (body, canvas) = viewport(grid);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    controls.set_margin_top(6);
    controls.set_margin_bottom(6);
    controls.set_margin_start(6);
    controls.set_margin_end(6);
    let actions = gio::SimpleActionGroup::new();
    // The toolbar is a sibling of the canvas, so forward its actions to the widget.
    let forward = |name: &str| forward(&canvas, &actions, name);
    controls.append(
        &gtk::Button::builder()
            .label("Fill Down")
            .action_name(forward("fill-down"))
            // Clicking a toolbar button keeps keyboard focus in the grid.
            .focus_on_click(false)
            .build(),
    );
    for (label, groups) in canvas::MENUS {
        let menu = gio::Menu::new();
        for group in groups {
            let section = gio::Menu::new();
            for command in *group {
                let item = gio::MenuItem::new(Some(command.label), Some(&forward(command.name)));
                if let Some(key) = command.keys.first() {
                    item.set_attribute_value("accel", Some(&key.to_variant()));
                }
                section.append_item(&item);
            }
            menu.append_section(None, &section);
        }
        controls.append(
            &gtk::MenuButton::builder()
                .label(label)
                .menu_model(&menu)
                .build(),
        );
    }
    controls.insert_action_group("grid", Some(&actions));

    let toggle = gtk::ToggleButton::builder()
        .label("Tag Form")
        .tooltip_text("Show or hide the tag form (Ctrl+Shift+E)")
        .build();
    controls.append(&toggle);

    let status = gtk::Label::builder()
        .hexpand(true)
        .xalign(1.0)
        .ellipsize(gtk::pango::EllipsizeMode::Start)
        .margin_start(12)
        .build();
    controls.append(&status);

    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let workspace = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    body.set_hexpand(true);
    body.set_vexpand(true);
    workspace.append(&body);
    workspace.append(&form::panel(&canvas, &toggle, &layout));
    layout.append(&workspace);
    layout.append(&controls);
    let edit_status = gtk::Label::builder().xalign(0.0).margin_start(6).build();
    canvas.set_edit_status(&edit_status);
    layout.insert_child_after(&edit_status, Some(&workspace));
    layout.insert_child_after(&canvas.column_status(), Some(&edit_status));
    canvas.connect_map(|canvas| {
        canvas.grab_focus();
    });
    View {
        layout,
        canvas,
        status,
    }
}

fn viewport(grid: Grid) -> (gtk::ScrolledWindow, Canvas) {
    let canvas = Canvas::new(grid);
    let body = gtk::ScrolledWindow::builder()
        .kinetic_scrolling(true)
        .overlay_scrolling(true)
        .child(&canvas)
        .build();
    (body, canvas)
}

/// Run the main loop until `condition` holds, failing after five seconds.
#[cfg(test)]
fn wait_for(condition: impl Fn() -> bool) {
    use std::time::{Duration, Instant};

    let context = glib::MainContext::default();
    let start = Instant::now();
    while !condition() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "GTK did not update"
        );
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
fn apply_dialog(canvas: &Canvas, action: &str, title: &str, value: &str) {
    canvas.activate_action(action, None).unwrap();
    let dialog = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|widget| widget.downcast::<gtk::Window>().ok())
        .find(|window| window.title().as_deref() == Some(title))
        .expect("bulk input window");
    let content = dialog.child().and_downcast::<gtk::Box>().unwrap();
    let entry = content
        .first_child()
        .unwrap()
        .next_sibling()
        .and_downcast::<gtk::Entry>()
        .unwrap();
    entry.set_text(value);
    let button = content
        .last_child()
        .unwrap()
        .last_child()
        .and_downcast::<gtk::Button>()
        .unwrap();
    button.emit_clicked();
    assert!(!dialog.is_visible());
}
