//! The window that makes or changes a template. The folders and the file name are steps, and the
//! parts of the selected step are below them.

mod place;
mod steps;

pub(super) use self::place::library_name;

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

use gtk::{accessible::Relation, glib, prelude::*};
use media_organizer::{
    rename::{Action, Level, Template},
    tags::Custom,
    tr, tr_mark,
    translation::find,
};

use self::{place::Places, steps::Steps};
use super::{parts::Parts, picker::Offer};
use crate::ui::{
    TRAILING, dialog,
    icons::Icon,
    settings::{heading, note},
};

/// The least height of the list of steps, which is that of four rows: two folders, the one that adds
/// another, and the file.
const STEPS: i32 = 4 * 30 + TRAILING;

const ACTIONS: [(Action, &str); 3] = [
    (Action::Rename, tr_mark!("Rename only")),
    (Action::Move, tr_mark!("Move and rename")),
    (Action::Copy, tr_mark!("Copy and rename")),
];

/// What the window has to know about the library.
pub(super) struct Known {
    pub(super) custom: Custom,
    /// The library folders.
    pub(super) folders: Vec<PathBuf>,
}

struct Editor {
    custom: Custom,
    draft: RefCell<Template>,
    /// The selected step: a folder by its place, or the file after them.
    step: Cell<usize>,
    /// The parts of it.
    parts: Rc<Parts>,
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
    /// The name of the selected step.
    title: gtk::Label,
    /// Why the template cannot be saved.
    message: gtk::Label,
    save: gtk::Button,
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
        tr!("Edit Template")
    } else {
        tr!("New Template")
    };
    let (window, content) = dialog::titled(parent, Icon::Rename, title, 700);
    let step = if template.action == Action::Rename {
        0
    } else {
        template.folders.len()
    };
    let places = Places::new(&window, &template.place, &known.folders);
    let widgets = Widgets::new(&template);
    let offer = Offer {
        custom: known.custom.clone(),
        names: true,
    };
    let editor = Rc::new_cyclic(|this| Editor {
        custom: known.custom.clone(),
        parts: Parts::new(offer, &widgets.title),
        step: Cell::new(step),
        taken: Box::new(taken),
        steps: Steps::new(this.clone()),
        places,
        widgets,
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
        let action = gtk::DropDown::from_strings(&ACTIONS.map(|(_, name)| find(name)));
        let chosen = (0..).zip(ACTIONS);
        let mut chosen = chosen.filter(|(_, (action, _))| *action == template.action);
        action.set_selected(chosen.next().map_or(0, |(index, _)| index));
        Self {
            name: gtk::Entry::builder()
                .text(&template.name)
                .hexpand(true)
                .activates_default(true)
                .build(),
            action,
            moving: gtk::Box::new(gtk::Orientation::Vertical, 8),
            title: heading(""),
            message: gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .css_classes(["error"])
                .visible(false)
                .build(),
            save: gtk::Button::with_label(tr!("Save")),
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
        content.append(&row(&names, tr!("_Name"), &widgets.name));
        let does = row(&names, tr!("_What it does"), &widgets.action);
        does.append(&self.places.widget);
        content.append(&does);

        let options = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let about = note(tr!(
            "Covers and the like go too, once all audio and video files of their folder do."
        ));
        let draft = self.draft.borrow();
        let label = tr!("Take the _other files of a folder along");
        let others = dialog::option(&widgets.moving, label, &about);
        others.set_active(draft.others);
        others.connect_toggled(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |check| editor.draft.borrow_mut().others = check.is_active()
        ));
        options.append(&widgets.moving);
        let about = note(tr!(
            "A FLAC file named .mp3 becomes .flac, and an .mp4 file with only sound becomes .m4a."
        ));
        let extensions = dialog::option(&options, tr!("Correct file _extensions"), &about);
        extensions.set_active(draft.extensions);
        extensions.connect_toggled(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |check| editor.draft.borrow_mut().extensions = check.is_active()
        ));
        content.append(&row(&names, "", &options));

        let title = heading(tr!("Folders and file"));
        self.steps
            .list
            .update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        content.append(&title);
        let steps = dialog::scrolled(&self.steps.list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .min_content_height(STEPS)
            .max_content_height(300)
            .has_frame(true)
            .vexpand(true)
            .build();
        content.append(&steps);

        content.append(&widgets.title);
        content.append(&self.parts.widget);
        content.append(&widgets.message);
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
        self.parts.connect_changed(glib::clone!(
            #[weak(rename_to = editor)]
            self,
            move |parts| {
                editor.with_step(|step| step.clone_from(parts));
                editor.steps.show(&editor);
                editor.check();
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
        self.parts.unselect();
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
        widgets.title.set_text(&steps::name(step, file));
        let parts = self.with_step(|parts| parts.clone());
        let empty = if file {
            tr!("(empty) A file needs a name. Add a tag or a text.")
        } else {
            tr!("(empty) Add a tag or a text, or this folder leaves the template when you save.")
        };
        self.parts.show(parts, empty);
        self.check();
    }

    /// Whether the template can be saved, and why not if that is not clear.
    fn check(&self) {
        let widgets = &self.widgets;
        let draft = self.draft.borrow();
        let taken = (self.taken)(&draft.name);
        let ready = !draft.name.trim().is_empty() && !taken && !draft.file.is_empty();
        widgets.save.set_sensitive(ready);
        self.say(if taken {
            tr!("There is another template with this name.")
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
