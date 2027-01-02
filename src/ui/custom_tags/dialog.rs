//! The dialog that defines a custom tag, or says which native fields store any tag.
//!
//! It shows the fields of the tag over all kinds of metadata, in the order they are tried, with what
//! a sample file has in each, and the other fields of that file. The list can be limited to the
//! metadata of one file format.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
};

use gtk::{
    AccessibleInvalidState, AccessibleState,
    accessible::{Relation, State},
    gdk, gio, glib, pango,
    prelude::*,
};
use media_organizer::{
    folder::SEPARATOR,
    library::Error,
    tags::{Custom, CustomTag, Field, Format, InFile, Location, NativeKey, Part, Stored, Use},
    tr, tr_in, tr_mark, translation,
};

use super::{
    super::{
        announce, close_on_escape, context_menu, dialog, icons::Icon, library::printable,
        remove_rows, reorder::Reorder, soon,
    },
    CustomTags, Next, Refused,
    sample::{Other, Sample},
};

/// The command in the context menu of a field.
const FIND: &str = "find-sample";

/// The choice to leave a field to the app.
// Translators: The app decides what to do with a field.
pub(in crate::ui) const DEFAULT: &str = tr_mark!("Default");

/// Why a default field cannot be taken out of the list.
fn stays() -> &'static str {
    tr!(
        // Translators: Ignore and Remove are choices of what the app does with a field.
        "This field comes with the app, so it stays in the list. Choose Ignore to leave it \
         alone in files, or Remove to take it out of them."
    )
}

/// One ordered list, with its own first value, in a tag's definition.
struct Panel {
    title: &'static str,
    description: &'static str,
    field: Field,
    /// Around the list.
    frame: gtk::Frame,
    list: gtk::ListBox,
    /// What the list says while it has no field.
    empty: gtk::Label,
    rows: RefCell<Vec<Row>>,
}

impl Panel {
    fn new(field: Field) -> Self {
        let (title, description) = if field.is_split() {
            (
                // Translators: The name of a list: the artists of a credit, split from its text.
                tr_in!("list", "Split"),
                tr!("The artists and the text between them"),
            )
        } else if field.is_names() {
            (
                // Translators: The name of a list: the names of artists.
                tr_in!("list", "Names"),
                tr!("The artists alone, for other programs"),
            )
        } else {
            (
                // Translators: The name of a list: the credit of an artist as one text.
                tr_in!("list", "Text"),
                tr!("The whole credit"),
            )
        };
        let list = gtk::ListBox::new();
        let empty = gtk::Label::builder()
            .wrap(true)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        list.set_placeholder(Some(&empty));
        Self {
            title,
            description,
            field,
            frame: gtk::Frame::builder().child(&list).build(),
            list,
            empty,
            rows: RefCell::default(),
        }
    }
}

/// What a key of a kind of metadata looks like, shown while the entry for one is empty.
fn example(location: Location) -> String {
    let field = match location {
        Location::Id3 => {
            let [field, other] = ["TXXX:Description", "TRSO"];
            // Translators: Two technical names of fields in files, such as TRSO.
            return tr!("For example {field} or {other}", field, other);
        }
        Location::Riff => {
            return tr!(
                // Translators: {field} is the technical name of a field in files: IKEY.
                "Four letters or digits, for example {field}",
                field = "IKEY"
            );
        }
        // Translators: The technical names of the only two fields that are possible.
        Location::Dsdiff => return tr!("{field} or {other}", field = "DITI", other = "DIAR"),
        Location::Vorbis => "FIELDNAME",
        Location::Asf => "WM/AlbumTitle",
        Location::Ape => "Item Key",
        Location::Mp4 => "----:com.apple.iTunes:Name",
        Location::MatroskaAudio | Location::MatroskaVideo => "30:NAME",
        Location::Aiff => "ANNO",
        Location::Lyrics3 => "INF",
        Location::Id3v1 => "Comment",
    };
    // Translators: {field} is the technical name of a field in files, such as ANNO.
    tr!("For example {field}", field)
}

/// What the row of a key shows about the sample, and the use of the key.
#[derive(Clone)]
struct Row {
    value: gtk::Label,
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
    panels: Vec<Panel>,
    widgets: Widgets,
    /// For the handlers of the rows.
    this: Weak<Self>,
}

struct Widgets {
    name: gtk::Entry,
    formats: gtk::DropDown,
    panel: gtk::DropDown,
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
    /// Formats that can be read from other fields of Subtracks.
    formats_note: gtk::Label,
    /// The name of the sample.
    sample: gtk::Label,
    /// Which one it is of the files with a field that was looked for.
    place: gtk::Label,
    choose: gtk::Button,
    others: gtk::ListBox,
    /// The kinds of metadata in both lists are as wide as each other, and so are the keys.
    places: gtk::SizeGroup,
    keys: gtk::SizeGroup,
    /// As are the uses of the fields, and what they are by default.
    uses: gtk::SizeGroup,
    defaults: gtk::SizeGroup,
    owners: gtk::SizeGroup,
    heights: gtk::SizeGroup,
    /// Leaves every field to the app again.
    reset: gtk::Button,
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
    let (icon, title) = match field {
        Field::Custom(id) if custom.get(id).is_none() => {
            edited.insert(CustomTag::named(id, ""));
            (Icon::AddTag, tr!("Add Custom Tag"))
        }
        Field::Custom(_) => (Icon::EditTags, tr!("Edit Custom Tag")),
        _ => (Icon::EditTags, tr!("Edit Tag")),
    };
    let form = Rc::new_cyclic(|this| Form {
        tags: Rc::clone(tags),
        field,
        before: custom.clone(),
        custom: RefCell::new(edited),
        format: Cell::default(),
        written: RefCell::default(),
        samples: RefCell::default(),
        locations: RefCell::default(),
        panels: field.panels().map(Panel::new).collect(),
        widgets: Widgets::new(),
        this: this.clone(),
    });
    let dialog = dialog::headed(parent, icon, title, 1000);
    dialog::set_height(&dialog, 740);
    dialog.set_child(Some(&form.layout()));
    let widgets = &form.widgets;
    dialog.set_default_widget(Some(&widgets.save));
    form.connect();
    dialog::close_on_click(&widgets.cancel, &dialog);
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
    form.follow_format();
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
        let add = button(tr!("A_dd"));
        add.set_tooltip_text(Some(tr!(
            "Add this field after the others of its kind of metadata (Enter)"
        )));
        let formats = Format::ALL.map(Format::title).into_iter();
        let formats: Vec<_> = [tr!("All file formats")]
            .into_iter()
            .chain(formats)
            .collect();
        let choose = button(tr!("Choose _File"));
        choose.set_tooltip_text(Some(tr!("Show the fields of another file")));
        Self {
            name: gtk::Entry::builder()
                .hexpand(true)
                .activates_default(true)
                // Translators: Shown in the empty entry for the name of a new tag.
                .placeholder_text(tr!("The column title"))
                .build(),
            formats: gtk::DropDown::from_strings(&formats),
            panel: gtk::DropDown::from_strings(&[]),
            buttons: gtk::Box::new(gtk::Orientation::Horizontal, 6),
            remove: button(tr!("_Remove")),
            kinds: gtk::DropDown::from_strings(&[]),
            key: gtk::Entry::builder().hexpand(true).build(),
            add,
            message,
            rule,
            formats_note: text(),
            sample: gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::Middle)
                .build(),
            place: gtk::Label::builder()
                .hexpand(true)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .css_classes(["dim-label"])
                .build(),
            choose,
            others: gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::None)
                .build(),
            places: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            keys: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            uses: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            defaults: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            owners: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            heights: gtk::SizeGroup::new(gtk::SizeGroupMode::Vertical),
            reset: button(tr!("Reset _All")),
            cancel: button(tr!("_Cancel")),
            save: button(tr!("_Save")),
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

impl Form {
    /// Whether the dialog can rename the tag.
    const fn is_custom(&self) -> bool {
        matches!(self.field, Field::Custom(_))
    }

    /// Lay out the name and the format, the fields with what changes them, the sample, and the
    /// buttons.
    fn layout(&self) -> gtk::Box {
        let widgets = &self.widgets;
        let window = dialog::content(6);
        window.append(&self.choices());
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        dialog::clear_of_bars(&content);
        window.append(
            &gtk::ScrolledWindow::builder()
                .child(&content)
                .vexpand(true)
                .css_classes(["scrolled-part"])
                .build(),
        );
        for panel in &self.panels {
            self.add_panel(&content, panel);
        }
        let add = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let label = gtk::Label::with_mnemonic(tr!("Ne_w field"));
        label.set_mnemonic_widget(Some(&widgets.key));
        add.append(&label);
        let described = Relation::LabelledBy(&[label.upcast_ref()]);
        widgets.key.update_relation(&[described]);
        let kind = gtk::accessible::Property::Label(tr!("Metadata of the new field"));
        widgets.kinds.update_property(&[kind]);
        if self.panels.len() > 1 {
            let titles: Vec<_> = self.panels.iter().map(|p| p.title).collect();
            widgets
                .panel
                .set_model(Some(&gtk::StringList::new(&titles)));
            widgets
                .panel
                .update_property(&[gtk::accessible::Property::Label(tr!(
                    "List of the new field"
                ))]);
            add.append(&widgets.panel);
        }
        add.append(&widgets.kinds);
        add.append(&widgets.key);
        add.append(&widgets.add);
        content.append(&widgets.buttons);
        content.append(&add);
        content.append(&widgets.message);
        content.append(&widgets.rule);
        content.append(&widgets.formats_note);

        let title = heading(tr!("Other fields of the sample file"));
        content.append(&title);
        let others = &widgets.others;
        others.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        content.append(&self.header(true));
        content.append(&gtk::Frame::builder().child(others).build());

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.append(&widgets.cancel);
        buttons.append(&widgets.save);
        let row = gtk::CenterBox::new();
        row.set_margin_top(6);
        if !self.is_custom() {
            row.set_start_widget(Some(&widgets.reset));
        }
        row.set_end_widget(Some(&buttons));
        window.append(&row);
        window
    }

    fn add_panel(&self, content: &gtk::Box, panel: &Panel) {
        let title = if self.field == Field::Subtracks {
            heading(tr!("Fields"))
        } else if self.panels.len() == 1 {
            heading(tr!("Fields, in the order they are tried"))
        } else {
            heading(panel.title)
        };
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        line.append(&title);
        if self.panels.len() > 1 {
            let description = gtk::Label::builder()
                .label(panel.description)
                .margin_top(6)
                .css_classes(["dim-label"])
                .build();
            line.append(&description);
        }
        content.append(&line);
        panel
            .list
            .update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        content.append(&self.header(false));
        content.append(&panel.frame);
    }

    fn header(&self, others: bool) -> gtk::Box {
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        header.set_margin_start(7);
        header.set_margin_end(7);
        let widgets = &self.widgets;
        let add = |name: &str, size: Option<&gtk::SizeGroup>| {
            let label = gtk::Label::builder()
                .label(name)
                .css_classes(["heading"])
                .xalign(0.0)
                .hexpand(size.is_none())
                .build();
            if let Some(size) = size {
                size.add_widget(&label);
            }
            header.append(&label);
        };
        // Translators: The heading of the kinds of metadata, such as ID3v2.
        add(tr!("Metadata"), Some(&widgets.places));
        // Translators: The heading of the technical names of fields in files, such as TIT2.
        add(tr!("Field"), Some(&widgets.keys));
        add(tr!("In the sample file"), None);
        if others {
            // Translators: The heading of the names of tags that have the fields, such as Title.
            add(tr!("Tag"), Some(&widgets.owners));
        } else {
            add(tr!("What the app does"), Some(&widgets.uses));
            if !self.is_custom() {
                add(translation::find(DEFAULT), Some(&widgets.defaults));
            }
        }
        header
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
            // The window already says Edit Custom Tag. Only the name itself is editable.
            name.set_text(custom.english_name(self.field));
            let label = row(0, tr!("_Name"), name.upcast_ref());
            name.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        } else {
            let name = gtk::Label::builder()
                .label(custom.display_name(self.field))
                .xalign(0.0)
                .build();
            row(0, tr!("Name"), name.upcast_ref());
        }
        let formats = &self.widgets.formats;
        let label = row(1, tr!("File f_ormat"), formats.upcast_ref());
        formats.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        let sample = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        sample.append(&self.widgets.sample);
        sample.append(&self.widgets.place);
        sample.append(&self.widgets.choose);
        row(2, tr!("Sample file"), sample.upcast_ref());
        grid
    }

    /// A signal handler that needs the form but ignores which widget sent the signal.
    fn handler<T>(&self, action: fn(&Self)) -> impl Fn(&T) + 'static + use<T> {
        let weak = self.this.clone();
        move |_| {
            if let Some(form) = weak.upgrade() {
                action(&form);
            }
        }
    }

    /// Have the widgets change the definition.
    fn connect(&self) {
        let widgets = &self.widgets;
        let lists: Vec<_> = self
            .panels
            .iter()
            .enumerate()
            .map(|(index, panel)| self.connect_panel(index, panel))
            .collect();
        Reorder::shared_buttons(
            &lists,
            &widgets.buttons,
            tr!("Try the selected field earlier (Alt+Up)"),
            tr!("Try the selected field later (Alt+Down)"),
        );
        widgets.buttons.append(&widgets.remove);
        widgets
            .remove
            .connect_clicked(self.handler(Self::remove_selected));
        let add = |form: &Self| {
            form.add_typed();
        };
        widgets.add.connect_clicked(self.handler(add));
        widgets.key.connect_activate(self.handler(add));
        widgets
            .key
            .connect_changed(self.handler(Self::clear_message));
        widgets.name.connect_changed(self.handler(Self::rename));
        widgets.reset.connect_clicked(self.handler(Self::reset_all));
        widgets
            .formats
            .connect_selected_notify(self.handler(Self::follow_format));
        widgets
            .kinds
            .connect_selected_notify(self.handler(Self::follow_kind));
        let weak = self.this.clone();
        widgets.choose.connect_clicked(move |_| {
            if let Some(form) = weak.upgrade() {
                glib::spawn_future_local(async move { form.choose_file().await });
            }
        });
    }

    fn connect_panel(&self, index: usize, panel: &Panel) -> Reorder {
        let weak = self.this.clone();
        let reorder = Reorder::within(&panel.list, move |from, to| {
            weak.upgrade()
                .map_or(from, |form| form.move_key(&form.panels[index], from, to))
        });
        panel.list.add_controller(reorder.keys());
        let keys = gtk::EventControllerKey::new();
        let weak = self.this.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if matches!(key, gdk::Key::Delete | gdk::Key::KP_Delete)
                && let Some(form) = weak.upgrade()
            {
                form.remove_selected();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        panel.list.add_controller(keys);
        self.add_menu(index, panel);
        let weak = self.this.clone();
        panel.list.connect_row_selected(move |list, row| {
            let Some(form) = weak.upgrade() else {
                return;
            };
            if row.is_some() {
                for other in &form.panels {
                    if other.list != *list {
                        other.list.unselect_all();
                    }
                }
                form.widgets
                    .panel
                    .set_selected(u32::try_from(index).expect("at most three panels"));
            }
            form.follow_selection();
        });
        reorder
    }

    /// Give the fields of a panel a context menu, which acts on the selected one.
    fn add_menu(&self, index: usize, panel: &Panel) {
        let Panel { frame, list, .. } = panel;
        let find = gio::SimpleAction::new(FIND, None);
        let weak = self.this.clone();
        find.connect_activate(move |_, _| {
            let weak = weak.clone();
            // The menu gives the focus back to the row first, which is replaced then.
            soon(move || {
                if let Some(form) = weak.upgrade() {
                    form.show_next(&form.panels[index]);
                }
            });
        });
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&find);
        frame.insert_action_group("field", Some(&actions));
        let action = format!("field.{FIND}");
        let command = gio::MenuItem::new(Some(tr!("Find Sample with This Field")), Some(&action));
        let menu = context_menu::new(frame, &[command]);
        let clicks = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .build();
        clicks.connect_pressed(glib::clone!(
            #[weak]
            list,
            #[weak]
            menu,
            move |clicks, _, x, y| {
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "widget positions are small"
                )]
                if let Some(row) = list.row_at_y(y as i32) {
                    clicks.set_state(gtk::EventSequenceState::Claimed);
                    list.select_row(Some(&row));
                    row.grab_focus();
                    context_menu::open(&menu, &list, x, y);
                }
            }
        ));
        list.add_controller(clicks);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            list,
            #[weak]
            menu,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                if context_menu::opens(key, modifiers)
                    && let Some(row) = list.focus_child().and_downcast::<gtk::ListBoxRow>()
                {
                    list.select_row(Some(&row));
                    context_menu::open_for(&menu, &row);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        list.add_controller(keys);
    }

    fn destination(&self) -> &Panel {
        self.panels
            .get(self.widgets.panel.selected() as usize)
            .unwrap_or(&self.panels[0])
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
        self.widgets.place.set_text("");
        self.fill_selected(&self.panels[0], Some(0));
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
        self.widgets.key.set_placeholder_text(Some(&placeholder));
        self.clear_message();
    }

    /// Whether the list has the fields of a kind of metadata: that of the chosen file format, and
    /// what else the sample has.
    fn lists(&self, location: Location) -> bool {
        let Some(format) = self.format.get() else {
            return true;
        };
        let sample = self.sample();
        format.has(location) || sample.is_some_and(|sample| sample.knows(location))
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
        self.fill_selected(&self.panels[0], Some(0));
    }

    /// Leave every field of the tag to the app again.
    fn reset_all(&self) {
        self.custom.borrow_mut().reset(&[self.field]);
        // A field that was typed but not added yet would come with the next save.
        self.widgets.key.set_text("");
        self.clear_message();
        let panel = &self.panels[0];
        self.fill_selected(panel, Some(0));
        // The button cannot keep the focus.
        if let Some(row) = panel.list.selected_row() {
            row.grab_focus();
        }
    }

    /// Whether the user changed any part of a standard tag.
    fn changed(&self) -> bool {
        self.custom.borrow().chosen(self.field).is_some()
    }

    /// The panel with the selected field, the position of that in its complete list, and its row.
    fn selection(&self) -> Option<(&Panel, usize, usize)> {
        self.panels.iter().find_map(|panel| {
            let row = usize::try_from(panel.list.selected_row()?.index()).ok()?;
            let position = *self.positions(panel).get(row)?;
            Some((panel, position, row))
        })
    }

    /// Offer to take the selected field out if that can be.
    fn follow_selection(&self) {
        let stays = self.selection().map(|(panel, position, _)| {
            let custom = self.custom.borrow();
            let key = custom.keys(panel.field).nth(position);
            key.is_some_and(|key| key.usual(panel.field).is_some())
        });
        let remove = &self.widgets.remove;
        remove.set_sensitive(stays == Some(false));
        remove.set_tooltip_text(Some(if stays == Some(true) {
            self::stays()
        } else {
            tr!("Take the selected field out of the list (Delete)")
        }));
    }

    fn keys(&self, panel: &Panel) -> Vec<NativeKey> {
        self.custom.borrow().keys(panel.field).cloned().collect()
    }

    /// Visible keys in row order, with their positions in the complete list.
    fn listed<'a>(
        &self,
        custom: &'a Custom,
        panel: &Panel,
    ) -> impl Iterator<Item = (usize, &'a NativeKey)> {
        custom
            .keys(panel.field)
            .enumerate()
            .filter(|(_, key)| self.lists(key.location))
    }

    fn positions(&self, panel: &Panel) -> Vec<usize> {
        self.listed(&self.custom.borrow(), panel)
            .map(|(index, _)| index)
            .collect()
    }

    /// Store the tag under other keys.
    fn choose(&self, panel: &Panel, keys: Vec<NativeKey>) {
        self.custom.borrow_mut().choose(panel.field, Some(keys));
        self.clear_message();
    }

    /// Follow a row of the list that is moved, and return where it goes. The keys that are only
    /// read stay behind the others.
    fn move_key(&self, panel: &Panel, from: usize, to: usize) -> usize {
        let mut keys = self.keys(panel);
        let listed = self.positions(panel);
        let key = &keys[listed[from]];
        let same_group = |&i: &usize| key.can_move_past(&keys[i]);
        let first = listed.iter().position(same_group).unwrap_or(from);
        let last = listed.iter().rposition(same_group).unwrap_or(from);
        let to = to.clamp(first, last);
        if from == to {
            return to;
        }
        // Removing the key shifts later rows back one position. Inserting at the original
        // destination puts it after that row when moving down, before it when moving up.
        let key = keys.remove(listed[from]);
        keys.insert(listed[to], key);
        self.choose(panel, keys);
        {
            let mut rows = panel.rows.borrow_mut();
            let row = rows.remove(from);
            rows.insert(to, row);
        }
        self.update();
        to
    }

    /// Give a key the use that its row shows, or leave it to the app.
    fn use_key(&self, panel: &Panel, key: &NativeKey, usage: Option<Use>) {
        let mut keys = self.keys(panel);
        let Some(chosen) = keys.iter_mut().find(|other| other.same(key)) else {
            return;
        };
        if usage == (!chosen.default).then_some(chosen.usage) {
            return;
        }
        if let Some(usage) = usage {
            *chosen = chosen.clone().with(usage);
            self.written.borrow_mut().insert(key.location);
            self.choose(panel, keys);
        } else {
            self.custom.borrow_mut().use_default(panel.field, key);
            self.clear_message();
        }
        // The key can have another place now.
        let row = self.row_of(panel, key);
        self.fill_selected(panel, row);
        if let Some(row) = row.and_then(|row| panel.rows.borrow().get(row).cloned()) {
            row.usage.grab_focus();
        }
    }

    /// The row with the first key that is `wanted`.
    fn row_of(&self, panel: &Panel, wanted: &NativeKey) -> Option<usize> {
        self.listed(&self.custom.borrow(), panel)
            .position(|(_, key)| key.same(wanted))
    }

    fn remove_selected(&self) {
        let Some((panel, position, row)) = self.selection() else {
            return;
        };
        let mut keys = self.keys(panel);
        let removed = keys.remove(position);
        if removed.usual(panel.field).is_some() {
            self.show_message(stays(), None);
            return;
        }
        self.written.borrow_mut().insert(removed.location);
        self.choose(panel, keys);
        let last = self.positions(panel).len().saturating_sub(1);
        self.fill_selected(panel, Some(row.min(last)));
        if let Some(row) = panel.list.selected_row() {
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

    /// Whether the sample has nothing in a field but data, which the tag could only leave alone or
    /// remove. The pictures of the app's own tag are more than that.
    fn raw(&self, field: Field, key: &NativeKey) -> bool {
        let picture = field == Field::Pictures && key.holds_picture();
        let sample = self.sample().filter(|_| !picture);
        sample.is_some_and(|sample| {
            sample
                .tags
                .get(key.location)
                .is_some_and(|(_, items)| items.only_data(key.location, &key.name))
        })
    }

    /// Add a key, or say why that cannot be.
    fn add(&self, key: &NativeKey) -> bool {
        let panel = self.destination();
        let mut key = key.clone();
        if self.raw(panel.field, &key) {
            key.usage = Use::Ignore;
        }
        let added = self.custom.borrow_mut().add_key(panel.field, &key);
        match added {
            Ok(position) => {
                self.written.borrow_mut().insert(key.location);
                self.clear_message();
                let row = self
                    .listed(&self.custom.borrow(), panel)
                    .position(|(i, _)| i == position);
                self.fill_selected(panel, row);
                true
            }
            Err(reason) => {
                self.show_message(&reason, Some(&self.widgets.key));
                false
            }
        }
    }

    /// List the fields, replacing any rows, and select one.
    fn fill_selected(&self, panel: &Panel, select: Option<usize>) {
        for (index, part) in self.panels.iter().enumerate() {
            let list = &part.list;
            part.empty.set_text(self.without_fields());
            remove_rows(list);
            let rows = self
                .listed(&self.custom.borrow(), part)
                .map(|(_, key)| {
                    let (content, value) = self.row(key);
                    let usage = self.usage(index, key);
                    content.append(&usage);
                    if !self.is_custom() {
                        let usual = usual(key, part.field);
                        self.widgets.defaults.add_widget(&usual);
                        content.append(&usual);
                    }
                    list.append(&content);
                    Row { value, usage }
                })
                .collect();
            part.rows.replace(rows);
        }
        let list = &panel.list;
        let select = select.and_then(|index| i32::try_from(index).ok());
        let select = select.and_then(|index| list.row_at_index(index));
        list.select_row(select.as_ref());
        self.update();
    }

    /// What a list without a field says. A new custom tag gets its fields with its name.
    fn without_fields(&self) -> &'static str {
        let is_new = match self.field {
            Field::Custom(id) => self.before.get(id).is_none(),
            _ => false,
        };
        if self.panels.len() > 1 {
            tr!("No fields in this list.")
        } else if is_new && self.widgets.name.text().trim().is_empty() {
            tr!("Type a name, and the tag gets its usual fields.")
        } else {
            tr!("No field. Only the library keeps the values of this tag.")
        }
    }

    /// The choice of what the app does with a key.
    fn usage(&self, index: usize, key: &NativeKey) -> gtk::DropDown {
        let field = self.panels[index].field;
        // An existing read choice may still apply to other files.
        let uses = if !key.usage.reads() && self.raw(field, key) {
            &[Use::Remove, Use::Ignore][..]
        } else {
            key.uses(field)
        };
        let usual = key.usual(field).map(|_| None);
        let uses: Vec<_> = usual
            .into_iter()
            .chain(uses.iter().copied().map(Some))
            .collect();
        let titles: Vec<_> = uses.iter().map(|usage| use_title(*usage)).collect();
        let choice = gtk::DropDown::from_strings(&titles);
        choice.set_valign(gtk::Align::Center);
        self.widgets.uses.add_widget(&choice);
        let label = tr!(
            // Translators: What the app does with a field, for screen readers. {field} is its
            // technical name, {kind} is a kind of metadata, such as ID3v2.
            "Use of {field} in {kind}",
            field = field_name(key),
            kind = key.location.title()
        );
        choice.update_property(&[gtk::accessible::Property::Label(&label)]);
        let chosen = (!key.default).then_some(key.usage);
        let chosen = uses.iter().position(|usage| *usage == chosen);
        let chosen = chosen.and_then(|index| u32::try_from(index).ok());
        choice.set_selected(chosen.unwrap_or(gtk::INVALID_LIST_POSITION));
        let form = self.this.clone();
        let key = key.clone();
        choice.connect_selected_notify(move |choice| {
            let usage = uses.get(choice.selected() as usize).copied();
            let key = key.clone();
            let form = form.clone();
            soon(move || {
                if let Some((form, usage)) = form.upgrade().zip(usage) {
                    form.use_key(&form.panels[index], &key, usage);
                }
            });
        });
        choice
    }

    /// A row with a key and room for what a file has there.
    fn row(&self, key: &NativeKey) -> (gtk::Box, gtk::Label) {
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        content.add_css_class("tag-field");
        content.set_margin_start(4);
        content.set_margin_end(4);
        self.widgets.heights.add_widget(&content);
        let place = gtk::Label::builder()
            .label(key.location.title())
            .xalign(0.0)
            .build();
        self.widgets.places.add_widget(&place);
        content.append(&place);
        let name = field_name(key);
        let label = gtk::Label::builder()
            .label(&name)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::Middle)
            .tooltip_text(&name)
            .width_chars(12)
            .max_width_chars(28)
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
        let custom = self.custom.borrow();
        let mut listed = Vec::new();
        let mut replaces = false;
        for panel in &self.panels {
            let found = sample
                .as_ref()
                .map(|sample| sample.found(panel.field, &custom));
            let keys = self.listed(&custom, panel);
            for (row, (position, key)) in panel.rows.borrow().iter().zip(keys) {
                listed.push(key);
                let found = found.as_ref();
                row.show(
                    found.map(|found| (&found[position], unused(panel.field, found, position))),
                );
            }
            replaces |= sample
                .as_ref()
                .is_some_and(|sample| sample.replaces(panel.field, &custom));
        }
        let rule = rule(self.field, self.format.get(), &listed, &custom, replaces);
        widgets.rule.set_text(&rule);
        let added = self.field == Field::Subtracks
            && listed.iter().any(|key| key.usual(self.field).is_none());
        widgets.formats_note.set_visible(added);
        if added {
            widgets.formats_note.set_markup(&subtrack_formats());
        }
        let name = sample.as_ref().map_or_else(
            || tr!("No such file in the library").to_owned(),
            |sample| printable(&sample.name()),
        );
        widgets.sample.set_text(&name);
        let others = sample.map(|sample| sample.others(self.field, &custom));
        drop(custom);
        self.list_others(&others.unwrap_or_default());
        self.follow_selection();
        let changed = self.changed();
        widgets.reset.set_sensitive(changed);
        widgets.reset.set_tooltip_text(Some(if changed {
            tr!(
                "Put every field of this tag on Default and in its usual place, and take out \
                 the added ones"
            )
        } else {
            tr!("Every field of this tag is on Default already")
        }));
    }

    /// List what the sample has in other fields, with a button for each that can be added.
    fn list_others(&self, others: &[Other]) {
        let list = &self.widgets.others;
        list.remove_all();
        for other in others {
            let (content, value) = self.row(&other.key);
            let sample = text(&other.values);
            value.set_text(&sample);
            value.set_tooltip_text(Some(&sample));
            let custom = self.custom.borrow();
            let field = self.destination().field;
            match (other.owner, custom.check_new_key(field, &other.key)) {
                (Some(owner), _) => {
                    let owner = gtk::Label::builder()
                        .label(custom.display_name(owner.companion_of().unwrap_or(owner)))
                        .xalign(0.0)
                        .max_width_chars(22)
                        .ellipsize(pango::EllipsizeMode::End)
                        .css_classes(["dim-label"])
                        .build();
                    self.widgets.owners.add_widget(&owner);
                    content.append(&owner);
                }
                (None, Err(reason)) => content.set_tooltip_text(Some(&reason)),
                (None, Ok(key)) => {
                    let name = field_name(&key);
                    let about = if self.raw(field, &key) || key.usage == Use::Ignore {
                        tr!(
                            // Translators: {field} is a technical name. Ignore and Remove are
                            // choices of what the app does with it.
                            "Add {field} to the fields above. Choose Ignore or Remove for this \
                             data",
                            field = name
                        )
                    } else if key.usage == Use::Read {
                        tr!(
                            // Translators: {field} is a technical name. Read only is a choice of
                            // what the app does with it.
                            "Add {field} to the fields above. It starts as Read only",
                            field = name
                        )
                    } else {
                        tr!("Add {field} to the fields above", field = name)
                    };
                    let add = gtk::Button::builder()
                        .label(tr!("Add"))
                        .css_classes(["flat"])
                        .tooltip_text(about)
                        .build();
                    self.widgets.owners.add_widget(&add);
                    content.append(&add);
                    let form = self.this.clone();
                    add.connect_clicked(move |_| {
                        let key = key.clone();
                        let form = form.clone();
                        soon(move || {
                            if let Some(form) = form.upgrade() {
                                form.add(&key);
                            }
                        });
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
            self.set_sample(format, sample.clone());
            sample
        })
    }

    /// Take a file of the library as the one to show for a choice of a format.
    fn set_sample(&self, format: Option<Format>, sample: Option<Rc<Sample>>) {
        self.samples.borrow_mut().insert(format, sample.clone());
        if let Some(file) = sample.filter(|file| file.has_pictures()) {
            self.picture_details(format, file);
        }
    }

    /// Show the indexed fields immediately. Fetch artwork only for this sample,
    /// without holding up the window or replacing a later choice.
    fn picture_details(&self, format: Option<Format>, file: Rc<Sample>) {
        let form = self.this.clone();
        let path = file.path.clone();
        glib::spawn_future_local(async move {
            let read = gio::spawn_blocking(move || Sample::read(&path)).await;
            let (Some(form), Ok(Ok(sample))) = (form.upgrade(), read) else {
                return;
            };
            let mut samples = form.samples.borrow_mut();
            if let Some(Some(current)) = samples.get_mut(&format)
                && Rc::ptr_eq(current, &file)
            {
                *current = Rc::new(sample);
                drop(samples);
                if form.format.get() == format {
                    form.update();
                }
            }
        });
    }

    fn find_sample(&self, format: Option<Format>) -> Option<Sample> {
        let custom = self.custom.borrow();
        self.tags.samples()?.sample(format, &|format, tags| {
            let file = InFile {
                format,
                tags,
                custom: &custom,
            };
            self.field.panels().any(|field| file.has_item(field))
        })
    }

    /// Show the next file of the library with something in the selected field.
    fn show_next(&self, panel: &Panel) {
        let row = panel.list.selected_row();
        let row = row.and_then(|row| usize::try_from(row.index()).ok());
        let key = row.and_then(|row| {
            let custom = self.custom.borrow();
            Some(self.listed(&custom, panel).nth(row)?.1.clone())
        });
        let Some(key) = key else {
            return;
        };
        let format = self.format.get();
        let after = self.sample().map(|sample| sample.path.clone());
        let next = self.find_next(format, &after.unwrap_or_default(), panel.field, &key);
        let name = field_name(&key);
        let place = if let Some(next) = next {
            self.set_sample(format, Some(Rc::new(next.sample)));
            // The new sample can have other kinds of metadata.
            self.list_kinds();
            self.fill_selected(panel, self.row_of(panel, &key));
            if let Some(row) = panel.list.selected_row() {
                row.grab_focus();
            }
            tr!(
                // Translators: The place of the shown file among those with a field in them.
                "{place} of {count} with {field}",
                place = next.place,
                count = next.count,
                field = name
            )
        } else {
            let kind = key.location.title();
            if format.is_some() {
                tr!(
                    "No file of this format in the library has {field} ({kind})",
                    field = name,
                    kind
                )
            } else {
                tr!(
                    // Translators: {kind} is a kind of metadata, such as ID3v2.
                    "No file in the library has {field} ({kind})",
                    field = name,
                    kind
                )
            }
        };
        let widget = &self.widgets.place;
        widget.set_text(&place);
        announce(widget, &place);
    }

    fn find_next(
        &self,
        format: Option<Format>,
        after: &Path,
        field: Field,
        key: &NativeKey,
    ) -> Option<Next> {
        let mut custom = self.custom.borrow().clone();
        if !key.catch_all() {
            // This is faster with only this field, but one for any other owner depends on the rest.
            custom.choose(field, Some(vec![key.clone()]));
        }
        self.tags.samples()?.next(format, after, &|format, tags| {
            let file = InFile {
                format,
                tags,
                custom: &custom,
            };
            let mut stored = file.by_key(field).into_iter();
            stored.any(|stored| stored.key.same(key) && !stored.values.is_empty())
        })
    }

    async fn choose_file(&self) {
        let current = self
            .sample()
            .map(|sample| gio::File::for_path(&sample.path));
        let dialog = gtk::FileDialog::builder()
            .title(tr!("Choose a Sample File"))
            .modal(true)
            .build();
        dialog.set_initial_file(current.as_ref());
        let window = self.widgets.name.root().or(self.panels[0].list.root());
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
                let format = self.format.get().map(|_| sample.format.settings());
                let sample = Some(Rc::new(sample));
                self.samples.borrow_mut().insert(format, sample);
                self.choose_format(format);
            }
            Err(error) => {
                let text = tr!("Could not read the file: {error}", error = error.reason());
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
                Part::Key(index) => self.show_invalid(invalid.field, index, &invalid.reason),
            },
            Err(error) => self.show_message(&error.to_string(), None),
        }
        false
    }

    /// Show what is wrong with a key, and select it.
    fn show_invalid(&self, field: Field, index: usize, reason: &str) {
        let Some(panel) = self.panels.iter().find(|p| p.field == field) else {
            return self.show_message(reason, None);
        };
        let keys = self.keys(panel);
        let wrong = &keys[index];
        if !self.lists(wrong.location) {
            self.choose_format(None);
        }
        self.show_message(reason, None);
        let row = self.row_of(panel, wrong);
        let list = &panel.list;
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
        announce(message, text);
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
    /// Show what the sample has in the field, if there is a sample, and why it does not count if it
    /// does not.
    fn show(&self, found: Option<(&Stored, Option<String>)>) {
        let label = &self.value;
        let (value, unused) = found.map_or_else(Default::default, |(found, unused)| {
            (text(&found.values), unused)
        });
        label.set_text(&value);
        let about = unused.as_ref().map(|reason| format!("{value}\n{reason}"));
        let about = about.or((!value.is_empty()).then_some(value));
        label.set_tooltip_text(about.as_deref());
        if let Some(reason) = unused {
            label.add_css_class("dim-label");
            label.update_property(&[gtk::accessible::Property::Description(&reason)]);
        } else {
            label.remove_css_class("dim-label");
            label.reset_property(gtk::AccessibleProperty::Description);
        }
    }
}

/// Why the tag does not have its value from a field in which the sample has one.
fn unused(field: Field, fields: &[Stored], position: usize) -> Option<String> {
    let found = &fields[position];
    // Data such as pictures has no value that could count.
    let valued = field.has_text_column() || field.companion_of().is_some();
    if found.shown || found.values.is_empty() || !valued {
        return None;
    }
    let kind = found.key.location.title();
    Some(if !found.key.usage.reads() {
        let usage = found.key.usage.title();
        // Translators: {usage} is a choice of what the app does with a field, such as Ignore.
        tr!("Not used: this field is on {usage}.", usage)
    } else if !found.usage.reads() {
        let usage = found.usage.title();
        tr!(
            // Translators: Metadata in Files is a group of the settings. {usage} is a choice there,
            // such as Ignore, and {kind} a kind of metadata, such as ID3v2.
            "Not used: Metadata in Files has {usage} for {kind}.",
            usage,
            kind
        )
    } else if let Some(source) = fields.iter().find(|field| field.shown) {
        let (field, kind) = (field_name(&source.key), source.key.location.title());
        tr!(
            // Translators: {field} is a technical name, {kind} a kind of metadata, such as ID3v2.
            "Not used: the tag has the value of {field} ({kind}).",
            field,
            kind
        )
    } else {
        tr!("Not used: the tag cannot have this value.").to_owned()
    })
}

/// What the app does with a field by default. It is gray if the user chose something else.
fn usual(key: &NativeKey, field: Field) -> gtk::Label {
    let usual = key.usual(field).map(Use::title);
    let label = gtk::Label::builder()
        .label(usual.unwrap_or("–"))
        .xalign(0.0)
        .build();
    if !key.default {
        label.add_css_class("dim-label");
    }
    let about = usual.map_or_else(
        || tr!("No default, as you added this field").to_owned(),
        // Translators: {usage} is what the app does with a field, such as Ignore.
        |usage| tr!("Default: {usage}", usage),
    );
    label.update_property(&[gtk::accessible::Property::Label(&about)]);
    label
}

/// What the choice of a use is called, or that to leave it to the app.
pub(in crate::ui) fn use_title(usage: Option<Use>) -> &'static str {
    usage.map_or_else(|| translation::find(DEFAULT), Use::title)
}

fn field_name(key: &NativeKey) -> String {
    if key.location.is_matroska() && key.holds_picture() {
        Field::Pictures.display_name().to_owned()
    } else if let Some(id) = key.empty_owner() {
        tr!(
            // Translators: A field in files that can say which program it belongs to, but does not.
            "{field} (no owner)",
            field = id
        )
    } else if key.catch_all() {
        tr!(
            // Translators: The fields of all programs (owners) that are not listed by themselves.
            "{field} (any other)",
            field = key.name
        )
    } else {
        printable(&key.name)
    }
}

/// Values in one line.
fn text(values: &[String]) -> String {
    printable(&values.join(SEPARATOR))
}

/// What a use means for a field, or for all of a kind of metadata.
pub(in crate::ui) fn about_use(usage: Use) -> String {
    let title = usage.title();
    match usage {
        Use::Write => tr!(
            // Translators: {usage} is Read and write. "There" and "it" mean a field in files.
            "{usage}: a save stores the value there, and adds it if it is missing.",
            usage = title
        ),
        Use::Update => tr!(
            // Translators: {usage} is Read and update.
            "{usage}: a save stores the value there if the file has it.",
            usage = title
        ),
        Use::Read => tr!(
            // Translators: {usage} is Read only.
            "{usage}: a save leaves it as it is.",
            usage = title
        ),
        Use::Take => tr!(
            // Translators: {usage} is Read and remove.
            "{usage}: a save takes it out of the file, but its value stays in the tag.",
            usage = title
        ),
        Use::Remove => tr!(
            // Translators: {usage} is Remove.
            "{usage}: a save deletes it, and its value does not count.",
            usage = title
        ),
        Use::Ignore => tr!(
            // Translators: {usage} is Ignore.
            "{usage}: the app does nothing with it.",
            usage = title
        ),
    }
}

/// What **Read and write** means for pictures.
fn writes_pictures() -> String {
    tr!(
        // Translators: {usage} is Read and write. "There" means a field in files.
        "{usage}: a save stores the pictures there that you add, replace or describe, and removes \
         those that you remove. It leaves all others as they are.",
        usage = Use::Write.title()
    )
}

/// Only the text that the app supplies is in the link.
fn subtrack_formats() -> String {
    let formats = tr!(
        "The app reads CUE sheets and XML lists like those in H2_SUBTRACKS. Only Remove takes \
         out a field it cannot read."
    );
    let link = tr!("Ask for another format on GitHub with an example file");
    let url = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new");
    let formats = glib::markup_escape_text(formats);
    let link = glib::markup_escape_text(link);
    format!("{formats}\n<a href=\"{url}\">{link}</a>")
}

/// What **Read and remove** means for a list of subtracks.
fn moves_subtracks() -> String {
    tr!(
        // Translators: {usage} is Read and remove. "It" means a field in files that lists subtracks.
        "{usage}: a save stores its subtracks in another place, and takes it out of the file.",
        usage = Use::Take.title()
    )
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
    let shown = if field == Field::Pictures {
        tr!("The tag has the pictures of all these fields.")
    } else if field == Field::Subtracks {
        tr!(
            "The app uses the first list it finds. It checks the CUE file beside the recording, \
             CUESHEET, chapters and H2_SUBTRACKS, then the fields you add, in order."
        )
    } else if field.split().is_some() {
        tr!("Each list uses the first field with a value.")
    } else {
        tr!("The tag shows the first field with a value.")
    };
    let used = |usage: &Use| keys.iter().any(|key| key.usage == *usage);
    let mut rule = vec![shown.to_owned()];
    if keys.iter().any(|key| key.default) {
        rule.push(tr!(
            // Translators: {usage} is Default.
            "{usage}: the app does what the last column says, also after an update that changes it.",
            usage = translation::find(DEFAULT)
        ));
    }
    rule.extend(
        Use::ALL
            .into_iter()
            .filter(used)
            .map(|usage| match (field, usage) {
                // Nothing else is written there, such as to keep several fields in step.
                (Field::Pictures, Use::Write) => writes_pictures(),
                (Field::Subtracks, Use::Take) => moves_subtracks(),
                _ => about_use(usage),
            }),
    );
    if keys.iter().any(|key| key.catch_all()) {
        rule.push(
            // Translators: “Any other” is in the name of a field, such as PRIV (any other). An
            // owner is the program that a field belongs to.
            tr!("“Any other” applies only to owners that no tag lists separately.").to_owned(),
        );
    }
    if field != Field::Pictures && keys.iter().any(|key| key.is_binary()) {
        rule.push(tr!("Choose Ignore to keep binary data or Remove to delete it.").to_owned());
    }
    if replaces {
        rule.push(
            tr!("Saving will change a field of the sample file to the value that is shown.")
                .to_owned(),
        );
    }
    if field == Field::Pictures {
        rule.push(
            tr!(
                // Translators: Pictures is the name of a tag.
                "In Matroska and WebM files, only Pictures decides what happens to attached \
                 pictures."
            )
            .into(),
        );
    }
    let Some(format) = format else {
        if field == Field::Pictures {
            return rule.join("\n");
        }
        rule.push(
            // Translators: Metadata in Files is a group of the settings.
            tr!("What Metadata in Files has for a kind of metadata comes first.").into(),
        );
        return rule.join("\n");
    };
    let chosen = |location: &Location| custom.rules().of(format, *location);
    let mut first = Vec::new();
    for usage in Use::ALL {
        let locations = Location::ALL.into_iter().filter(|location| {
            if field == Field::Pictures && location.is_matroska() {
                return false;
            }
            let mut keys = keys.iter().filter(|key| key.location == *location);
            // This limits only a field that a save adds to files.
            let limits = |key: &&NativeKey| usage != Use::Update || key.usage == Use::Write;
            usage != Use::Write && chosen(location) == usage && keys.any(limits)
        });
        let locations: Vec<_> = locations.map(Location::title).collect();
        if !locations.is_empty() {
            first.push(format!("{} ({})", usage.title(), locations.join(", ")));
        }
    }
    if !first.is_empty() {
        rule.push(tr!(
            // Translators: Metadata in Files is a group of the settings. {choices} are the choices
            // there, such as: Read only (ID3v1, Lyrics3), Ignore (APEv2)
            "Metadata in Files comes first: {choices}.",
            choices = first.join(", ")
        ));
    }
    rule.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_that_does_not_count_has_a_reason() {
        use media_organizer::tags::TagKind;

        let items = [("ISRCNO", "CN-041"), ("ISRC", "41"), ("ISRC CODE", "4")];
        let sample = Sample {
            path: "a.flac".into(),
            format: Format::Flac,
            tags: [
                (TagKind::Vorbis, items.into_iter().collect()),
                (TagKind::Ape, [("ISRC", "APE")].into_iter().collect()),
            ]
            .into_iter()
            .collect(),
        };
        let mut custom = Custom::default();
        let field = Field::Isrc;
        for key in ["ISRCNO", "ISRC CODE"] {
            let key = NativeKey::new(Location::Vorbis, key);
            custom.add_key(field, &key).unwrap();
        }
        let mut rules = custom.rules().clone();
        rules.choose_foreign(Use::Ignore);
        custom.set_rules(rules);
        let reason = |custom: &Custom, location, name: &str| {
            let found = sample.found(field, custom);
            let key = NativeKey::new(location, name);
            let position = found.iter().position(|found| found.key.same(&key));
            unused(field, &found, position.unwrap())
        };
        let vorbis = Location::Vorbis;
        assert_eq!(reason(&custom, vorbis, "ISRC"), None);
        let other = "Not used: the tag has the value of ISRC (Vorbis comment).";
        assert_eq!(reason(&custom, vorbis, "ISRCNO").as_deref(), Some(other));
        let kind = "Not used: Metadata in Files has Ignore for APEv2.";
        let ape = reason(&custom, Location::Ape, "ISRC");
        assert_eq!(ape.as_deref(), Some(kind));
        assert_eq!(reason(&custom, Location::Id3, "TSRC"), None, "it is empty");
        let keys = custom.keys(field).cloned();
        let keys = keys.map(|key| key.with(Use::Remove)).collect();
        custom.choose(field, Some(keys));
        let own = "Not used: this field is on Remove.";
        assert_eq!(reason(&custom, vorbis, "ISRC").as_deref(), Some(own));
    }

    #[test]
    fn the_rule_says_what_a_save_does_with_the_listed_fields() {
        let custom = Custom::default();
        let rule = |keys: &[&NativeKey], format| rule(Field::Label, format, keys, &custom, false);
        let [write, update, read] = ["Read and write: ", "Read and update: ", "Read only: "];
        let first = "Metadata in Files comes first: ";
        let key = NativeKey::new(Location::Vorbis, "LABEL");
        let other = key.clone().with(Use::Update);
        let only_read = NativeKey::new(Location::Lyrics3, "INF");
        let text = rule(&[&key, &other], Some(Format::Flac));
        assert!(text.contains(write) && text.contains(update));
        assert!(!text.contains(read) && !text.contains(first));
        let text = rule(&[&key, &only_read], Some(Format::Mp3));
        assert!(text.contains(write) && text.contains(read) && !text.contains(update));
        assert!(text.contains(&format!("{first}Read only (Vorbis comment, Lyrics3).")));
        let [ape, legacy] = [Location::Ape, Location::Id3v1].map(|at| NativeKey::new(at, "Title"));
        let text = rule(&[&ape, &legacy, &only_read], Some(Format::Mp3));
        let limited = "Read and update (APEv2, ID3v1), Read only (Lyrics3).";
        assert!(text.contains(&format!("{first}{limited}")), "{text}");
        let text = rule(&[&ape.with(Use::Update)], Some(Format::Mp3));
        assert!(!text.contains(first), "{text}");
        assert_eq!(rule(&[], None), "");
    }

    #[test]
    fn the_rule_for_pictures_says_that_others_stay() {
        let custom = Custom::default();
        let keys: Vec<_> = custom.keys(Field::Pictures).collect();
        let vorbis = |key: &&NativeKey| key.location == Location::Vorbis;
        let vorbis: Vec<_> = keys.iter().copied().filter(vorbis).collect();
        let text = rule(Field::Pictures, Some(Format::Flac), &vorbis, &custom, false);
        assert!(text.contains(&writes_pictures()), "{text}");
        assert!(!text.contains(&about_use(Use::Write)), "{text}");
        assert!(text.contains(&about_use(Use::Ignore)), "{text}");
        assert!(text.starts_with("The tag has the pictures of all these fields."));
        assert!(!text.contains("binary data"), "{text}");
    }

    #[test]
    fn the_rule_for_subtracks_says_which_list_counts() {
        let custom = Custom::default();
        let keys: Vec<_> = custom.keys(Field::Subtracks).collect();
        let text = rule(Field::Subtracks, None, &keys, &custom, false);
        assert!(
            text.starts_with("The app uses the first list it finds"),
            "{text}"
        );
        assert!(text.contains(&about_use(Use::Update)), "{text}");
        let keys = keys.into_iter().map(|key| key.clone().with(Use::Take));
        let keys: Vec<_> = keys.collect();
        let keys: Vec<_> = keys.iter().collect();
        let text = rule(Field::Subtracks, None, &keys, &custom, false);
        assert!(text.contains(&moves_subtracks()), "{text}");
        assert!(!text.contains(&about_use(Use::Take)), "{text}");
    }
}
