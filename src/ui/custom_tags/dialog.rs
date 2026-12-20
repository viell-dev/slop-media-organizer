//! The dialog that defines a custom tag, or says which native fields store any tag.
//!
//! It shows one format at a time: the fields of the tag in the order they are tried, with what a
//! sample file has in each, and the other fields of that file.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::BTreeMap,
    path::PathBuf,
    rc::{Rc, Weak},
};

use gtk::{
    AccessibleAnnouncementPriority, AccessibleInvalidState, AccessibleState,
    accessible::{Relation, State},
    gdk, gio, glib, pango,
    prelude::*,
};
use slop_media_organizer::{
    folder::SEPARATOR,
    library::Error,
    tags::{self, Custom, CustomTag, Field, Location, NativeKey, Part, Use},
};

use super::{
    super::{close_on_escape, library::printable, reorder::Reorder},
    CustomTags, Refused,
    sample::{Found, Other, Sample},
};

/// How high the lists of fields are at least.
const LIST_HEIGHT: i32 = 124;

/// What a key of a format looks like, shown while the entry for one is empty.
const fn example(location: Location) -> &'static str {
    match location {
        Location::Id3 => "For example TXXX:Description or TRSO",
        Location::Vorbis => "For example FIELDNAME",
        Location::Ape => "For example Item Key",
        Location::Mp4 => "For example ----:com.apple.iTunes:Name",
        Location::Riff => "Four letters or digits, for example IKEY",
    }
}

/// What the row of a key shows about the sample, and the use of the key.
#[derive(Clone)]
struct Row {
    value: gtk::Label,
    shown: gtk::Label,
    usage: gtk::DropDown,
}

/// The definition being changed, and the widgets that show it.
struct Form {
    tags: Rc<CustomTags>,
    field: Field,
    before: Custom,
    custom: RefCell<Custom>,
    location: Cell<Location>,
    /// The formats in which the keys of a new tag no longer follow its name.
    written: Cell<[bool; 5]>,
    /// The file shown for each format that was looked at, if there is one.
    samples: RefCell<BTreeMap<Location, Option<Rc<Sample>>>>,
    rows: RefCell<Vec<Row>>,
    widgets: Widgets,
    /// For the handlers of the rows.
    this: OnceCell<Weak<Self>>,
}

struct Widgets {
    name: gtk::Entry,
    formats: gtk::DropDown,
    built_in: gtk::CheckButton,
    list: gtk::ListBox,
    /// The buttons that move and remove the selected field.
    buttons: gtk::Box,
    remove: gtk::Button,
    key: gtk::Entry,
    add: gtk::Button,
    message: gtk::Label,
    /// How the fields are read and written.
    rule: gtk::Label,
    /// The name of the sample.
    sample: gtk::Label,
    choose: gtk::Button,
    others: gtk::ListBox,
    /// The keys in both lists are as wide as each other.
    keys: gtk::SizeGroup,
    /// As are the uses of the fields.
    uses: gtk::SizeGroup,
    cancel: gtk::Button,
    save: gtk::Button,
}

/// Change how `custom` defines `field` in a window over `parent`. A custom tag that is not among
/// them is a new one.
///
/// **Save** hands the changed definitions to `save`. Definitions that are invalid or that it
/// refuses stay open with the reason.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    tags: &Rc<CustomTags>,
    custom: &Custom,
    field: Field,
    save: impl Fn(&Custom) -> Result<(), Refused> + 'static,
) {
    let mut edited = custom.clone();
    let title = match field {
        Field::Custom(id) if custom.get(id).is_none() => {
            edited.insert(CustomTag::named(id, ""));
            "Add Custom Tag"
        }
        Field::Custom(_) => "Edit Custom Tag",
        _ => "Edit Tag",
    };
    let form = Rc::new(Form {
        tags: Rc::clone(tags),
        field,
        before: custom.clone(),
        custom: RefCell::new(edited),
        location: Cell::new(Location::ALL[0]),
        written: Cell::default(),
        samples: RefCell::default(),
        rows: RefCell::default(),
        widgets: Widgets::new(),
        this: OnceCell::new(),
    });
    let dialog = gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(620)
        .child(&form.layout())
        .build();
    let widgets = &form.widgets;
    dialog.set_default_widget(Some(&widgets.save));
    form.connect();
    widgets.cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| dialog.close()
    ));
    let weak = Rc::downgrade(&form);
    widgets.save.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            if weak.upgrade().is_some_and(|form| form.save(&save)) {
                dialog.close();
            }
        }
    ));
    close_on_escape(&dialog);
    form.start();
    // The handlers of the widgets do not keep the form, which they are a part of.
    dialog.connect_destroy(move |_| {
        let _ = &form;
    });
    dialog.present();
}

impl Widgets {
    fn new() -> Self {
        let button = gtk::Button::with_mnemonic;
        let text = || {
            gtk::Label::builder()
                .wrap(true)
                .max_width_chars(60)
                .xalign(0.0)
                .build()
        };
        let message = text();
        message.set_visible(false);
        message.add_css_class("error");
        let rule = text();
        rule.add_css_class("dim-label");
        let remove = button("_Remove");
        remove.set_tooltip_text(Some("Take the selected field out of the list (Delete)"));
        let add = button("A_dd");
        add.set_tooltip_text(Some("Add this field after the others (Enter)"));
        let choose = button("Choose _File…");
        choose.set_tooltip_text(Some("Show the fields of another file"));
        Self {
            name: gtk::Entry::builder()
                .hexpand(true)
                .activates_default(true)
                .placeholder_text("The column title")
                .build(),
            formats: gtk::DropDown::from_strings(&Location::ALL.map(Location::title)),
            built_in: gtk::CheckButton::with_mnemonic("Use the _built-in fields"),
            list: gtk::ListBox::new(),
            buttons: gtk::Box::new(gtk::Orientation::Horizontal, 6),
            remove,
            key: gtk::Entry::builder().hexpand(true).build(),
            add,
            message,
            rule,
            sample: gtk::Label::builder()
                .hexpand(true)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::Middle)
                .build(),
            choose,
            others: gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .build(),
            keys: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            uses: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            cancel: button("_Cancel"),
            save: button("_Save"),
        }
    }
}

/// A heading above one of the lists.
fn heading(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .css_classes(["heading"])
        .accessible_role(gtk::AccessibleRole::Heading)
        .margin_top(6)
        .xalign(0.0)
        .build()
}

fn scrolled(list: &gtk::ListBox) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .height_request(LIST_HEIGHT)
        .vexpand(true)
        .has_frame(true)
        .child(list)
        .build()
}

impl Form {
    /// Whether the dialog can rename the tag.
    const fn is_custom(&self) -> bool {
        matches!(self.field, Field::Custom(_))
    }

    /// Lay out the name and the format, the fields with what changes them, the sample, and the
    /// buttons.
    fn layout(&self) -> gtk::Box {
        let widgets = &self.widgets;
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .margin_top(12)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        content.append(&self.choices());

        let title = heading("Fields, in the order they are tried");
        content.append(&title);
        let list = &widgets.list;
        list.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        let empty = gtk::Label::builder()
            .label("No field. Only the library keeps the values of this tag for such files.")
            .wrap(true)
            .margin_top(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        list.set_placeholder(Some(&empty));
        if !self.is_custom() {
            content.append(&widgets.built_in);
        }
        content.append(&scrolled(list));
        let add = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let label = gtk::Label::with_mnemonic("Ne_w field");
        label.set_mnemonic_widget(Some(&widgets.key));
        add.append(&label);
        let described = Relation::LabelledBy(&[label.upcast_ref()]);
        widgets.key.update_relation(&[described]);
        add.append(&widgets.key);
        add.append(&widgets.add);
        content.append(&widgets.buttons);
        content.append(&add);
        content.append(&widgets.message);
        content.append(&widgets.rule);

        let title = heading("Other fields of the sample file");
        content.append(&title);
        let others = &widgets.others;
        others.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        content.append(&scrolled(others));

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        buttons.set_margin_top(6);
        buttons.append(&widgets.cancel);
        buttons.append(&widgets.save);
        content.append(&buttons);
        content
    }

    /// The labelled name, format and sample.
    fn choices(&self) -> gtk::Grid {
        let grid = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let row = |row, text: &str, widget: &gtk::Widget| {
            let label = gtk::Label::with_mnemonic(text);
            label.set_xalign(0.0);
            label.set_mnemonic_widget(Some(widget));
            grid.attach(&label, 0, row, 1, 1);
            grid.attach(widget, 1, row, 1, 1);
            label
        };
        let name = &self.widgets.name;
        let custom = self.custom.borrow();
        if self.is_custom() {
            name.set_text(custom.name(self.field));
            let label = row(0, "_Name", name.upcast_ref());
            name.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        } else {
            let name = gtk::Label::builder()
                .label(custom.name(self.field))
                .xalign(0.0)
                .build();
            row(0, "Name", name.upcast_ref());
        }
        let formats = &self.widgets.formats;
        let label = row(1, "F_ormat", formats.upcast_ref());
        formats.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        let sample = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        sample.append(&self.widgets.sample);
        sample.append(&self.widgets.choose);
        row(2, "Sample file", sample.upcast_ref());
        grid
    }

    /// Have the widgets change the definition.
    fn connect(self: &Rc<Self>) {
        self.this
            .set(Rc::downgrade(self))
            .expect("it is connected once");
        let widgets = &self.widgets;
        let weak = Rc::downgrade(self);
        let reorder = Reorder::within(&widgets.list, move |from, to| {
            let form = weak.upgrade();
            form.map_or(from, |form| form.move_key(from, to))
        });
        widgets.list.add_controller(reorder.keys());
        reorder.add_buttons(
            &widgets.buttons,
            "Try the selected field earlier (Alt+Up)",
            "Try the selected field later (Alt+Down)",
        );
        widgets.buttons.append(&widgets.remove);
        let keys = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, _| {
            if matches!(key, gdk::Key::Delete | gdk::Key::KP_Delete)
                && let Some(form) = weak.upgrade()
            {
                form.remove_selected();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        widgets.list.add_controller(keys);
        let weak = Rc::downgrade(self);
        let act = move |action: fn(&Self)| {
            if let Some(form) = weak.upgrade() {
                action(&form);
            }
        };
        let acts = |action: fn(&Self)| {
            let act = act.clone();
            move || act(action)
        };
        let remove = acts(Self::remove_selected);
        widgets.remove.connect_clicked(move |_| remove());
        let [add, enter] = [(); 2].map(|()| {
            acts(|form| {
                form.add_typed();
            })
        });
        widgets.add.connect_clicked(move |_| add());
        widgets.key.connect_activate(move |_| enter());
        let typed = acts(Self::clear_message);
        widgets.key.connect_changed(move |_| typed());
        let renamed = acts(Self::rename);
        widgets.name.connect_changed(move |_| renamed());
        let toggled = acts(Self::toggle_built_in);
        widgets.built_in.connect_toggled(move |_| toggled());
        let chosen = acts(Self::follow_format);
        widgets.formats.connect_selected_notify(move |_| chosen());
        let weak = Rc::downgrade(self);
        widgets.choose.connect_clicked(move |_| {
            if let Some(form) = weak.upgrade() {
                glib::spawn_future_local(async move { form.choose_file().await });
            }
        });
    }

    /// Show the fields in the format of a selected file, or else of one that has the tag.
    fn start(&self) {
        let sample = self.find_sample(None);
        let location = sample.as_ref().and_then(Sample::location);
        if let Some(location) = location {
            let sample = sample.map(Rc::new);
            self.samples.borrow_mut().insert(location, sample);
        }
        self.choose_format(location.unwrap_or(Location::ALL[0]));
    }

    /// Show the fields of a format.
    fn choose_format(&self, location: Location) {
        let index = Location::ALL.iter().position(|other| *other == location);
        let index = index.expect("every format is in the list");
        let formats = &self.widgets.formats;
        formats.set_selected(u32::try_from(index).expect("there are few formats"));
        self.follow_format();
    }

    fn follow_format(&self) {
        let selected = self.widgets.formats.selected() as usize;
        if let Some(location) = Location::ALL.get(selected) {
            self.location.set(*location);
        }
        self.widgets.key.set_text("");
        let placeholder = example(self.location.get());
        self.widgets.key.set_placeholder_text(Some(placeholder));
        self.clear_message();
        self.fill(Some(0));
    }

    /// Give the tag the name as typed. The keys of a new one follow it until they are changed.
    fn rename(&self) {
        let Field::Custom(id) = self.field else {
            return;
        };
        let name = self.widgets.name.text();
        {
            let mut custom = self.custom.borrow_mut();
            let mut tag = custom.get(id).expect("it was added").clone();
            if self.before.get(id).is_none() {
                let usual = CustomTag::named(id, &name);
                let written = self.written.get().into_iter();
                for ((keys, usual), written) in tag.keys.iter_mut().zip(usual.keys).zip(written) {
                    if !written {
                        *keys = usual;
                    }
                }
            }
            name.trim().clone_into(&mut tag.name);
            custom.insert(tag);
        }
        self.clear_message();
        self.fill(Some(0));
    }

    fn toggle_built_in(&self) {
        let location = self.location.get();
        let built_in = self.widgets.built_in.is_active();
        if built_in == self.custom.borrow().chosen(self.field, location).is_none() {
            // It shows what is so already.
            return;
        }
        let keys = (!built_in).then(|| self.keys());
        self.set_keys(keys, Some(0));
    }

    /// The keys of the tag in the format, chosen or built in.
    fn keys(&self) -> Vec<NativeKey> {
        let custom = self.custom.borrow();
        custom.to_vec(self.field, self.location.get())
    }

    /// Store the tag under other keys in the format and list them with the row at `select`
    /// selected.
    fn set_keys(&self, keys: Option<Vec<NativeKey>>, select: Option<usize>) {
        self.choose(keys);
        self.fill(select);
    }

    fn choose(&self, keys: Option<Vec<NativeKey>>) {
        let location = self.location.get();
        let mut written = self.written.get();
        written[location as usize] = true;
        self.written.set(written);
        self.custom.borrow_mut().choose(self.field, location, keys);
        self.clear_message();
    }

    /// Follow a row of the list that is moved, and return where it goes. The keys that are only
    /// read stay behind the others.
    fn move_key(&self, from: usize, to: usize) -> usize {
        let mut keys = self.keys();
        let written = keys.iter().filter(|key| key.usage != Use::Read).count();
        let to = if from < written {
            to.min(written - 1)
        } else {
            to.max(written)
        };
        if from == to {
            return to;
        }
        let key = keys.remove(from);
        keys.insert(to, key);
        self.choose(Some(keys));
        {
            let mut rows = self.rows.borrow_mut();
            let row = rows.remove(from);
            rows.insert(to, row);
        }
        self.update();
        to
    }

    /// Give a key the use that its row shows.
    fn use_key(&self, name: &str, usage: Use) {
        let mut keys = self.keys();
        let key = keys.iter_mut().find(|key| key.name == name);
        let key = key.expect("every row has a key");
        if key.usage == usage {
            return;
        }
        key.usage = usage;
        self.choose(Some(keys));
        // The key can have another place now.
        let place = self.keys().iter().position(|key| key.name == name);
        self.fill(place);
        if let Some(row) = place.and_then(|place| self.rows.borrow().get(place).cloned()) {
            row.usage.grab_focus();
        }
    }

    fn remove_selected(&self) {
        let Some(row) = self.widgets.list.selected_row() else {
            return;
        };
        let location = self.location.get();
        if tags::combined(self.field, location).is_some() {
            return;
        }
        let index = usize::try_from(row.index()).expect("the row is in the list");
        let mut keys = self.keys();
        keys.remove(index);
        let next = index.min(keys.len().saturating_sub(1));
        self.set_keys(Some(keys), Some(next));
        if let Some(row) = self.widgets.list.selected_row() {
            row.grab_focus();
        }
    }

    /// Add the key in the entry. Return whether the entry is empty by then.
    fn add_typed(&self) -> bool {
        let entry = &self.widgets.key;
        if entry.text().trim().is_empty() {
            return true;
        }
        let added = self.add(&entry.text());
        if added {
            entry.set_text("");
        }
        added
    }

    /// Add a key after those that an edit writes, or say why that cannot be.
    fn add(&self, key: &str) -> bool {
        let mut custom = self.custom.borrow().clone();
        match custom.add_key(self.field, self.location.get(), key) {
            Ok(()) => {
                let before = self.keys();
                let keys = custom.to_vec(self.field, self.location.get());
                let added = keys.iter().position(|key| !before.contains(key));
                self.set_keys(Some(keys), added);
                true
            }
            Err(reason) => {
                self.show_message(&reason, Some(&self.widgets.key));
                false
            }
        }
    }

    /// List the fields, replacing any rows, and select one.
    fn fill(&self, select: Option<usize>) {
        let list = &self.widgets.list;
        list.remove_all();
        let rows = self.keys().into_iter().map(|key| {
            let (content, value) = self.row(&key.name);
            let shown = gtk::Label::new(Some("Shown"));
            content.append(&shown);
            let usage = self.usage(key);
            content.append(&usage);
            list.append(&content);
            Row {
                value,
                shown,
                usage,
            }
        });
        let rows = rows.collect();
        self.rows.replace(rows);
        let select = select.and_then(|index| i32::try_from(index).ok());
        let select = select.and_then(|index| list.row_at_index(index));
        list.select_row(select.as_ref());
        self.update();
    }

    /// The choice of what the app does with a key.
    fn usage(&self, NativeKey { name, usage }: NativeKey) -> gtk::DropDown {
        let choice = gtk::DropDown::from_strings(&Use::ALL.map(Use::title));
        choice.set_valign(gtk::Align::Center);
        self.widgets.uses.add_widget(&choice);
        let label = format!("Use of {}", printable(&name));
        choice.update_property(&[gtk::accessible::Property::Label(&label)]);
        choice.set_selected(
            Use::ALL
                .iter()
                .position(|other| *other == usage)
                .map_or(gtk::INVALID_LIST_POSITION, |index| {
                    u32::try_from(index).expect("there are few uses")
                }),
        );
        let form = self.this.get().cloned().unwrap_or_default();
        choice.connect_selected_notify(move |choice| {
            let usage = Use::ALL.get(choice.selected() as usize).copied();
            if let Some((form, usage)) = form.upgrade().zip(usage) {
                form.use_key(&name, usage);
            }
        });
        choice
    }

    /// A row with a key and room for what a file has there.
    fn row(&self, key: &str) -> (gtk::Box, gtk::Label) {
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let label = gtk::Label::builder()
            .label(printable(key))
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::Middle)
            .width_chars(16)
            .max_width_chars(36)
            .single_line_mode(true)
            .build();
        self.widgets.keys.add_widget(&label);
        let value = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .single_line_mode(true)
            .build();
        content.append(&label);
        content.append(&value);
        (content, value)
    }

    /// Show what the fields of the format are to a file that has them, with the rows as they are.
    fn update(&self) {
        let location = self.location.get();
        let sample = self.sample();
        let widgets = &self.widgets;
        let custom = self.custom.borrow();
        let found = sample
            .as_ref()
            .map(|sample| sample.found(self.field, &custom));
        for (index, row) in self.rows.borrow().iter().enumerate() {
            let found = found.as_ref().and_then(|found| found.get(index));
            row.show(found);
        }
        let disagrees = sample
            .as_ref()
            .is_some_and(|sample| sample.disagrees(self.field, &custom));
        widgets
            .rule
            .set_text(&rule(self.field, location, &custom, disagrees));
        let name = sample.as_ref().map_or_else(
            || "No file of this format in the library".to_owned(),
            |sample| printable(&sample.name()),
        );
        widgets.sample.set_text(&name);
        let others = sample.map(|sample| sample.others(self.field, &custom));
        let built_in = custom.chosen(self.field, location).is_none();
        drop(custom);
        self.list_others(&others.unwrap_or_default());
        let free = tags::combined(self.field, location).is_none();
        for row in &*self.rows.borrow() {
            row.usage.set_sensitive(free);
        }
        for widget in [
            widgets.buttons.upcast_ref::<gtk::Widget>(),
            widgets.built_in.upcast_ref(),
            widgets.key.upcast_ref(),
            widgets.add.upcast_ref(),
        ] {
            widget.set_sensitive(free);
        }
        widgets.built_in.set_active(built_in);
    }

    /// List what the sample has in other fields, with a button for each that can be added.
    fn list_others(&self, others: &[Other]) {
        let list = &self.widgets.others;
        list.remove_all();
        let location = self.location.get();
        for other in others {
            let (content, value) = self.row(&other.key);
            value.set_text(&text(&other.values));
            let custom = self.custom.borrow();
            match (
                other.owner,
                custom.check_key(self.field, location, &other.key),
            ) {
                (Some(owner), _) => {
                    let owner = gtk::Label::builder()
                        .label(custom.name(owner))
                        .css_classes(["dim-label"])
                        .build();
                    content.append(&owner);
                }
                (None, Err(reason)) => content.set_tooltip_text(Some(&reason)),
                (None, Ok(key)) => {
                    let add = gtk::Button::builder()
                        .label("Add")
                        .css_classes(["flat"])
                        .tooltip_text(format!("Add {} to the fields above", printable(&key)))
                        .build();
                    content.append(&add);
                    self.connect_add(&add, key);
                }
            }
            let row = gtk::ListBoxRow::builder()
                .activatable(false)
                .child(&content)
                .build();
            list.append(&row);
        }
    }

    fn connect_add(&self, button: &gtk::Button, key: String) {
        // The entry is what the form is reached by, as that lives as long.
        let entry = self.widgets.key.downgrade();
        button.connect_clicked(move |_| {
            if let Some(entry) = entry.upgrade() {
                entry.set_text(&key);
                entry.emit_activate();
            }
        });
    }

    /// The file that shows what the fields of the format are.
    fn sample(&self) -> Option<Rc<Sample>> {
        let location = self.location.get();
        let known = self.samples.borrow().get(&location).cloned();
        known.unwrap_or_else(|| {
            let sample = self.find_sample(Some(location)).map(Rc::new);
            let mut samples = self.samples.borrow_mut();
            samples.insert(location, sample.clone());
            sample
        })
    }

    fn find_sample(&self, location: Option<Location>) -> Option<Sample> {
        let custom = self.custom.borrow();
        self.tags.sample(location, &|tag, items| {
            !tags::field_values(tag, items, self.field, &custom).is_empty()
        })
    }

    async fn choose_file(&self) {
        let current = self
            .sample()
            .map(|sample| gio::File::for_path(&sample.path));
        let dialog = gtk::FileDialog::builder()
            .title("Choose a Sample File")
            .modal(true)
            .build();
        dialog.set_initial_file(current.as_ref());
        let window = self.widgets.name.root().or(self.widgets.list.root());
        let window = window.and_downcast::<gtk::Window>();
        if let Ok(file) = dialog.open_future(window.as_ref()).await
            && let Some(path) = file.path()
        {
            self.show_file(path).await;
        }
    }

    /// Show the fields of a file, in its format.
    async fn show_file(&self, path: PathBuf) {
        let read = gio::spawn_blocking(move || Sample::read(&path)).await;
        match read.expect("reading a file does not panic") {
            Ok(sample) => match sample.location() {
                Some(location) => {
                    let sample = Some(Rc::new(sample));
                    self.samples.borrow_mut().insert(location, sample);
                    self.choose_format(location);
                }
                None => self.show_message(
                    "The fields of the text chunks in this AIFF file are always the same.",
                    None,
                ),
            },
            Err(error) => {
                let text = format!("Could not read the file: {}", error.reason());
                self.show_message(&text, None);
            }
        }
    }

    /// Keep the definitions with `keep`. Return whether the dialog is done.
    fn save(&self, keep: impl Fn(&Custom) -> Result<(), Refused>) -> bool {
        // A key that was typed is meant to be in the list.
        if !self.add_typed() {
            return false;
        }
        let checked = self.custom.borrow().checked(&self.before);
        let checked = checked.map_err(|error| Refused::Library(Error::InvalidTag(error)));
        match checked.and_then(|custom| keep(&custom)) {
            Ok(()) => return true,
            Err(Refused::Library(Error::InvalidTag(invalid))) => match invalid.part {
                Part::Name => self.show_message(&invalid.reason, Some(&self.widgets.name)),
                Part::Keys(location) => self.show_invalid(location, &invalid.reason),
            },
            Err(error) => self.show_message(&error.to_string(), None),
        }
        false
    }

    /// Show what is wrong with the keys of a format, with the key it is about selected.
    fn show_invalid(&self, location: Location, reason: &str) {
        self.choose_format(location);
        let wrong = {
            let custom = self.custom.borrow();
            let wrong =
                |key: &NativeKey| custom.check_key(self.field, location, &key.name).is_err();
            self.keys().iter().position(wrong)
        };
        self.show_message(reason, wrong.is_none().then_some(&self.widgets.key));
        let list = &self.widgets.list;
        let row = wrong.and_then(|index| list.row_at_index(i32::try_from(index).ok()?));
        if let Some(row) = row {
            list.select_row(Some(&row));
            row.grab_focus();
        }
    }

    /// Show why something cannot be, and go to the entry to correct.
    fn show_message(&self, text: &str, wrong: Option<&gtk::Entry>) {
        self.clear_message();
        let message = &self.widgets.message;
        message.set_text(text);
        message.set_visible(true);
        message.announce(text, AccessibleAnnouncementPriority::Medium);
        if let Some(entry) = wrong {
            entry.add_css_class("error");
            entry.update_state(&[State::Invalid(AccessibleInvalidState::True)]);
            // `Relation::ErrorMessage` passes a list, which GTK before 4.16 rejects.
            entry.update_relation(&[Relation::DescribedBy(&[message.upcast_ref()])]);
            entry.grab_focus();
        }
    }

    /// Hide the reason, as something has changed, and unmark the entry it was about.
    fn clear_message(&self) {
        for entry in [&self.widgets.name, &self.widgets.key] {
            if entry.has_css_class("error") {
                entry.remove_css_class("error");
                entry.reset_state(AccessibleState::Invalid);
                entry.reset_relation(gtk::AccessibleRelation::DescribedBy);
            }
        }
        self.widgets.message.set_visible(false);
    }
}

impl Row {
    /// Show what the sample has in the field, if there is a sample.
    fn show(&self, found: Option<&Found>) {
        let values = found.map(|found| text(&found.values));
        let empty = values.as_ref().is_some_and(String::is_empty);
        let value = match values {
            Some(_) if empty => "Not in the file".to_owned(),
            values => values.unwrap_or_default(),
        };
        self.value.set_text(&value);
        // Dimmed text would be hard to read in the selected row.
        let italic = pango::AttrList::new();
        if empty {
            italic.insert(pango::AttrInt::new_style(pango::Style::Italic));
        }
        self.value.set_attributes(Some(&italic));
        self.shown
            .set_visible(found.is_some_and(|found| found.shown));
    }
}

/// Values in one line.
fn text(values: &[String]) -> String {
    printable(&values.join(SEPARATOR))
}

/// How the fields of a tag in a format are read and written.
fn rule(field: Field, location: Location, custom: &Custom, disagrees: bool) -> String {
    if let Some(reason) = tags::combined(field, location) {
        return reason.to_owned();
    }
    let uses: Vec<_> = custom
        .keys(field, location)
        .map(|(_, usage)| usage)
        .collect();
    match uses[..] {
        [] => {
            return "Files of this format do not store the tag. Only the library keeps its values."
                .to_owned();
        }
        [Use::Write] => {
            return "The tag is read from this field, and an edit writes it.".to_owned();
        }
        _ => {}
    }
    let shown = match field.companion_of() {
        Some(_) if field.is_split() => "The split is in the first field with one.",
        Some(_) => "The names are those in the first field with a value.",
        None => "The tag shows the first field with a value.",
    };
    let mut rule = vec![shown];
    let about_use = |usage| match usage {
        Use::Write => "Every edit is stored in the fields to read and write.",
        Use::Update => {
            "A field to read and update changes only where it had the same value, and is cleared \
             with the tag."
        }
        Use::Read => "A field to read only never changes.",
    };
    let about = Use::ALL.into_iter().filter(|usage| uses.contains(usage));
    rule.extend(about.map(about_use));
    if !uses.contains(&Use::Write) {
        rule.push("An edit that fits none of them stays in the library.");
    }
    if disagrees {
        rule.push(
            "The fields to read and write have different values in the sample file. An edit \
             replaces all of them.",
        );
    }
    rule.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_says_which_fields_an_edit_writes() {
        let rule = |field, custom: &Custom| rule(field, Location::Vorbis, custom, false);
        let mut custom = Custom::default();
        let [all, same, never] = [
            "Every edit is stored in the fields to read and write.",
            "changes only where it had the same value",
            "never changes",
        ];
        let label = rule(Field::Label, &custom);
        assert!(label.contains(all) && label.contains(same) && !label.contains(never));
        let total = rule(Field::TrackTotal, &custom);
        assert!(total.contains(all) && !total.contains(same));
        let mut read = NativeKey::from("PUBLISHER");
        read.usage = Use::Read;
        custom.choose(Field::Label, Location::Vorbis, Some(vec![read]));
        let label = rule(Field::Label, &custom);
        assert!(label.contains(never) && !label.contains(all));
        assert!(label.ends_with("stays in the library."));
    }
}
