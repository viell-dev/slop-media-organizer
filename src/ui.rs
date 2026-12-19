//! The GTK interface: the library window, the tag editor it opens, and the grid they share.

mod canvas;
mod column_settings;
mod custom_tags;
mod editor;
mod form;
mod issues;
mod library;

pub(crate) use canvas::MAX_ROWS;

use std::{path::PathBuf, rc::Rc};

use gtk::{gdk, gio, glib, prelude::*};
use slop_media_organizer::{grid::Grid, player, synthetic::Synthetic};

use self::{canvas::Canvas, editor::APP_NAME, issues::IssuesButton};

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

/// The grid, its toolbar with the status line, and the button that lists issues.
pub(crate) struct View {
    pub(crate) layout: gtk::Box,
    pub(crate) canvas: Canvas,
    pub(crate) status: gtk::Label,
    issues: IssuesButton,
}

const APP_ID: &str = "io.github.viell_dev.SlopMediaOrganizer";

/// The arguments are parsed before GTK starts, so it only sees the program name.
const ARGS: [&str; 1] = ["slop-media-organizer"];

/// Set the locale in place of GTK, which would set one that the player cannot work with. To be
/// called before anything else starts a thread.
fn set_locale() {
    player::set_locale();
    gtk::disable_setlocale();
}

/// Run the application until its windows close.
pub(crate) fn run(start: Start) -> glib::ExitCode {
    set_locale();
    let folder = match start {
        Start::Synthetic(rows) => {
            let app = gtk::Application::builder()
                .application_id(APP_ID)
                .flags(gio::ApplicationFlags::NON_UNIQUE)
                .build();
            app.connect_activate(move |app| synthetic(app, rows).present());
            return app.run_with_args(&ARGS);
        }
        Start::Empty => None,
        Start::Folder(folder) => Some(folder),
    };
    // One process per session owns the library. Starting another passes its folder to it.
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    let instance = Rc::new(library::Instance::default());
    app.connect_activate({
        let instance = Rc::clone(&instance);
        move |app| instance.present(app, &library::Paths::user(), None)
    });
    app.connect_open(move |app, files, _| {
        let folder = files.first().and_then(gio::prelude::FileExt::path);
        instance.present(app, &library::Paths::user(), folder);
    });
    if let Err(error) = app.register(gio::Cancellable::NONE) {
        eprintln!("Could not start: {error}");
        return glib::ExitCode::FAILURE;
    }
    if let Some(folder) = folder {
        // Handled here or, when the library already runs, in that process.
        app.open(&[gio::File::for_path(folder)], "");
    }
    app.run_with_args(&ARGS)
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

/// Close `dialog` when Escape is pressed and nothing in it uses the key.
fn close_on_escape(dialog: &gtk::Window) {
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        dialog,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key == gdk::Key::Escape {
                dialog.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    ));
    dialog.add_controller(keys);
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

    let issues = IssuesButton::new();
    let status = gtk::Label::builder()
        .hexpand(true)
        .xalign(1.0)
        .ellipsize(gtk::pango::EllipsizeMode::Start)
        .margin_start(12)
        .build();
    controls.append(&status);
    controls.append(&issues.widget);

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
        issues,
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
#[track_caller]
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
