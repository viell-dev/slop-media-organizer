//! The window that changes a template: its tabs, the tags of the open one, and those in no tab.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

use gtk::{accessible::Property, prelude::*};
use media_organizer::{
    folder::{Column, Columns},
    tags::Field,
    tr,
};

use super::{Entry, Tab, TabTitle, Template};
use crate::ui::{
    dialog,
    icons::Icon,
    remove_rows,
    reorder::Reorder,
    search,
    settings::{heading, note},
};

const WIDTH: i32 = 860;
/// The height of the lists at first, and the least one.
const HEIGHTS: (i32, i32) = (330, 120);

/// What to do with the template once the user is done.
pub(in crate::ui::wizard) enum Done {
    /// Keep it under this name, in place of the one that was opened.
    Replace(String, Template),
    /// Keep it as another one.
    Add(String, Template),
    Delete,
}

/// The template to change.
pub(in crate::ui::wizard) struct Asked {
    pub(in crate::ui::wizard) name: String,
    pub(in crate::ui::wizard) template: Template,
    /// Whether it is one of the user's own, and not a copy of one that comes with the app.
    pub(in crate::ui::wizard) is_own: bool,
    /// The names of the others.
    pub(in crate::ui::wizard) others: Vec<String>,
}

struct Editor {
    draft: RefCell<Vec<Tab>>,
    /// The tab with the tags that are listed.
    open: Cell<usize>,
    /// Everything that can be in a tab, by its title.
    all: Vec<Known>,
    /// What the list at the right has.
    unused: RefCell<Vec<Entry>>,
    /// Whether the lists are being filled, when a selection is not the user's.
    filling: Cell<bool>,
    /// The name that the template had, if it is the user's own.
    before: Option<String>,
    others: Vec<String>,
    widgets: Widgets,
}

struct Known {
    entry: Entry,
    title: String,
    /// Whether the user has hidden the tag, so that no file shows it.
    hidden: bool,
}

struct Widgets {
    name: gtk::Entry,
    tabs: gtk::ListBox,
    add_tab: gtk::Button,
    remove_tab: gtk::Button,
    /// The name of the open tab.
    title: gtk::Entry,
    tags_title: gtk::Label,
    tags: gtk::ListBox,
    remove: gtk::Button,
    unused: gtk::ListBox,
    add: gtk::Button,
    message: gtk::Label,
    delete: gtk::Button,
    copy: gtk::Button,
    save: gtk::Button,
}

/// Change a template in a window over `parent`. `done` keeps the result, or says why it could not.
pub(in crate::ui::wizard) fn open(
    parent: &gtk::Window,
    columns: &Columns,
    asked: Asked,
    done: impl Fn(Done) -> Result<(), String> + 'static,
) {
    let title = if asked.is_own {
        tr!("Edit Template")
    } else {
        tr!("New Template")
    };
    let (window, content) = dialog::titled(parent, Icon::Wizard, title, WIDTH);
    let widgets = Widgets::new(&asked);
    let editor = Rc::new(Editor {
        draft: RefCell::new(asked.template.tabs),
        open: Cell::default(),
        all: known(columns),
        unused: RefCell::default(),
        filling: Cell::default(),
        before: asked.is_own.then_some(asked.name),
        others: asked.others,
        widgets,
    });
    editor.arrange(&window, &content);
    editor.connect();
    editor.show_tabs();
    editor.connect_done(&window, done);
    window.present();
    editor.widgets.name.grab_focus();
    // The window holds what it edits.
    let held = Cell::new(Some(editor));
    window.connect_destroy(move |_| drop(held.take()));
}

/// Everything that can be in a tab, in the order of the titles, with what is hidden at the end.
fn known(columns: &Columns) -> Vec<Known> {
    let custom = columns.custom();
    let tags = Field::ALL.into_iter().filter(|tag| tag.has_column());
    let tags = tags.chain(custom.iter().map(|tag| Field::Custom(tag.id)));
    let tags = tags.filter_map(|tag| {
        let field = columns.field(Column::Tag(tag))?;
        Some(Known {
            entry: Entry::Tag(tag),
            title: columns.title(field).into_owned(),
            hidden: custom.hidden(tag),
        })
    });
    let other = Known {
        entry: Entry::OtherCustom,
        // Translators: An entry in a list of tags: all of the user's own tags that no tab has.
        title: tr!("Other custom tags").to_owned(),
        hidden: false,
    };
    let mut all: Vec<_> = tags.chain([other]).collect();
    all.sort_by_cached_key(|known| (known.hidden, known.title.to_lowercase()));
    all
}

impl Widgets {
    fn new(asked: &Asked) -> Self {
        let button = |label: &str, tip: &str| {
            gtk::Button::builder()
                .label(label)
                .use_underline(true)
                .tooltip_text(tip)
                .build()
        };
        let list = |name: &str| {
            let list = gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::Browse)
                .activate_on_single_click(false)
                .css_classes(["column-list"])
                .build();
            list.update_property(&[Property::Label(name)]);
            list
        };
        let title = gtk::Entry::builder().hexpand(true).build();
        let delete = button(tr!("_Delete"), tr!("Delete this template"));
        delete.set_visible(asked.is_own);
        let copy = button(
            tr!("Save as _New"),
            tr!("Keep the former template too. This one needs another name"),
        );
        copy.set_visible(asked.is_own);
        Self {
            name: gtk::Entry::builder()
                .text(&asked.name)
                .activates_default(true)
                .width_chars(32)
                .build(),
            tabs: list(tr!("Tabs")),
            add_tab: button(tr!("Add _Tab"), tr!("Add a tab after the selected one")),
            remove_tab: button(
                // Translators: Remove a tab. The window also has the button “_Remove ›”.
                tr!("Remo_ve"),
                tr!("Remove the selected tab. Its tags are in no tab then"),
            ),
            title,
            tags_title: heading(""),
            tags: list(tr!("Tags in the tab")),
            remove: button(
                // Translators: Move a tag from the tab to the list beside it.
                tr!("_Remove ›"),
                tr!("Take the selected tag out of the tab"),
            ),
            unused: list(tr!("Tags in no tab")),
            add: button("", tr!("Put the selected tag into the tab")),
            message: gtk::Label::builder()
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .build(),
            delete,
            copy,
            save: button(tr!("_Save"), tr!("Keep the template and use it")),
        }
    }
}

/// A row with a title, and with a handle if it can be moved.
fn row(title: &str, hidden: bool, moves: bool) -> gtk::ListBoxRow {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    if moves {
        let handle = Icon::Handle.image();
        handle.add_css_class("drag-handle");
        content.append(&handle);
    }
    let label = gtk::Label::builder().label(title).xalign(0.0).build();
    if hidden {
        label.add_css_class("dim-label");
        content.set_tooltip_text(Some(tr!(
            // Translators: Tag Mapping is a page of the settings.
            "Hidden under Tag Mapping, so that the wizard leaves it out"
        )));
    } else {
        dialog::shorten(&label);
    }
    content.append(&label);
    gtk::ListBoxRow::builder().child(&content).build()
}

/// A field with its name before it.
fn labeled(name: &str, field: &gtk::Entry) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let label = gtk::Label::with_mnemonic(name);
    label.set_mnemonic_widget(Some(field));
    row.append(&label);
    row.append(field);
    row
}

fn label_of(row: &gtk::ListBoxRow) -> Option<gtk::Label> {
    row.child()?.last_child().and_downcast()
}

fn selected(list: &gtk::ListBox) -> Option<usize> {
    let row = list.selected_row()?;
    usize::try_from(row.index()).ok()
}

fn select(list: &gtk::ListBox, index: usize) {
    let row = i32::try_from(index).ok();
    let row = row.and_then(|index| list.row_at_index(index));
    list.select_row(row.as_ref());
}

impl Editor {
    fn arrange(self: &Rc<Self>, window: &gtk::Window, content: &gtk::Box) {
        let widgets = &self.widgets;
        content.append(&labeled(tr!("_Name"), &widgets.name));

        let filter = search::field(&widgets.unused, label_of, {
            let editor = Rc::downgrade(self);
            move |index| match *editor.upgrade()?.unused.borrow().get(index)? {
                Entry::Tag(Field::Custom(_)) | Entry::OtherCustom => None,
                Entry::Tag(tag) => Some(tag.english_name()),
            }
        });
        filter.set_placeholder_text(Some(tr!("Search tags")));
        let columns = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        let place = |title: &gtk::Label, field: Option<&gtk::Widget>, list, buttons: &[&_]| {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
            column.append(title);
            if let Some(field) = field {
                column.append(field);
            }
            let scrolled = dialog::scrolled(list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .has_frame(true)
                .vexpand(true)
                .min_content_height(HEIGHTS.1)
                .height_request(HEIGHTS.1)
                .build();
            column.append(&scrolled);
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            for button in buttons {
                row.append(*button);
            }
            column.append(&row);
            columns.append(&column);
            column
        };
        let buttons = [&widgets.add_tab, &widgets.remove_tab];
        place(&heading(tr!("Tabs")), None, &widgets.tabs, &buttons).set_width_request(225);
        let title = labeled(tr!("Ta_b name"), &widgets.title);
        let title = Some(title.upcast_ref());
        let buttons = [&widgets.remove];
        place(&widgets.tags_title, title, &widgets.tags, &buttons).set_hexpand(true);
        let filter = Some(filter.upcast_ref());
        let buttons = [&widgets.add];
        let title = heading(tr!("In no tab"));
        let unused = place(&title, filter, &widgets.unused, &buttons);
        unused.set_width_request(240);
        columns.set_vexpand(true);
        columns.set_height_request(HEIGHTS.1);
        content.append(&columns);
        content.append(&note(tr!(
            "A tag can be in one tab only. Drag tabs and tags, or press Alt+Up and Alt+Down, to \
             move them. If a file has a tag that is in no tab, an extra tab shows it."
        )));

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.append(&widgets.delete);
        buttons.append(&widgets.message);
        let cancel = gtk::Button::with_label(tr!("Cancel"));
        dialog::close_on_click(&cancel, window);
        buttons.append(&cancel);
        buttons.append(&widgets.copy);
        buttons.append(&widgets.save);
        content.append(&buttons);
        window.set_default_widget(Some(&widgets.save));
        dialog::set_height(window, HEIGHTS.0 + 280);
    }
}

impl Editor {
    fn connect(self: &Rc<Self>) {
        let widgets = &self.widgets;
        let on = |run: fn(&Self)| {
            let editor = Rc::downgrade(self);
            move || {
                if let Some(editor) = editor.upgrade().filter(|editor| !editor.filling.get()) {
                    run(&editor);
                }
            }
        };
        let click = |button: &gtk::Button, run| {
            let run = on(run);
            button.connect_clicked(move |_| run());
        };
        click(&widgets.add_tab, Self::add_tab);
        click(&widgets.remove_tab, Self::remove_tab);
        click(&widgets.remove, Self::remove);
        click(&widgets.add, Self::add);
        let add = on(Self::add);
        widgets.unused.connect_row_activated(move |list, row| {
            // One that is found with Enter is not selected.
            list.select_row(Some(row));
            add();
        });
        let update = on(Self::update);
        widgets.name.connect_changed(move |_| update());
        let rename = on(Self::rename_tab);
        widgets.title.connect_changed(move |_| rename());
        for list in [&widgets.tags, &widgets.unused] {
            let update = on(Self::update);
            list.connect_row_selected(move |_, _| update());
        }
        let open = on(Self::open_tab);
        widgets.tabs.connect_row_selected(move |_, row| {
            if row.is_some() {
                open();
            }
        });

        let editor = Rc::downgrade(self);
        let moving = Reorder::new(&widgets.tabs, move |from, to| {
            if let Some(editor) = editor.upgrade() {
                let mut draft = editor.draft.borrow_mut();
                let tab = draft.remove(from);
                draft.insert(to, tab);
                editor.open.set(to);
            }
        });
        widgets.tabs.add_controller(moving.keys());
        let editor = Rc::downgrade(self);
        let ordering = Reorder::new(&widgets.tags, move |from, to| {
            if let Some(editor) = editor.upgrade() {
                let entries = &mut editor.draft.borrow_mut()[editor.open.get()].entries;
                let entry = entries.remove(from);
                entries.insert(to, entry);
            }
        });
        widgets.tags.add_controller(ordering.keys());
    }

    fn connect_done(
        self: &Rc<Self>,
        window: &gtk::Window,
        done: impl Fn(Done) -> Result<(), String> + 'static,
    ) {
        let done = Rc::new(done);
        let finish = |what: fn(&Self) -> Done| {
            let (editor, done) = (Rc::downgrade(self), Rc::clone(&done));
            let window = window.downgrade();
            move || {
                let (Some(editor), Some(window)) = (editor.upgrade(), window.upgrade()) else {
                    return;
                };
                match done(what(&editor)) {
                    Ok(()) => window.close(),
                    Err(error) => editor.say(&error),
                }
            }
        };
        let save = finish(|editor| {
            let (name, template) = editor.result();
            if editor.before.is_some() {
                Done::Replace(name, template)
            } else {
                Done::Add(name, template)
            }
        });
        self.widgets.save.connect_clicked(move |_| save());
        let copy = finish(|editor| {
            let (name, template) = editor.result();
            Done::Add(name, template)
        });
        self.widgets.copy.connect_clicked(move |_| copy());
        let delete = Rc::new(finish(|_| Done::Delete));
        let (window, name) = (window.downgrade(), self.before.clone());
        self.widgets.delete.connect_clicked(move |_| {
            if let (Some(window), Some(name)) = (window.upgrade(), &name) {
                let delete = Rc::clone(&delete);
                dialog::ask_to_delete(&window, tr!("Delete Template"), name, move || delete());
            }
        });
    }

    /// The template as it is now, with its name.
    fn result(&self) -> (String, Template) {
        let tabs = self.draft.borrow().clone();
        (self.name(), Template { tabs })
    }

    fn name(&self) -> String {
        self.widgets.name.text().trim().to_owned()
    }

    fn known(&self, entry: Entry) -> Option<&Known> {
        self.all.iter().find(|known| known.entry == entry)
    }

    /// Fill a list, and have the row at an index selected.
    fn fill(&self, list: &gtk::ListBox, rows: impl Iterator<Item = gtk::ListBoxRow>, at: usize) {
        let focused = list.focus_child().is_some();
        self.filling.set(true);
        remove_rows(list);
        for row in rows {
            list.append(&row);
        }
        select(list, at);
        self.filling.set(false);
        if let Some(row) = list.selected_row().filter(|_| focused) {
            row.grab_focus();
        }
    }

    fn show_tabs(&self) {
        let draft = self.draft.borrow();
        let rows = draft.iter().map(|tab| row(tab.title.shown(), false, true));
        self.fill(&self.widgets.tabs, rows, self.open.get());
        drop(draft);
        self.show_tab(0);
        self.show_unused(0);
    }

    /// Show the open tab, with the tag at an index selected.
    fn show_tab(&self, at: usize) {
        let draft = self.draft.borrow();
        let tab = draft.get(self.open.get());
        self.filling.set(true);
        self.widgets
            .title
            .set_text(tab.map_or("", |tab| tab.title.shown()));
        let entries = tab.map_or(&[][..], |tab| &tab.entries);
        let rows = entries.iter().map(|entry| match self.known(*entry) {
            Some(known) => row(&known.title, known.hidden, true),
            // The template keeps it until the user takes it out.
            None => row(tr!("(deleted custom tag)"), true, true),
        });
        self.fill(&self.widgets.tags, rows, at);
        drop(draft);
        self.update();
    }

    /// List what is in no tab, with the row at an index selected.
    fn show_unused(&self, at: usize) {
        let draft = self.draft.borrow();
        let used: HashSet<_> = draft.iter().flat_map(|tab| &tab.entries).collect();
        let unused = self.all.iter().filter(|known| !used.contains(&known.entry));
        let unused: Vec<_> = unused.collect();
        let rows = unused
            .iter()
            .map(|known| row(&known.title, known.hidden, false));
        let at = at.min(unused.len().saturating_sub(1));
        self.unused
            .replace(unused.iter().map(|known| known.entry).collect());
        self.fill(&self.widgets.unused, rows, at);
        search::select_found(&self.widgets.unused);
        drop(draft);
        self.update();
    }

    /// Say why the template cannot be saved, and allow what can be done now.
    fn update(&self) {
        let widgets = &self.widgets;
        let draft = self.draft.borrow();
        let title = draft.get(self.open.get()).map(|tab| tab.title.shown());
        let tab = title.filter(|title| !title.is_empty());
        widgets.tags_title.set_text(&match (title, tab) {
            (_, Some(tab)) => tr!("Tags in {tab}", tab),
            (Some(_), None) => tr!("Tags in the tab").to_owned(),
            (None, None) => tr!("Tags").to_owned(),
        });
        widgets.add.set_label(&match tab {
            Some(tab) => tr!("‹ Add to {tab}", tab),
            None => tr!("‹ Add to the tab").to_owned(),
        });
        widgets.title.set_sensitive(title.is_some());
        widgets.remove_tab.set_sensitive(title.is_some());
        widgets
            .remove
            .set_sensitive(selected(&widgets.tags).is_some());
        widgets
            .add
            .set_sensitive(title.is_some() && selected(&widgets.unused).is_some());

        let name = self.name();
        let is = |other: &String| other.to_lowercase() == name.to_lowercase();
        let reason = if name.is_empty() {
            tr!("Enter a name for the template")
        } else if self.others.iter().any(is) {
            tr!("Another template has this name")
        } else if draft.iter().any(|tab| tab.title.shown().is_empty()) {
            tr!("Give each tab a name")
        } else if draft.iter().all(|tab| tab.entries.is_empty()) {
            tr!("Put a tag into a tab")
        } else {
            ""
        };
        widgets.message.remove_css_class("error");
        widgets.message.set_text(reason);
        widgets.save.set_sensitive(reason.is_empty());
        let is_other = !self.before.as_ref().is_some_and(is);
        widgets.copy.set_sensitive(reason.is_empty() && is_other);
    }

    fn say(&self, error: &str) {
        self.widgets.message.add_css_class("error");
        self.widgets.message.set_text(error);
    }

    fn open_tab(&self) {
        if let Some(open) = selected(&self.widgets.tabs) {
            self.open.set(open);
            self.show_tab(0);
        }
    }

    fn add_tab(&self) {
        let new = Tab {
            // Translators: The name of a new tab until the user gives it another one.
            title: TabTitle::Own(tr!("New Tab").to_owned()),
            entries: Vec::new(),
        };
        let mut draft = self.draft.borrow_mut();
        let at = (self.open.get() + 1).min(draft.len());
        draft.insert(at, new);
        drop(draft);
        self.open.set(at);
        self.show_tabs();
        self.widgets.title.grab_focus();
    }

    fn remove_tab(&self) {
        let mut draft = self.draft.borrow_mut();
        let open = self.open.get();
        if open >= draft.len() {
            return;
        }
        draft.remove(open);
        self.open.set(open.min(draft.len().saturating_sub(1)));
        drop(draft);
        self.show_tabs();
    }

    fn rename_tab(&self) {
        let title = self.widgets.title.text();
        if let Some(tab) = self.draft.borrow_mut().get_mut(self.open.get()) {
            tab.title = TabTitle::Own(title.trim().to_owned());
        }
        let row = self.widgets.tabs.selected_row();
        if let Some(label) = row.as_ref().and_then(label_of) {
            label.set_text(title.trim());
        }
        self.update();
    }

    /// Take the selected tag out of the open tab.
    fn remove(&self) {
        let Some(at) = selected(&self.widgets.tags) else {
            return;
        };
        let (entry, left) = {
            let entries = &mut self.draft.borrow_mut()[self.open.get()].entries;
            (entries.remove(at), entries.len())
        };
        self.show_tab(at.min(left.saturating_sub(1)));
        self.show_unused(0);
        let place = self
            .unused
            .borrow()
            .iter()
            .position(|other| *other == entry);
        select(&self.widgets.unused, place.unwrap_or_default());
    }

    /// Put the selected tag into the open tab, below the one that is selected there, and go on to the
    /// next one that the search has found.
    fn add(&self) {
        let Some(from) = selected(&self.widgets.unused) else {
            return;
        };
        let open = self.open.get();
        // There may be no tab.
        if open >= self.draft.borrow().len() {
            return;
        }
        let entry = self.unused.borrow()[from];
        let found =
            search::found(&self.widgets.unused).filter_map(|row| row.index().try_into().ok());
        let found: Vec<usize> = found.filter(|index| *index != from).collect();
        let next = found.iter().find(|index| **index > from).or(found.last());
        // The one that is gone was before those that come after it.
        let next = next.map_or(0, |index| index - usize::from(*index > from));
        let at = selected(&self.widgets.tags).map_or(0, |at| at + 1);
        self.draft.borrow_mut()[open].entries.insert(at, entry);
        self.show_tab(at);
        self.show_unused(next);
    }
}
