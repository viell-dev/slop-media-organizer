//! The dialog that defines a custom tag, or says which native fields store any tag.
//!
//! It shows the fields of the tag over all kinds of metadata, in the order they are tried, with what
//! a sample file has in each, and the other fields of that file. The list can be limited to the
//! metadata of one file format.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet},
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
    tags::{Custom, CustomTag, Field, Format, InFile, Location, NativeKey, Part, Stored, Use},
};

use super::{
    super::{close_on_escape, library::printable, remove_rows, reorder::Reorder},
    CustomTags, Refused,
    sample::{Other, Sample, belongs},
};

/// How high each list of fields is at least. That of the tag's own gets the room that is left.
const LIST_HEIGHT: i32 = 112;

/// What a key of a kind of metadata looks like, shown while the entry for one is empty.
const fn example(location: Location) -> &'static str {
    match location {
        Location::Id3 => "For example TXXX:Description or TRSO",
        Location::Vorbis => "For example FIELDNAME",
        Location::Ape => "For example Item Key",
        Location::Mp4 => "For example ----:com.apple.iTunes:Name",
        Location::Riff => "Four letters or digits, for example IKEY",
        Location::Aiff => "For example ANNO",
        Location::Lyrics3 => "For example INF",
        Location::Id3v1 => "For example Comment",
    }
}

/// What the app can do with a field in a kind of metadata.
fn uses(location: Location) -> &'static [Use] {
    match NativeKey::new(location, "").usage {
        Use::Write => &Use::ALL,
        _ => &[Use::Read, Use::Take, Use::Remove, Use::Ignore],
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
    /// The file format that the list is limited to, if it is.
    format: Cell<Option<Format>>,
    /// The kinds of metadata in which the keys of a new tag no longer follow its name.
    written: RefCell<BTreeSet<Location>>,
    /// The file shown for each choice of a format, if there is one.
    samples: RefCell<BTreeMap<Option<Format>, Option<Rc<Sample>>>>,
    /// The kinds of metadata that a new field can be added to.
    locations: RefCell<Vec<Location>>,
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
    /// The kind of metadata of a new field.
    kinds: gtk::DropDown,
    key: gtk::Entry,
    add: gtk::Button,
    message: gtk::Label,
    /// How the fields are read and written.
    rule: gtk::Label,
    /// The name of the sample.
    sample: gtk::Label,
    choose: gtk::Button,
    others: gtk::ListBox,
    /// The kinds of metadata in both lists are as wide as each other, and so are the keys.
    places: gtk::SizeGroup,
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
        format: Cell::default(),
        written: RefCell::default(),
        samples: RefCell::default(),
        locations: RefCell::default(),
        rows: RefCell::default(),
        widgets: Widgets::new(),
        this: OnceCell::new(),
    });
    let dialog = gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(780)
        .default_height(740)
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
        add.set_tooltip_text(Some(
            "Add this field after the others of its kind of metadata (Enter)",
        ));
        let formats = Format::ALL.map(Format::title).into_iter();
        let formats: Vec<_> = ["All file formats"].into_iter().chain(formats).collect();
        let choose = button("Choose _File…");
        choose.set_tooltip_text(Some("Show the fields of another file"));
        Self {
            name: gtk::Entry::builder()
                .hexpand(true)
                .activates_default(true)
                .placeholder_text("The column title")
                .build(),
            formats: gtk::DropDown::from_strings(&formats),
            built_in: gtk::CheckButton::with_mnemonic("Use the _built-in fields"),
            list: gtk::ListBox::new(),
            buttons: gtk::Box::new(gtk::Orientation::Horizontal, 6),
            remove,
            kinds: gtk::DropDown::from_strings(&[]),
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
            places: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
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
            .label("No field. Only the library keeps the values of this tag.")
            .wrap(true)
            .margin_top(6)
            .margin_start(6)
            .margin_end(6)
            .build();
        list.set_placeholder(Some(&empty));
        if !self.is_custom() {
            content.append(&widgets.built_in);
        }
        let fields = scrolled(list);
        fields.set_vexpand(true);
        content.append(&fields);
        let add = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let label = gtk::Label::with_mnemonic("Ne_w field");
        label.set_mnemonic_widget(Some(&widgets.key));
        add.append(&label);
        let described = Relation::LabelledBy(&[label.upcast_ref()]);
        widgets.key.update_relation(&[described]);
        let kind = gtk::accessible::Property::Label("Metadata of the new field");
        widgets.kinds.update_property(&[kind]);
        add.append(&widgets.kinds);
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
        let label = row(1, "File f_ormat", formats.upcast_ref());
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
        let chosen = acts(Self::follow_kind);
        widgets.kinds.connect_selected_notify(move |_| chosen());
        let weak = Rc::downgrade(self);
        widgets.choose.connect_clicked(move |_| {
            if let Some(form) = weak.upgrade() {
                glib::spawn_future_local(async move { form.choose_file().await });
            }
        });
    }

    /// Show the fields in files of all formats.
    fn start(&self) {
        self.follow_format();
    }

    /// Limit the list to a file format, or show all of it.
    fn choose_format(&self, format: Option<Format>) {
        let index = Format::ALL.iter().position(|other| Some(*other) == format);
        let index = index.map_or(0, |index| index + 1);
        let formats = &self.widgets.formats;
        formats.set_selected(u32::try_from(index).expect("there are few formats"));
        self.follow_format();
    }

    fn follow_format(&self) {
        let selected = self.widgets.formats.selected() as usize;
        let format = selected.checked_sub(1);
        self.format
            .set(format.and_then(|index| Format::ALL.get(index).copied()));
        self.list_kinds();
        self.clear_message();
        self.fill(Some(0));
    }

    /// Offer the kinds of metadata that the list can have for a new field.
    fn list_kinds(&self) {
        let chosen = self.kind();
        let locations = Location::ALL.into_iter();
        let locations: Vec<_> = locations.filter(|kind| self.lists(*kind)).collect();
        if *self.locations.borrow() != locations {
            let names: Vec<_> = locations.iter().map(|kind| kind.title()).collect();
            self.locations.replace(locations);
            let kinds = &self.widgets.kinds;
            kinds.set_model(Some(&gtk::StringList::new(&names)));
            self.choose_kind(chosen);
        }
        self.follow_kind();
    }

    /// The kind of metadata that a new field is for.
    fn kind(&self) -> Location {
        let locations = self.locations.borrow();
        let chosen = locations.get(self.widgets.kinds.selected() as usize);
        *chosen.or(locations.first()).unwrap_or(&Location::ALL[0])
    }

    /// Have a new field be one of a kind of metadata, if the list can have that.
    fn choose_kind(&self, location: Location) {
        let index = {
            let locations = self.locations.borrow();
            locations.iter().position(|other| *other == location)
        };
        let index = index.unwrap_or(0);
        let index = u32::try_from(index).expect("there are few kinds");
        self.widgets.kinds.set_selected(index);
    }

    fn follow_kind(&self) {
        let placeholder = example(self.kind());
        self.widgets.key.set_placeholder_text(Some(placeholder));
        self.clear_message();
    }

    /// Whether the list has the fields of a kind of metadata: that of the chosen file format, and
    /// what else the sample has.
    fn lists(&self, location: Location) -> bool {
        let Some(format) = self.format.get() else {
            return true;
        };
        let sample = self.sample();
        belongs(format, location) || sample.is_some_and(|sample| sample.knows(location))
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
                let written = self.written.borrow();
                let follows = |key: &NativeKey| !written.contains(&key.location);
                let mut usual = CustomTag::named(id, &name).keys;
                usual.retain(follows);
                tag.keys.retain_mut(|key| {
                    let mut others = usual.iter();
                    let new = others.position(|usual| usual.location == key.location);
                    if let Some(new) = new {
                        *key = usual.remove(new);
                        return true;
                    }
                    !follows(key)
                });
                tag.keys.append(&mut usual);
            }
            name.trim().clone_into(&mut tag.name);
            custom.insert(tag);
        }
        self.clear_message();
        self.fill(Some(0));
    }

    fn toggle_built_in(&self) {
        let built_in = self.widgets.built_in.is_active();
        if built_in == self.custom.borrow().chosen(self.field).is_none() {
            // It shows what is so already.
            return;
        }
        let keys = (!built_in).then(|| self.keys());
        self.choose(keys);
        self.fill(Some(0));
    }

    /// The keys of the tag, chosen or built in.
    fn keys(&self) -> Vec<NativeKey> {
        self.custom.borrow().keys(self.field).cloned().collect()
    }

    /// The positions among these keys of those that the list has.
    fn listed(&self, keys: &[NativeKey]) -> Vec<usize> {
        let keys = keys.iter().enumerate();
        let listed = keys.filter(|(_, key)| self.lists(key.location));
        listed.map(|(position, _)| position).collect()
    }

    /// Store the tag under other keys.
    fn choose(&self, keys: Option<Vec<NativeKey>>) {
        self.custom.borrow_mut().choose(self.field, keys);
        self.clear_message();
    }

    /// Follow a row of the list that is moved, and return where it goes. The keys that are only
    /// read stay behind the others.
    fn move_key(&self, from: usize, to: usize) -> usize {
        let mut keys = self.keys();
        let mut listed = self.listed(&keys);
        let read = |position: &&usize| keys[**position].usage == Use::Read;
        let written = listed.len() - listed.iter().filter(read).count();
        let to = if from < written {
            to.min(written - 1)
        } else {
            to.max(written)
        };
        if from == to {
            return to;
        }
        // It comes right before the row that it goes above, or right behind the other one.
        let key = keys.remove(listed.remove(from));
        let place = if to < from {
            listed[to]
        } else {
            // The rows behind the one that is moved have all come closer by one.
            listed[to - 1]
        };
        keys.insert(place, key);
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
    fn use_key(&self, key: &NativeKey, usage: Use) {
        let mut keys = self.keys();
        let mut same = keys.iter_mut();
        let chosen = same.find(|other| other.same(key));
        let chosen = chosen.expect("every row has a key");
        if chosen.usage == usage {
            return;
        }
        chosen.usage = usage;
        self.written.borrow_mut().insert(key.location);
        self.choose(Some(keys));
        // The key can have another place now.
        let row = self.row_of(|other| other.same(key));
        self.fill(row);
        if let Some(row) = row.and_then(|row| self.rows.borrow().get(row).cloned()) {
            row.usage.grab_focus();
        }
    }

    /// The row with the first key that is `wanted`.
    fn row_of(&self, wanted: impl Fn(&NativeKey) -> bool) -> Option<usize> {
        let keys = self.keys();
        let mut listed = self.listed(&keys).into_iter();
        listed.position(|position| wanted(&keys[position]))
    }

    fn remove_selected(&self) {
        let Some(row) = self.widgets.list.selected_row() else {
            return;
        };
        let index = usize::try_from(row.index()).expect("the row is in the list");
        let mut keys = self.keys();
        let listed = self.listed(&keys);
        let removed = keys.remove(listed[index]);
        self.written.borrow_mut().insert(removed.location);
        self.choose(Some(keys));
        self.fill(Some(index.min(listed.len().saturating_sub(2))));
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
        let added = self.add(&NativeKey::new(self.kind(), entry.text()));
        if added {
            entry.set_text("");
        }
        added
    }

    /// Add a key, or say why that cannot be.
    fn add(&self, key: &NativeKey) -> bool {
        let added = self.custom.borrow_mut().add_key(self.field, key);
        match added {
            Ok(position) => {
                self.written.borrow_mut().insert(key.location);
                self.clear_message();
                let mut listed = self.listed(&self.keys()).into_iter();
                self.fill(listed.position(|listed| listed == position));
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
        remove_rows(list);
        let keys = self.keys();
        let listed = self.listed(&keys).into_iter();
        let rows = listed.map(|position| {
            let key = &keys[position];
            let (content, value) = self.row(key);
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
    fn usage(&self, key: &NativeKey) -> gtk::DropDown {
        let uses = uses(key.location);
        let titles: Vec<_> = uses.iter().map(|usage| usage.title()).collect();
        let choice = gtk::DropDown::from_strings(&titles);
        choice.set_valign(gtk::Align::Center);
        self.widgets.uses.add_widget(&choice);
        let label = format!(
            "Use of {} in {}",
            printable(&key.name),
            key.location.title()
        );
        choice.update_property(&[gtk::accessible::Property::Label(&label)]);
        let chosen = uses.iter().position(|usage| *usage == key.usage);
        let chosen = chosen.and_then(|index| u32::try_from(index).ok());
        choice.set_selected(chosen.unwrap_or(gtk::INVALID_LIST_POSITION));
        let form = self.this.get().cloned().unwrap_or_default();
        let key = key.clone();
        choice.connect_selected_notify(move |choice| {
            let usage = uses.get(choice.selected() as usize).copied();
            if let Some((form, usage)) = form.upgrade().zip(usage) {
                form.use_key(&key, usage);
            }
        });
        choice
    }

    /// A row with a key and room for what a file has there.
    fn row(&self, key: &NativeKey) -> (gtk::Box, gtk::Label) {
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let place = gtk::Label::builder()
            .label(key.location.title())
            .xalign(0.0)
            .build();
        self.widgets.places.add_widget(&place);
        content.append(&place);
        let label = gtk::Label::builder()
            .label(printable(&key.name))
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

    /// Show what the fields are to the sample, with the rows as they are.
    fn update(&self) {
        let sample = self.sample();
        let widgets = &self.widgets;
        let keys = self.keys();
        let listed = self.listed(&keys);
        let custom = self.custom.borrow();
        let found = sample.as_ref();
        let found = found.map(|sample| sample.found(self.field, &custom));
        for (row, position) in self.rows.borrow().iter().zip(&listed) {
            let found = found.as_ref().map(|found| &found[*position]);
            // There is nothing to say about metadata that such a file does not have.
            let known = |found: &&Stored| {
                let mut samples = sample.iter();
                samples.any(|sample| sample.knows(found.key.location))
            };
            row.show(found.filter(known));
        }
        let replaces = sample.as_ref();
        let replaces = replaces.is_some_and(|sample| sample.replaces(self.field, &custom));
        let listed: Vec<_> = listed.iter().map(|position| &keys[*position]).collect();
        let rule = rule(self.field, self.format.get(), &listed, &custom, replaces);
        widgets.rule.set_text(&rule);
        let name = sample.as_ref().map_or_else(
            || "No such file in the library".to_owned(),
            |sample| printable(&sample.name()),
        );
        widgets.sample.set_text(&name);
        let others = sample.map(|sample| sample.others(self.field, &custom));
        let built_in = custom.chosen(self.field).is_none();
        drop(custom);
        self.list_others(&others.unwrap_or_default());
        widgets.built_in.set_active(built_in);
    }

    /// List what the sample has in other fields, with a button for each that can be added.
    fn list_others(&self, others: &[Other]) {
        let list = &self.widgets.others;
        list.remove_all();
        for other in others {
            let (content, value) = self.row(&other.key);
            value.set_text(&text(&other.values));
            let custom = self.custom.borrow();
            match (other.owner, custom.check_new_key(self.field, &other.key)) {
                (Some(owner), _) => {
                    let owner = gtk::Label::builder()
                        .label(custom.name(owner))
                        .css_classes(["dim-label"])
                        .build();
                    content.append(&owner);
                }
                (None, Err(reason)) => content.set_tooltip_text(Some(&reason)),
                (None, Ok(key)) => {
                    let mut about = format!("Add {} to the fields above", printable(&key.name));
                    if key.usage != other.key.usage {
                        about.push_str(". It holds no text, so it is ignored or removed");
                    }
                    let add = gtk::Button::builder()
                        .label("Add")
                        .css_classes(["flat"])
                        .tooltip_text(about)
                        .build();
                    content.append(&add);
                    let form = self.this.get().cloned().unwrap_or_default();
                    add.connect_clicked(move |_| {
                        if let Some(form) = form.upgrade() {
                            form.add(&key);
                        }
                    });
                }
            }
            let row = gtk::ListBoxRow::builder()
                .activatable(false)
                .child(&content)
                .build();
            list.append(&row);
        }
    }

    /// The file that shows what the fields are.
    fn sample(&self) -> Option<Rc<Sample>> {
        let format = self.format.get();
        let known = self.samples.borrow().get(&format).cloned();
        known.unwrap_or_else(|| {
            let sample = self.find_sample(format).map(Rc::new);
            let mut samples = self.samples.borrow_mut();
            samples.insert(format, sample.clone());
            sample
        })
    }

    fn find_sample(&self, format: Option<Format>) -> Option<Sample> {
        let custom = self.custom.borrow();
        self.tags.sample(format, &|format, tags| {
            let file = InFile {
                format,
                tags,
                custom: &custom,
            };
            file.has_item(self.field)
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

    /// Show the fields of a file. If the list is limited to another format, it has the file's then.
    async fn show_file(&self, path: PathBuf) {
        let read = gio::spawn_blocking(move || Sample::read(&path)).await;
        match read.expect("reading a file does not panic") {
            Ok(sample) => {
                let format = self.format.get().map(|_| sample.format);
                let sample = Some(Rc::new(sample));
                self.samples.borrow_mut().insert(format, sample);
                self.choose_format(format);
            }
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
                Part::Key(index) => self.show_invalid(index, &invalid.reason),
            },
            Err(error) => self.show_message(&error.to_string(), None),
        }
        false
    }

    /// Show what is wrong with a key, and select it.
    fn show_invalid(&self, index: usize, reason: &str) {
        let keys = self.keys();
        let wrong = &keys[index];
        if !self.lists(wrong.location) {
            self.choose_format(None);
        }
        self.show_message(reason, None);
        let row = self.row_of(|key| key.same(wrong));
        let list = &self.widgets.list;
        let row = row.and_then(|row| list.row_at_index(i32::try_from(row).ok()?));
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
    fn show(&self, found: Option<&Stored>) {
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

/// What a use means for a field, or for all of a kind of metadata.
pub(in crate::ui) fn about_use(usage: Use) -> String {
    let about = match usage {
        Use::Write => "a save stores the value there, and adds it if it is missing.",
        Use::Update => "a save stores the value there if the file has it.",
        Use::Read => "a save leaves it as it is.",
        Use::Take => "a save takes it out of the file, but its value stays in the tag.",
        Use::Remove => "a save deletes it, and its value does not count.",
        Use::Ignore => "the app does nothing with it.",
    };
    format!("{}: {about}", usage.title())
}

/// What the app does with the listed fields of a tag.
fn rule(
    field: Field,
    format: Option<Format>,
    keys: &[&NativeKey],
    custom: &Custom,
    replaces: bool,
) -> String {
    if keys.is_empty() {
        return String::new();
    }
    let shown = match field.companion_of() {
        Some(_) if field.is_split() => "The split is in the first field with one.",
        Some(_) => "The names are those in the first field with a value.",
        None => "The tag shows the first field with a value.",
    };
    let used = |usage: &Use| keys.iter().any(|key| key.usage == *usage);
    let mut rule = vec![shown.to_owned()];
    rule.extend(Use::ALL.into_iter().filter(used).map(about_use));
    if keys.iter().any(|key| !key.accepts_text()) {
        rule.push(
            "Fields for binary data cannot take text. Read and remove leaves (data) in the file. \
             Choose Remove to delete it."
                .to_owned(),
        );
    }
    if replaces {
        rule.push(
            "A save gives another field of the sample file the value that is shown.".to_owned(),
        );
    }
    let Some(format) = format else {
        rule.push("What Metadata in Files has for a kind of metadata comes first.".into());
        return rule.join("\n");
    };
    let chosen = |location: &Location| custom.rules().of(format, *location);
    let mut first = Vec::new();
    for usage in Use::ALL {
        let locations = Location::ALL.into_iter().filter(|location| {
            let mut keys = keys.iter().filter(|key| key.location == *location);
            // This limits only a field that a save adds to files.
            let limits = |key: &&NativeKey| usage != Use::Update || key.usage == Use::Write;
            usage != Use::Write && chosen(location) == usage && keys.any(limits)
        });
        let locations: Vec<_> = locations.map(Location::title).collect();
        if !locations.is_empty() {
            first.push(format!("{} for {}", usage.title(), locations.join(" and ")));
        }
    }
    if !first.is_empty() {
        let first = first.join(", ");
        rule.push(format!("Metadata in Files comes first, with {first}."));
    }
    rule.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_says_what_a_save_does_with_the_listed_fields() {
        let custom = Custom::default();
        let rule = |keys: &[&NativeKey], format| rule(Field::Label, format, keys, &custom, false);
        let [write, update, read] = ["Read and write: ", "Read and update: ", "Read only: "];
        let first = "Metadata in Files comes first, with ";
        let key = NativeKey::new(Location::Vorbis, "LABEL");
        let other = key.clone().with(Use::Update);
        let only_read = NativeKey::new(Location::Lyrics3, "INF");
        let text = rule(&[&key, &other], Some(Format::Flac));
        assert!(text.contains(write) && text.contains(update));
        assert!(!text.contains(read) && !text.contains(first));
        let text = rule(&[&key, &only_read], Some(Format::Mp3));
        assert!(text.contains(write) && text.contains(read) && !text.contains(update));
        assert!(text.contains(&format!("{first}Read only for Vorbis comment and Lyrics3.")));
        let [ape, legacy] = [Location::Ape, Location::Id3v1].map(|at| NativeKey::new(at, "Title"));
        let text = rule(&[&ape, &legacy, &only_read], Some(Format::Mp3));
        let limited = "Read and update for APEv2 and ID3v1, Read only for Lyrics3.";
        assert!(text.contains(&format!("{first}{limited}")), "{text}");
        let text = rule(&[&ape.with(Use::Update)], Some(Format::Mp3));
        assert!(!text.contains(first), "{text}");
        assert_eq!(rule(&[], None), "");
    }
}
