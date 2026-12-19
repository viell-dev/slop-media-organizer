//! Issues in a window: the button in its bottom right corner that lights up while there are
//! any, and the list it opens, with a way to the files it names.

use std::rc::Rc;

use gtk::{accessible::Property, gio, glib, pango, prelude::*};
use slop_media_organizer::issues::Issue;

use super::editor::count;

pub(super) const TITLE: &str = "Issues";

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
    let listed = issues.len();
    let mut files = Vec::with_capacity(listed);
    let items = issues.into_iter().map(|(issue, file)| {
        files.push(file);
        glib::BoxedAnyObject::new(issue)
    });
    let model: gio::ListStore = items.collect();
    let selection = gtk::MultiSelection::new(Some(model));
    // One issue is a common case, and Enter then shows its file.
    selection.select_item(0, true);
    let list = gtk::ListView::builder()
        .model(&selection)
        .factory(&blocks())
        .show_separators(true)
        .build();
    list.update_property(&[Property::Label(TITLE)]);
    let body = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .hexpand(true)
        .vexpand(true)
        .child(&list)
        .build();
    let note = gtk::Label::builder()
        .label(if total > listed {
            format!("The first {listed} of {total} issues")
        } else {
            count(total, "issue", "issues")
        })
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
    layout.append(&body);
    layout.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    layout.append(&controls);

    let window = gtk::Window::builder()
        .title(TITLE)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(640)
        .default_height(480)
        .child(&layout)
        .build();
    window.set_default_widget(Some(&show_button));
    close.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    connect_show(&window, &list, &selection, &show_button, files, show);
    super::close_on_escape(&window);
    list.connect_map(|list| {
        list.scroll_to(0, gtk::ListScrollFlags::FOCUS, None);
    });
    window.present();
    window
}

/// Build the blocks of text in the list: what failed, the folder, which has its full path in its
/// tooltip, the reason, and the full message where it says more.
fn blocks() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let block = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        for class in ["heading", "dim-label", "", "dim-label"] {
            let line = gtk::Label::builder()
                .xalign(0.0)
                .halign(gtk::Align::Start)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .build();
            if !class.is_empty() {
                line.add_css_class(class);
            }
            block.append(&line);
        }
        item.set_child(Some(&block));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let (Some(issue), Some(block)) = (
            item.item().and_downcast::<glib::BoxedAnyObject>(),
            item.child(),
        ) else {
            return;
        };
        let issue = issue.borrow::<Issue>();
        let title = issue.title();
        let place = issue.place().map(|place| format!("Path: {place}"));
        let reason = issue.reason();
        let detail = issue.detail();
        let lines = [
            Some(title.as_str()),
            place.as_deref(),
            Some(&reason),
            detail.as_deref(),
        ];
        let mut label = block.first_child().and_downcast::<gtk::Label>();
        for (index, text) in lines.into_iter().enumerate() {
            let Some(line) = label else {
                return;
            };
            line.set_text(text.unwrap_or_default());
            line.set_visible(text.is_some());
            if index == 1 {
                line.set_tooltip_text(issue.folder().as_deref());
            }
            label = line.next_sibling().and_downcast();
        }
        item.set_accessible_label(&title);
        item.set_accessible_description(&reason);
    });
    factory
}

/// Make the button, and Enter and a double-click in the list, close the window and pass the
/// selected ones among `files` to `show`.
fn connect_show<T: Copy + PartialEq + 'static>(
    window: &gtk::Window,
    list: &gtk::ListView,
    selection: &gtk::MultiSelection,
    button: &gtk::Button,
    files: Vec<Option<T>>,
    show: impl Fn(Vec<T>) + 'static,
) {
    let weak = selection.downgrade();
    let selected = Rc::new(move || -> Vec<T> {
        let Some(selection) = weak.upgrade() else {
            return Vec::new();
        };
        let issues = (0..).zip(&files);
        let mut selected: Vec<_> = issues
            .filter(|(position, _)| selection.is_selected(*position))
            .filter_map(|(_, file)| *file)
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
    selection.connect_selection_changed(move |_, _, _| update());
    button.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| {
            let files = selected();
            // The list reaches this even while the button is insensitive.
            if !files.is_empty() {
                window.close();
                show(files);
            }
        }
    ));
    list.connect_activate(glib::clone!(
        #[weak]
        button,
        move |_, _| button.emit_clicked()
    ));
}

/// The open list, for tests.
#[cfg(test)]
pub(super) struct Opened {
    pub(super) window: gtk::Window,
    pub(super) list: gtk::ListView,
    /// How many issues there are.
    pub(super) note: gtk::Label,
    /// **Show in List**.
    pub(super) show: gtk::Button,
}

#[cfg(test)]
impl Opened {
    /// Wait for the list to open.
    pub(super) fn wait() -> Self {
        let find = || {
            gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|window| window.downcast::<gtk::Window>().ok())
                .find(|window| window.is_visible() && window.title().as_deref() == Some(TITLE))
        };
        super::wait_for(|| find().is_some());
        let window = find().unwrap();
        let layout = window.child().unwrap();
        let body = layout.first_child().and_downcast::<gtk::ScrolledWindow>();
        let controls = layout.last_child().unwrap();
        Self {
            list: body.unwrap().child().and_downcast().unwrap(),
            note: controls.first_child().and_downcast().unwrap(),
            show: controls.last_child().and_downcast().unwrap(),
            window,
        }
    }

    /// The title, folder and reason of every issue.
    pub(super) fn issues(&self) -> Vec<[String; 3]> {
        let model = self.list.model().unwrap();
        let items = model.snapshot().into_iter();
        items
            .map(|item| {
                let item = item.downcast::<glib::BoxedAnyObject>().unwrap();
                let issue = item.borrow::<Issue>();
                [
                    issue.title(),
                    issue.place().unwrap_or_default(),
                    issue.reason().into_owned(),
                ]
            })
            .collect()
    }

    /// Select only the issue at `position`, as a click does.
    pub(super) fn select(&self, position: u32) {
        self.list.model().unwrap().select_item(position, true);
    }
}
