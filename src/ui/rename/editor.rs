//! The window that makes or changes a template. The folders and the file name are steps, and the
//! parts of the selected step are below them.

mod place;
mod steps;

pub(super) use self::place::name as place_name;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

use gtk::{accessible::Relation, glib, prelude::*};
use slop_media_organizer::{
    rename::{Action, Content, Level, Part, Template},
    tags::Custom,
};

use self::{place::Places, steps::Steps};
use super::{part, picker::Picker};
use crate::ui::{
    dialog,
    icons::Icon,
    settings::{heading, note},
    toolbar::Toolbar,
};

const ACTIONS: [(Action, &str); 3] = [
    (Action::Rename, "Rename only"),
    (Action::Move, "Move and rename"),
    (Action::Copy, "Copy and rename"),
];

/// What the window has to know about the library.
pub(super) struct Known {
    pub(super) custom: Custom,
    /// The library folders.
    pub(super) folders: Vec<PathBuf>,
}

/// Does something with the part at a place.
type Act = fn(&Rc<Editor>, usize);

struct Editor {
    window: glib::WeakRef<gtk::Window>,
    custom: Custom,
    draft: RefCell<Template>,
    /// The selected step: a folder by its place, or the file after them.
    step: Cell<usize>,
    /// The selected part of it.
    chosen: Cell<Option<usize>>,
    /// Whether a name belongs to another template.
    taken: Box<dyn Fn(&str) -> bool>,
    steps: Steps,
    places: Rc<Places>,
    widgets: Widgets,
}

struct Widgets {
    name: gtk::Entry,
    action: gtk::DropDown,
    /// What is only there for templates with folders.
    moving: gtk::Box,
    /// The name of the selected step, and its parts.
    title: gtk::Label,
    parts: Toolbar,
    empty: gtk::Label,
    /// What acts on the selected part.
    edit: gtk::Button,
    left: gtk::Button,
    right: gtk::Button,
    remove: gtk::Button,
    /// Why the template cannot be saved.
    message: gtk::Label,
    save: gtk::Button,
}

/// The parts of a step as text, with the tags by the names of their columns.
fn shown(level: &Level, custom: &Custom) -> String {
    level.iter().map(|part| shown_part(part, custom)).collect()
}

fn shown_part(part: &Part, custom: &Custom) -> String {
    match &part.content {
        Content::Text(text) => text.clone(),
        Content::Value(written) => {
            let title = written.value.title(custom);
            format!("{}{{{title}}}{}", written.before, written.after)
        }
    }
}

/// A text with symbols for the spaces at its ends.
fn with_spaces(text: &str) -> String {
    let symbols = |count: usize| "␣".repeat(count);
    let start = text.trim_start_matches(' ');
    let middle = start.trim_end_matches(' ');
    let (before, after) = (text.len() - start.len(), start.len() - middle.len());
    format!("{}{middle}{}", symbols(before), symbols(after))
}

/// Edit a template in a window over `parent`: one of the user's own if it `exists`, or else a new
/// one. `taken` says whether another template has a name. `save` keeps the template, or says why it
/// could not.
pub(super) fn open(
    parent: &gtk::Window,
    template: Template,
    exists: bool,
    known: &Known,
    taken: impl Fn(&str) -> bool + 'static,
    save: impl Fn(Template) -> Result<(), String> + 'static,
) {
    let title = if exists {
        "Edit Template"
    } else {
        "New Template"
    };
    let (window, content) = dialog::titled(parent, Icon::Rename, title, 700);
    let step = if template.action == Action::Rename {
        0
    } else {
        template.folders.len()
    };
    let places = Places::new(&window, &template.place, &known.folders);
    let editor = Rc::new_cyclic(|this| Editor {
        window: window.downgrade(),
        custom: known.custom.clone(),
        step: Cell::new(step),
        chosen: Cell::default(),
        taken: Box::new(taken),
        steps: Steps::new(this.clone()),
        places,
        widgets: Widgets::new(&template),
        draft: RefCell::new(template),
    });
    editor.arrange(&content);
    editor.connect();
    dialog::buttons(&window, &content, &editor.widgets.save);
    editor.show();
    editor.widgets.name.grab_focus();
    editor.widgets.save.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        editor,
        move |_| {
            let mut template = editor.draft.borrow().clone();
            let name = template.name.trim().to_owned();
            template.name = name;
            match save(template.tidy()) {
                Ok(()) => window.close(),
                Err(error) => editor.say(&error),
            }
        }
    ));
    window.present();
    // The window holds what it edits.
    let held = Cell::new(Some(editor));
    window.connect_destroy(move |_| drop(held.take()));
}

impl Widgets {
    fn new(template: &Template) -> Self {
        let action = gtk::DropDown::from_strings(&ACTIONS.map(|(_, name)| name));
        let chosen = (0..).zip(ACTIONS);
        let mut chosen = chosen.filter(|(_, (action, _))| *action == template.action);
        action.set_selected(chosen.next().map_or(0, |(index, _)| index));
        let button = |label: &str| gtk::Button::builder().label(label).build();
        let parts = Toolbar::new("Parts");
        parts.set_css_classes(&["name-parts"]);
        Self {
            name: gtk::Entry::builder()
                .text(&template.name)
                .hexpand(true)
                .activates_default(true)
                .build(),
            action,
            moving: gtk::Box::new(gtk::Orientation::Vertical, 8),
            title: heading(""),
            parts,
            empty: note(""),
            edit: button("Edit…"),
            left: button("Move Left"),
            right: button("Move Right"),
            remove: button("Remove"),
            message: gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .css_classes(["error"])
                .visible(false)
                .build(),
            save: gtk::Button::with_label("Save"),
        }
    }
}

/// A row with a name before its fields.
fn row(names: &gtk::SizeGroup, name: &str, field: &impl IsA<gtk::Widget>) -> gtk::Box {
    let label = gtk::Label::builder()
        .label(name)
        .use_underline(true)
        .xalign(0.0)
        .mnemonic_widget(field)
        .build();
    names.add_widget(&label);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.append(&label);
    row.append(field);
    row
}

impl Editor {
    fn arrange(self: &Rc<Self>, content: &gtk::Box) {
        let widgets = &self.widgets;
        let names = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        content.append(&row(&names, "_Name", &widgets.name));
        let does = row(&names, "_What it does", &widgets.action);
        does.append(&self.places.widget);
        content.append(&does);

        let options = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let about =
            note("Covers and the like go too, once all audio and video files of their folder do.");
        let draft = self.draft.borrow();
        let label = "Take the _other files of a folder along";
        let others = dialog::option(&widgets.moving, label, &about);
        others.set_active(draft.others);
        others.connect_toggled(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |check| editor.draft.borrow_mut().others = check.is_active()
        ));
        options.append(&widgets.moving);
        let about = note(
            "A FLAC file named .mp3 becomes .flac, and an .mp4 file with only sound becomes .m4a.",
        );
        let extensions = dialog::option(&options, "Correct file _extensions", &about);
        extensions.set_active(draft.extensions);
        extensions.connect_toggled(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |check| editor.draft.borrow_mut().extensions = check.is_active()
        ));
        content.append(&row(&names, "", &options));

        let title = heading("Folders and file");
        self.steps
            .list
            .update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        content.append(&title);
        let steps = dialog::scrolled(&self.steps.list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(300)
            .has_frame(true)
            .vexpand(true)
            .build();
        content.append(&steps);

        content.append(&widgets.title);
        widgets
            .parts
            .update_relation(&[Relation::LabelledBy(&[widgets.title.upcast_ref()])]);
        let parts = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["view", "name-box"])
            .build();
        parts.append(&widgets.parts);
        parts.append(&widgets.empty);
        let frame = gtk::Frame::builder().child(&parts).build();
        content.append(&frame);
        content.append(&self.buttons());
        content.append(&widgets.message);
    }

    /// The buttons that add parts and act on the selected one.
    fn buttons(self: &Rc<Self>) -> gtk::Box {
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let tag = Picker::new(
            "Add Tag",
            &self.custom,
            glib::clone!(
                #[weak(rename_to = editor)]
                self,
                move |value| editor.edit_part(None, Part::value(value))
            ),
        );
        buttons.append(&tag.button);
        let text = gtk::Button::with_label("Add Text…");
        text.connect_clicked(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |_| editor.edit_part(None, Part::text(""))
        ));
        buttons.append(&text);
        let space = gtk::Box::builder().hexpand(true).build();
        buttons.append(&space);
        let widgets = &self.widgets;
        let run: [(_, Act); 4] = [
            (&widgets.edit, Self::edit),
            (&widgets.left, |editor, at| editor.move_part(at, at - 1)),
            (&widgets.right, |editor, at| editor.move_part(at, at + 1)),
            (&widgets.remove, |editor, at| {
                editor.set_part(Some(at), None);
            }),
        ];
        for (button, run) in run {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = editor)]
                self,
                move |_| {
                    if let Some(at) = editor.chosen.get() {
                        run(&editor, at);
                    }
                }
            ));
            buttons.append(button);
        }
        buttons
    }

    fn connect(self: &Rc<Self>) {
        let widgets = &self.widgets;
        widgets.name.connect_changed(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |name| {
                editor.draft.borrow_mut().name = name.text().into();
                editor.check();
            }
        ));
        widgets.action.connect_selected_notify(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |action| {
                if let Some((action, _)) = ACTIONS.get(action.selected() as usize) {
                    editor.set_action(*action);
                }
            }
        ));
        self.places.connect_changed(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |place| editor.draft.borrow_mut().place = place
        ));
    }

    fn set_action(self: &Rc<Self>, action: Action) {
        let before = std::mem::replace(&mut self.draft.borrow_mut().action, action);
        if before == action {
            return;
        }
        if before == Action::Rename || action == Action::Rename {
            self.select(self.folders());
        }
        self.show();
    }

    /// How many folders the template has. The file is the step after them.
    fn folders(&self) -> usize {
        let draft = self.draft.borrow();
        if draft.action == Action::Rename {
            0
        } else {
            draft.folders.len()
        }
    }

    /// Read or change the parts of the selected step.
    fn with_step<R>(&self, act: impl FnOnce(&mut Level) -> R) -> R {
        let folders = self.folders();
        let mut draft = self.draft.borrow_mut();
        let step = self.step.get();
        if step < folders {
            act(&mut draft.folders[step])
        } else {
            act(&mut draft.file)
        }
    }

    fn select(&self, step: usize) {
        self.step.set(step);
        self.chosen.set(None);
    }

    /// Put an empty folder right above the file. Files that only got other names go into it now.
    fn add_folder(self: &Rc<Self>) {
        {
            let mut draft = self.draft.borrow_mut();
            if draft.action == Action::Rename {
                draft.folders.clear();
            }
            draft.folders.push(Vec::new());
            let last = draft.folders.len() - 1;
            self.select(last);
        }
        if self.draft.borrow().action == Action::Rename {
            self.draft.borrow_mut().action = Action::Move;
            // The draft has it already, so this only shows it.
            self.widgets.action.set_selected(1);
        }
        self.show();
    }

    fn remove_folder(self: &Rc<Self>, folder: usize) {
        self.draft.borrow_mut().folders.remove(folder);
        let step = self.step.get();
        if step == folder {
            self.select(self.folders());
        } else if step > folder {
            self.step.set(step - 1);
        }
        self.show();
    }

    fn move_folder(self: &Rc<Self>, from: usize, to: usize) {
        {
            let mut draft = self.draft.borrow_mut();
            let folder = draft.folders.remove(from);
            draft.folders.insert(to, folder);
        }
        self.select(to);
        self.show();
    }

    /// Open the window for a part: the one at a place, or a new one.
    fn edit_part(self: &Rc<Self>, at: Option<usize>, part: Part) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let done = glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |part| editor.set_part(at, part)
        );
        part::open(&window, &self.custom, part, done);
    }

    fn edit(self: &Rc<Self>, at: usize) {
        let part = self.with_step(|parts| parts.get(at).cloned());
        if let Some(part) = part {
            self.edit_part(Some(at), part);
        }
    }

    /// Put a part at a place, or at the end. Without a part, remove the one that is there.
    fn set_part(self: &Rc<Self>, at: Option<usize>, part: Option<Part>) {
        let chosen = self.with_step(|parts| match (at, part) {
            (Some(at), Some(part)) => {
                parts[at] = part;
                Some(at)
            }
            (Some(at), None) => {
                parts.remove(at);
                None
            }
            (None, Some(part)) => {
                parts.push(part);
                Some(parts.len() - 1)
            }
            (None, None) => None,
        });
        self.chosen.set(chosen);
        self.show();
    }

    fn move_part(self: &Rc<Self>, from: usize, to: usize) {
        self.with_step(|parts| parts.swap(from, to));
        self.chosen.set(Some(to));
        self.show();
    }

    /// Show the draft.
    fn show(self: &Rc<Self>) {
        let moves = self.draft.borrow().action != Action::Rename;
        self.places.widget.set_visible(moves);
        self.widgets.moving.set_visible(moves);
        self.steps.show(self);
        self.show_parts();
    }

    /// Show the parts of the selected step.
    fn show_parts(self: &Rc<Self>) {
        let widgets = &self.widgets;
        let (step, folders) = (self.step.get(), self.folders());
        let file = step == folders;
        widgets.title.set_text(&if file {
            "File name".to_owned()
        } else {
            format!("Folder {}", step + 1)
        });
        while let Some(part) = widgets.parts.first_child() {
            part.unparent();
        }
        let parts = self.with_step(|parts| parts.clone());
        let mut group = None;
        for (index, part) in parts.iter().enumerate() {
            let button = self.part_button(index, part);
            button.set_group(group.as_ref());
            button.set_active(self.chosen.get() == Some(index));
            widgets.parts.append(&button);
            group.get_or_insert(button);
        }
        widgets.parts.set_visible(!parts.is_empty());
        widgets.empty.set_visible(parts.is_empty());
        widgets.empty.set_text(if file {
            "(empty) A file needs a name. Add a tag or a text."
        } else {
            "(empty) Add a tag or a text, or this folder is dropped when you save."
        });
        self.show_chosen();
        self.check();
    }

    /// The button that selects a part. A double-click opens the window for it.
    fn part_button(self: &Rc<Self>, index: usize, part: &Part) -> gtk::ToggleButton {
        let text = with_spaces(&shown_part(part, &self.custom));
        let button = gtk::ToggleButton::builder()
            .label(text)
            .css_classes(["name-part"])
            .build();
        if matches!(part.content, Content::Text(_)) {
            button.add_css_class("text");
        }
        button.connect_toggled(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |button| {
                if button.is_active() && editor.chosen.get() != Some(index) {
                    editor.chosen.set(Some(index));
                    editor.show_chosen();
                }
            }
        ));
        let clicks = gtk::GestureClick::builder()
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        clicks.connect_pressed(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |clicks, count, _, _| {
                if count == 2 {
                    clicks.set_state(gtk::EventSequenceState::Claimed);
                    editor.chosen.set(Some(index));
                    editor.show_chosen();
                    editor.edit(index);
                }
            }
        ));
        button.add_controller(clicks);
        button
    }

    /// Offer what can be done with the selected part.
    fn show_chosen(&self) {
        let widgets = &self.widgets;
        let count = self.with_step(|parts| parts.len());
        let chosen = self.chosen.get();
        widgets.edit.set_sensitive(chosen.is_some());
        widgets.remove.set_sensitive(chosen.is_some());
        widgets.left.set_sensitive(chosen.is_some_and(|at| at > 0));
        widgets
            .right
            .set_sensitive(chosen.is_some_and(|at| at + 1 < count));
    }

    /// Whether the template can be saved, and why not if that is not clear.
    fn check(&self) {
        let widgets = &self.widgets;
        let draft = self.draft.borrow();
        let taken = (self.taken)(&draft.name);
        let ready = !draft.name.trim().is_empty() && !taken && !draft.file.is_empty();
        widgets.save.set_sensitive(ready);
        self.say(if taken {
            "There is another template with this name."
        } else {
            ""
        });
        if taken {
            widgets.name.add_css_class("error");
        } else {
            widgets.name.remove_css_class("error");
        }
    }

    /// Say why the template cannot be saved, or nothing.
    fn say(&self, message: &str) {
        self.widgets.message.set_visible(!message.is_empty());
        self.widgets.message.set_text(message);
    }
}
