//! Issues in a window: the button in its bottom right corner that lights up while there are
//! any, and the list it opens, with a way to the files it names.

use std::rc::Rc;

use gtk::{accessible::Property, gdk, glib, prelude::*};
use slop_media_organizer::{
    grid::{Grid, RecordId},
    issues::{Issue, Issues},
};

use super::{canvas::Canvas, editor::count};

pub(super) const TITLE: &str = "Issues";

/// The initial width of the name and folder columns, which leaves room beside them for the
/// reason, the column that matters most here.
const NAME_WIDTH: i32 = 250;

/// The button that opens the list. It shows a warning sign, dim while there are no issues, and
/// otherwise lit up with their number beside it.
#[derive(Clone)]
pub(super) struct IssuesButton {
    pub(super) widget: gtk::Button,
    number: gtk::Label,
}

impl IssuesButton {
    pub(super) fn new() -> Self {
        let number = gtk::Label::new(None);
        let content = gtk::Box::builder().spacing(6).build();
        content.append(&gtk::Image::from_icon_name("dialog-warning-symbolic"));
        content.append(&number);
        let widget = gtk::Button::builder()
            .child(&content)
            .has_frame(false)
            .css_classes(["issues"])
            .focus_on_click(false)
            .build();
        let button = Self { widget, number };
        button.set_count(0);
        button
    }

    /// Light the button up for this number of issues, or dim it for none.
    pub(super) fn set_count(&self, issues: usize) {
        let any = issues > 0;
        self.widget.set_sensitive(any);
        self.number.set_visible(any);
        self.number.set_text(&issues.to_string());
        let text = if any {
            count(issues, "issue", "issues")
        } else {
            "No issues".to_owned()
        };
        self.widget.set_tooltip_text(Some(&text));
        self.widget.update_property(&[Property::Label(&text)]);
    }

    /// The button whose widget is `widget`.
    #[cfg(test)]
    pub(super) fn of(widget: gtk::Button) -> Self {
        let number = widget.child().and_then(|content| content.last_child());
        let number = number.and_downcast().unwrap();
        Self { widget, number }
    }

    #[cfg(test)]
    pub(super) fn count(&self) -> usize {
        if self.widget.is_sensitive() {
            self.number.text().parse().unwrap()
        } else {
            0
        }
    }
}

/// List `issues`, the first of `total` there are, in a window over `parent`. Each comes with the
/// file it is about, if the list behind the window has one. **Show in List** closes the window
/// and passes the files of the selected issues to `show`, in the order listed and each once.
/// Closing it any other way changes nothing.
pub(super) fn open<T: Copy + PartialEq + 'static>(
    parent: &gtk::Window,
    issues: Vec<(Issue, Option<T>)>,
    total: usize,
    show: impl Fn(Vec<T>) + 'static,
) -> gtk::Window {
    let (issues, files): (Vec<_>, Vec<_>) = issues.into_iter().unzip();
    let listed = issues.len();
    let mut grid = Grid::with_row_selection(Box::new(Issues::new(issues)));
    // One issue is a common case, and Enter then shows its file.
    grid.select_records([RecordId(0)], Some(RecordId(0)));
    let canvas = Canvas::new(grid);
    // The grid's own description, with its size and keys, stays.
    canvas.update_property(&[Property::Label(TITLE)]);
    for field in [Issues::NAME, Issues::FOLDER] {
        canvas.set_column_width(field, NAME_WIDTH);
    }
    canvas.connect_realize(|canvas| canvas.fit_column(Issues::REASON.0));
    let list = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&canvas)
        .build();
    let number = if total > listed {
        format!("The first {listed} of {total} issues.")
    } else {
        format!("{}.", count(total, "issue", "issues"))
    };
    let note = gtk::Label::builder()
        .label(format!(
            "{number} Rest the pointer on one for the full message."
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
        .label("_Show in List")
        .use_underline(true)
        .tooltip_text("Close this window and select the files of the selected issues in the list")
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
    connect_show(&window, &canvas, &show_button, files, show);
    canvas.connect_map(|canvas| {
        canvas.grab_focus();
    });
    window.present();
    window
}

/// Make the button, and Enter in the list, close the window and pass the selected ones among
/// `files` to `show`. Escape closes the window.
fn connect_show<T: Copy + PartialEq + 'static>(
    window: &gtk::Window,
    canvas: &Canvas,
    button: &gtk::Button,
    files: Vec<Option<T>>,
    show: impl Fn(Vec<T>) + 'static,
) {
    let weak = canvas.downgrade();
    let selected = Rc::new(move || -> Vec<T> {
        let records = weak
            .upgrade()
            .map_or_else(Vec::new, |canvas| canvas.read_grid(Grid::selected_records));
        let mut selected: Vec<_> = records
            .into_iter()
            .filter_map(|record| files[record.0 as usize])
            .collect();
        // Issues with the same file are listed together.
        selected.dedup();
        selected
    });
    let update = glib::clone!(
        #[weak]
        button,
        #[strong]
        selected,
        move || button.set_sensitive(!selected().is_empty())
    );
    update();
    canvas.connect_grid_changed(update);
    button.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| {
            let files = selected();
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

/// The open list: its window, the list and **Show in List**.
#[cfg(test)]
pub(super) fn opened() -> (gtk::Window, Canvas, gtk::Button) {
    let find = || {
        gtk::Window::list_toplevels()
            .into_iter()
            .filter_map(|window| window.downcast::<gtk::Window>().ok())
            .find(|window| window.is_visible() && window.title().as_deref() == Some(TITLE))
    };
    super::wait_for(|| find().is_some());
    let window = find().unwrap();
    let layout = window.child().unwrap();
    let list = layout
        .first_child()
        .and_downcast::<gtk::ScrolledWindow>()
        .and_then(|body| body.child())
        .and_downcast::<Canvas>()
        .unwrap();
    let show = layout
        .last_child()
        .and_then(|controls| controls.last_child())
        .and_downcast::<gtk::Button>()
        .unwrap();
    (window, list, show)
}

/// The text of every cell in the open list.
#[cfg(test)]
pub(super) fn rows(list: &Canvas) -> Vec<[String; 3]> {
    use slop_media_organizer::grid::Position;
    list.read_grid(|grid| {
        let cell = |row, column| grid.text(Position { row, column }).into_owned();
        (0..grid.rows())
            .map(|row| [0, 1, 2].map(|column| cell(row, column)))
            .collect()
    })
}
