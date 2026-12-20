//! The page about how the tag editor splits a text with several artists.

use std::{cell::Cell, rc::Rc};

use gtk::{
    accessible::{Property, Relation},
    glib, pango,
    prelude::*,
};
use slop_media_organizer::folder::{
    names::visible,
    splitting::{Joiner, Rules, WholeNames},
};

use super::{
    Settings,
    dialog::{Draft, Page, heading, note},
    flag,
};
use crate::ui::{key_file, remove_rows, spaces};

/// The part of the settings file with these rules.
const GROUP: &str = "Multiple Artists";
const REPLACE: &str = "replace-joiners";
/// Where it has the joiners that differ from those of the app: for each its text, replacement and
/// whether it is in sort orders, one after the other.
const JOINERS: &str = "joiners";
/// Where it has those of the app that the user has removed.
const WITHOUT_JOINERS: &str = "removed-joiners";
/// Where it has the names that the user has added to those that stay whole.
const NAMES: &str = "never-split";
/// Where it has those of the app that the user has removed.
const WITHOUT_NAMES: &str = "removed-never-split";
const YES: &str = "yes";
const NO: &str = "no";

/// The heights of the two lists.
const JOINERS_HEIGHT: i32 = 190;
const NAMES_HEIGHT: i32 = 160;

pub(super) fn load(file: &glib::KeyFile) -> Rules {
    let texts = |key| key_file::texts(file, GROUP, key).unwrap_or_default();
    let mut rules = Rules::default();
    for text in texts(WITHOUT_JOINERS) {
        rules.joiners.retain(|joiner| !joiner.is_like(&text));
    }
    for [text, replacement, in_sort_orders] in texts(JOINERS).as_chunks().0 {
        let changed = Joiner {
            text: text.clone(),
            replacement: replacement.clone(),
            in_sort_orders: in_sort_orders != NO,
        };
        let mut joiners = rules.joiners.iter_mut();
        match joiners.find(|joiner| joiner.is_like(text)) {
            Some(joiner) => *joiner = changed,
            None => rules.joiners.push(changed),
        }
    }
    rules.replace = flag(file, (GROUP, REPLACE)).unwrap_or(rules.replace);
    rules.whole = WholeNames::new(&texts(NAMES), &texts(WITHOUT_NAMES));
    rules
}

pub(super) fn store(rules: &Rules, file: &glib::KeyFile) {
    let usual = Rules::default().joiners;
    let changed = rules.joiners.iter();
    let changed = changed.filter(|joiner| !usual.contains(joiner));
    let changed = changed.flat_map(|joiner| {
        let in_sort_orders = if joiner.in_sort_orders { YES } else { NO };
        [&*joiner.text, &joiner.replacement, in_sort_orders]
    });
    let set = |key, texts: &mut dyn Iterator<Item = &str>| {
        key_file::set_texts(file, GROUP, key, texts);
    };
    set(JOINERS, &mut { changed });
    let removed = usual.iter().map(|joiner| &*joiner.text);
    let there = |text: &&str| rules.joiners.iter().any(|joiner| joiner.is_like(text));
    set(WITHOUT_JOINERS, &mut removed.filter(|text| !there(text)));
    set(NAMES, &mut rules.whole.added());
    set(WITHOUT_NAMES, &mut rules.whole.removed());
    file.set_boolean(GROUP, REPLACE, rules.replace);
}

/// The rules without joiners that have no text or the same one as another.
pub(super) fn tidy(rules: &Rules) -> Rules {
    let mut tidy = rules.clone();
    tidy.joiners.clear();
    for joiner in &rules.joiners {
        let known = tidy.joiners.iter().any(|other| other.is_like(&joiner.text));
        if !known && !joiner.text.is_empty() {
            tidy.joiners.push(joiner.clone());
        }
    }
    tidy
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = heading("Joiners");
    content.append(&title);
    content.append(&note(
        "The tag editor can split the artists of a song, such as A feat. B, where it finds one of \
         these texts between two names. Their letter case does not matter, but their spaces do, \
         which are shown as ␣. Of two that fit, the longer one counts. Sort orders are only split \
         where the artists are.",
    ));
    let joiners = Joiners::new(draft, &title);
    content.append(&joiners.table());
    content.append(&joiners.buttons());
    content.append(&joiners.fields);
    let replace = gtk::CheckButton::with_mnemonic("Replace _joiners when splitting");
    let about = note(
        "A split then writes the replacements into the tag. Otherwise the tag keeps its text. The \
         dialog that splits a single tag can choose differently.",
    );
    about.set_margin_start(24);
    replace.update_relation(&[Relation::DescribedBy(&[about.upcast_ref()])]);
    replace.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |replace| draft.change(|settings| settings.splitting.replace = replace.is_active())
    ));
    let option = gtk::Box::new(gtk::Orientation::Vertical, 2);
    option.append(&replace);
    option.append(&about);
    content.append(&option);

    let title = heading("Never split");
    title.set_margin_top(6);
    content.append(&title);
    content.append(&note(
        "These names stay whole, also where they are in a longer text. Many come with the \
         program. One that you remove does not come back with an update.",
    ));
    let names = Names::new(draft, &title);
    content.append(&names.list());
    content.append(&names.controls);

    let show = glib::clone!(
        #[weak]
        draft,
        move || {
            joiners.fill(0);
            names.fill();
            replace.set_active(draft.read(|settings| settings.splitting.replace));
        }
    );
    Page {
        category: "Tagging",
        name: "Multiple Artists",
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.splitting = Settings::default().splitting),
    }
}

/// The list of joiners, and the fields below it for the selected one.
struct Joiners {
    draft: Rc<Draft>,
    list: gtk::ListBox,
    /// The check buttons with the title above them, which are equally wide.
    last_column: gtk::SizeGroup,
    fields: gtk::Grid,
    text: gtk::Entry,
    replacement: gtk::Entry,
    /// Whether the fields are being filled, which is no edit.
    filling: Cell<bool>,
}

impl Joiners {
    fn new(draft: &Rc<Draft>, title: &gtk::Label) -> Rc<Self> {
        let list = gtk::ListBox::builder()
            // A click selects a row. Its check button, Enter and Space turn the last column on or
            // off.
            .activate_on_single_click(false)
            .build();
        list.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        list.set_placeholder(Some(&note("No joiners")));
        list.connect_row_activated(|_, row| {
            if let Some(Columns { check, .. }) = Columns::of(row) {
                check.set_active(!check.is_active());
            }
        });
        let fields = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let entry = |row, name| {
            let entry = spaces::entry();
            let label = gtk::Label::builder()
                .label(name)
                .use_underline(true)
                .mnemonic_widget(&entry)
                .xalign(0.0)
                .build();
            fields.attach(&label, 0, row, 1, 1);
            fields.attach(&entry, 1, row, 1, 1);
            entry
        };
        let text = entry(0, "J_oiner");
        let replacement = entry(1, "Replace _with");
        replacement.set_placeholder_text(Some("It stays as it is"));
        let joiners = Rc::new(Self {
            draft: Rc::clone(draft),
            list,
            last_column: gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal),
            fields,
            text,
            replacement,
            filling: Cell::new(false),
        });
        joiners.list.connect_row_selected(glib::clone!(
            #[weak]
            joiners,
            move |_, row| joiners.show_fields(row)
        ));
        for entry in [&joiners.text, &joiners.replacement] {
            entry.connect_changed(glib::clone!(
                #[weak]
                joiners,
                move |_| joiners.edited()
            ));
        }
        joiners
    }

    /// The list with the titles of its columns above it.
    fn table(&self) -> gtk::Box {
        let titles = Columns::new();
        for (label, title) in [
            (&titles.text, "Joiner"),
            (&titles.replacement, "Replace with"),
        ] {
            label.set_attributes(None);
            label.set_text(title);
        }
        titles.row.remove(&titles.check);
        let last = gtk::Label::new(Some("In sort orders"));
        self.last_column.add_widget(&last);
        titles.row.append(&last);
        titles.row.add_css_class("heading");
        let table = gtk::Box::new(gtk::Orientation::Vertical, 3);
        table.append(&titles.row);
        table.append(
            &gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .height_request(JOINERS_HEIGHT)
                .has_frame(true)
                .child(&self.list)
                .build(),
        );
        table
    }

    /// The buttons that add and remove joiners.
    fn buttons(self: &Rc<Self>) -> gtk::Box {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let add = gtk::Button::builder()
            .label("Add")
            .tooltip_text("Add a joiner to the end of the list")
            .build();
        add.connect_clicked(glib::clone!(
            #[weak(rename_to = joiners)]
            self,
            move |_| joiners.add()
        ));
        let remove = gtk::Button::builder()
            .label("Remove")
            .tooltip_text("Remove the selected joiner")
            .build();
        remove.connect_clicked(glib::clone!(
            #[weak(rename_to = joiners)]
            self,
            move |_| joiners.remove()
        ));
        row.append(&add);
        row.append(&remove);
        row
    }

    /// List the joiners, replacing any rows, and select one.
    fn fill(self: &Rc<Self>, selected: usize) {
        remove_rows(&self.list);
        let joiners = self
            .draft
            .read(|settings| settings.splitting.joiners.clone());
        for joiner in &joiners {
            self.list.append(&self.row(joiner));
        }
        let last = joiners.len().checked_sub(1);
        let selected = last.and_then(|last| i32::try_from(selected.min(last)).ok());
        let row = selected.and_then(|index| self.list.row_at_index(index));
        self.list.select_row(row.as_ref());
        self.show_fields(row.as_ref());
    }

    fn row(self: &Rc<Self>, joiner: &Joiner) -> gtk::ListBoxRow {
        let columns = Columns::new();
        columns.check.set_active(joiner.in_sort_orders);
        self.last_column.add_widget(&columns.check);
        let row = gtk::ListBoxRow::builder().child(&columns.row).build();
        columns.describe(&row, joiner);
        columns.check.connect_toggled(glib::clone!(
            #[weak(rename_to = joiners)]
            self,
            #[weak]
            row,
            move |check| {
                joiners.change(&row, |joiner| joiner.in_sort_orders = check.is_active());
            }
        ));
        row
    }

    /// Change the joiner of a row.
    fn change(&self, row: &gtk::ListBoxRow, change: impl FnOnce(&mut Joiner)) {
        let Ok(index) = usize::try_from(row.index()) else {
            return;
        };
        self.draft.change(|settings| {
            if let Some(joiner) = settings.splitting.joiners.get_mut(index) {
                change(joiner);
                if let Some(columns) = Columns::of(row) {
                    columns.describe(row, joiner);
                }
            }
        });
    }

    fn show_fields(&self, row: Option<&gtk::ListBoxRow>) {
        let index = row.and_then(|row| usize::try_from(row.index()).ok());
        let joiner = index.and_then(|index| {
            self.draft
                .read(|settings| settings.splitting.joiners.get(index).cloned())
        });
        self.fields.set_sensitive(joiner.is_some());
        let joiner = joiner.unwrap_or_default();
        self.filling.set(true);
        self.text.set_text(&joiner.text);
        self.replacement.set_text(&joiner.replacement);
        self.filling.set(false);
    }

    /// Take what is in the fields.
    fn edited(&self) {
        let Some(row) = self.list.selected_row().filter(|_| !self.filling.get()) else {
            return;
        };
        self.change(&row, |joiner| {
            joiner.text = self.text.text().into();
            joiner.replacement = self.replacement.text().into();
        });
    }

    fn add(self: &Rc<Self>) {
        self.draft.change(|settings| {
            settings.splitting.joiners.push(Joiner {
                in_sort_orders: true,
                ..Joiner::default()
            });
        });
        self.fill(usize::MAX);
        self.text.grab_focus();
    }

    fn remove(self: &Rc<Self>) {
        let Some(row) = self.list.selected_row() else {
            return;
        };
        let index = usize::try_from(row.index()).expect("the row is in the list");
        self.draft.change(|settings| {
            settings.splitting.joiners.remove(index);
        });
        self.fill(index);
    }
}

/// The columns of a joiner.
struct Columns {
    row: gtk::Box,
    text: gtk::Label,
    replacement: gtk::Label,
    check: gtk::CheckButton,
}

impl Columns {
    fn new() -> Self {
        let label = || {
            gtk::Label::builder()
                .hexpand(true)
                // Both columns are equally wide, whatever they have.
                .width_chars(1)
                .max_width_chars(1)
                .xalign(0.0)
                .ellipsize(pango::EllipsizeMode::End)
                .attributes(&spaces::shown())
                .build()
        };
        let (text, replacement) = (label(), label());
        let check = gtk::CheckButton::builder()
            .halign(gtk::Align::Center)
            // The row has the focus and passes activation on.
            .focusable(false)
            .build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        row.append(&text);
        row.append(&replacement);
        row.append(&check);
        Self {
            row,
            text,
            replacement,
            check,
        }
    }

    fn of(row: &gtk::ListBoxRow) -> Option<Self> {
        let content = row.child().and_downcast::<gtk::Box>()?;
        let text = content.first_child().and_downcast::<gtk::Label>()?;
        let replacement = text.next_sibling().and_downcast::<gtk::Label>()?;
        Some(Self {
            check: replacement.next_sibling().and_downcast()?,
            row: content,
            text,
            replacement,
        })
    }

    /// Show a joiner, and say the same of its row.
    fn describe(&self, row: &gtk::ListBoxRow, joiner: &Joiner) {
        self.text.set_text(&joiner.text);
        self.replacement.set_text(&joiner.replacement);
        let mut about = visible(&joiner.text);
        if !joiner.replacement.is_empty() {
            about += ", replaced with ";
            about += &visible(&joiner.replacement);
        }
        about += if joiner.in_sort_orders {
            ", also in sort orders"
        } else {
            ", not in sort orders"
        };
        row.update_property(&[Property::Label(&about)]);
    }
}

/// The names that stay whole, with the field that finds and adds them.
struct Names {
    draft: Rc<Draft>,
    view: gtk::ListView,
    selection: gtk::MultiSelection,
    controls: gtk::Box,
    name: gtk::Entry,
    add: gtk::Button,
}

impl Names {
    fn new(draft: &Rc<Draft>, title: &gtk::Label) -> Rc<Self> {
        let selection = gtk::MultiSelection::new(None::<gtk::StringList>);
        let view = gtk::ListView::builder()
            .model(&selection)
            .factory(&lines())
            .build();
        view.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        let name = gtk::Entry::builder()
            .placeholder_text("Find or add a name")
            .hexpand(true)
            .build();
        name.update_property(&[Property::Label("Find or add a name")]);
        let add = gtk::Button::builder()
            .label("Add")
            .tooltip_text("Never split the name in the field (Enter)")
            .sensitive(false)
            .build();
        let remove = gtk::Button::builder()
            .label("Remove")
            .tooltip_text("Have the selected names be split like any other text")
            .sensitive(false)
            .build();
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        controls.append(&name);
        controls.append(&add);
        controls.append(&remove);
        let names = Rc::new(Self {
            draft: Rc::clone(draft),
            view,
            selection,
            controls,
            name,
            add,
        });
        names.selection.connect_selection_changed(glib::clone!(
            #[weak]
            remove,
            move |selection, _, _| remove.set_sensitive(!selection.selection().is_empty())
        ));
        names.selection.connect_items_changed(glib::clone!(
            #[weak]
            remove,
            move |selection, _, _, _| remove.set_sensitive(!selection.selection().is_empty())
        ));
        names.name.connect_changed(glib::clone!(
            #[weak]
            names,
            move |_| names.fill()
        ));
        names.name.connect_activate(glib::clone!(
            #[weak]
            names,
            move |_| names.add.emit_clicked()
        ));
        names.add.connect_clicked(glib::clone!(
            #[weak]
            names,
            move |_| names.add()
        ));
        remove.connect_clicked(glib::clone!(
            #[weak]
            names,
            move |_| names.remove()
        ));
        names
    }

    fn list(&self) -> gtk::ScrolledWindow {
        gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .height_request(NAMES_HEIGHT)
            .has_frame(true)
            .child(&self.view)
            .build()
    }

    /// List the names that have the text of the field in them.
    fn fill(&self) {
        let text = self.name.text();
        let text = text.trim();
        self.draft.read(|settings| {
            let names = &settings.splitting.whole;
            let model = gtk::StringList::new(&names.with(text));
            self.selection.set_model(Some(&model));
            let new = !text.is_empty() && !names.contains(text);
            self.add.set_sensitive(new);
        });
    }

    fn add(&self) {
        let name = self.name.text();
        self.draft
            .change(|settings| settings.splitting.whole.insert(&name));
        // All names show again, with the new one in view.
        self.name.set_text("");
        let name = name.trim();
        let mut listed = (0..self.selection.n_items()).filter_map(|index| {
            let item = self
                .selection
                .item(index)
                .and_downcast::<gtk::StringObject>();
            Some((index, item?.string()))
        });
        if let Some((index, _)) = listed.find(|(_, listed)| listed == name) {
            let flags = gtk::ListScrollFlags::SELECT;
            self.view.scroll_to(index, flags, None);
        }
    }

    fn remove(&self) {
        let selected = self.selection.selection();
        let selected = (0..selected.size()).filter_map(|nth| {
            let nth = u32::try_from(nth).ok()?;
            let item = self.selection.item(selected.nth(nth));
            Some(item.and_downcast::<gtk::StringObject>()?.string())
        });
        let selected: Vec<_> = selected.collect();
        self.draft.change(|settings| {
            for name in &selected {
                settings.splitting.whole.remove(name);
            }
        });
        self.fill();
    }
}

/// Build the lines of the list of names.
fn lines() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let label = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        item.set_child(Some(&label));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let name = item.item().and_downcast::<gtk::StringObject>();
        let label = item.child().and_downcast::<gtk::Label>();
        if let (Some(name), Some(label)) = (name, label) {
            label.set_text(&name.string());
        }
    });
    factory
}
