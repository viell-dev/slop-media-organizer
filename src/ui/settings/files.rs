//! The page about what the names of files and folders do not have when the app writes them.

use std::{cell::Cell, rc::Rc};

use gtk::{
    accessible::{Property, Relation},
    glib,
    prelude::*,
};
use media_organizer::{
    folder::names::visible,
    rename::{Found, Replacement, Replacements},
    tr, tr_in, tr_mark, translation,
};

use super::{
    dialog::{Category, Draft, Page, heading, note},
    lists,
};
use crate::ui::{TRAILING, check_list, dialog::shorten, key_file, remove_rows, spaces};

/// The part of the settings file with what is replaced.
const GROUP: &str = "Renaming Files";
/// Where it has that: for each its state, kind, text and replacement, one after the other.
const REPLACEMENTS: &str = "replacements";
const ON: &str = "on";
const OFF: &str = "off";

/// What is no text of its own, with the names in the settings file and on the page.
const OTHERS: [(Found, &str, &str); 4] = [
    (
        Found::Control,
        "control",
        tr_mark!("Line breaks and the like"),
    ),
    (
        Found::FirstStop,
        "first-stop",
        tr_mark!("Period at the start"),
    ),
    (
        Found::LastStop,
        "last-stop",
        tr_mark!("Period at the end of a folder"),
    ),
    (
        Found::Device,
        "device",
        tr_mark!("Names of devices, such as CON"),
    ),
];

/// The name of a text in the settings file.
const TEXT: &str = "text";

const LIST_HEIGHT: i32 = 330;

pub(super) fn load(file: &glib::KeyFile) -> Replacements {
    let Some(texts) = key_file::texts(file, GROUP, REPLACEMENTS) else {
        return Replacements::default();
    };
    let all = texts.as_chunks().0.iter().filter_map(replacement);
    Replacements(all.collect()).complete()
}

/// The replacement of four texts. One of a kind that a later version added is passed over.
fn replacement([state, kind, text, with]: &[String; 4]) -> Option<Replacement> {
    let found = if kind == TEXT {
        Found::Text(text.clone())
    } else {
        let mut others = OTHERS.into_iter();
        others.find(|(_, key, _)| key == kind)?.0
    };
    Some(Replacement {
        on: state != OFF,
        found,
        with: with.clone(),
    })
}

pub(super) fn store(replacements: &Replacements, file: &glib::KeyFile) {
    let texts = replacements.0.iter().flat_map(|one| {
        let (kind, text) = match &one.found {
            Found::Text(text) => (TEXT, text.as_str()),
            other => (other_names(other).0, ""),
        };
        [if one.on { ON } else { OFF }, kind, text, &one.with]
    });
    key_file::set_texts(file, GROUP, REPLACEMENTS, texts);
}

/// The names of something that is no text.
fn other_names(found: &Found) -> (&'static str, &'static str) {
    let other = OTHERS.iter().find(|(other, ..)| other == found);
    let (_, key, name) = other.expect("every kind is there");
    (key, name)
}

/// What is replaced, as it is listed.
fn name(found: &Found) -> String {
    match found {
        Found::Text(text) if text.is_empty() => tr!("(empty)").to_owned(),
        Found::Text(text) => visible(text),
        other => translation::find(other_names(other).1).to_owned(),
    }
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let title = heading(tr!("Replacements"));
    content.append(&title);
    content.append(&note(tr!(
        "Tags can have characters that the names of files and folders cannot have on every \
         system. Those with a check mark are replaced when you rename files. Turn off what your \
         systems allow, change what takes its place, or add texts of your own."
    )));
    let list = Table::new(draft, &title);
    let table = gtk::Box::new(gtk::Orientation::Vertical, 4);
    table.append(&list.columns.heading());
    table.append(&lists::frame(&list.list, LIST_HEIGHT));
    content.append(&table);
    content.append(&lists::buttons(
        &list,
        [
            tr!("Add a text to replace to the end of the list"),
            tr!("Remove the selected text to replace"),
        ],
        Table::add,
        Table::remove,
    ));
    if let Some(remove) = content
        .last_child()
        .and_then(|buttons| buttons.last_child())
    {
        list.remove.set(Some(&remove));
    }
    content.append(&list.fields);
    content.append(&note(tr!(
        "Spaces at the start and the end of a name are always removed, and a name that is too \
         long for its drive is cut off before the extension."
    )));
    Page {
        category: Category::Tagging,
        key: "renaming",
        name: tr!("Renaming Files"),
        content,
        show: Box::new(move || list.fill(0)),
        reset: Box::new(|settings| settings.replacements = Replacements::default()),
    }
}

/// Keeps the columns of the list as wide as each other.
struct Columns([gtk::SizeGroup; 3]);

impl Columns {
    fn new() -> Self {
        Self([(); 3].map(|()| gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal)))
    }

    fn heading(&self) -> gtk::Box {
        let row = gtk::Box::builder()
            .spacing(12)
            .margin_start(8)
            // As in the list, which has space for a scrollbar.
            .margin_end(TRAILING + 4)
            .build();
        let names = [
            // Translators: The heading of the texts that are replaced in the names of files.
            tr_in!("heading", "Replace"),
            // Translators: The heading of the texts that take their place.
            tr_in!("heading", "With"),
            // Translators: The heading of the systems, such as Windows, that do not allow a text.
            tr_in!("heading", "Not allowed on"),
        ];
        for (group, name) in self.0.iter().zip(names) {
            let label = gtk::Label::builder()
                .label(name)
                .xalign(0.0)
                .hexpand(row.first_child().is_none())
                .css_classes(["dim-label"])
                .build();
            group.add_widget(&label);
            row.append(&label);
        }
        row
    }
}

/// The list of replacements, and the fields below it for the selected one.
struct Table {
    draft: Rc<Draft>,
    list: gtk::ListBox,
    columns: Columns,
    fields: gtk::Grid,
    text: gtk::Entry,
    with: gtk::Entry,
    remove: glib::WeakRef<gtk::Widget>,
    /// Whether the fields are being filled, which is no edit.
    filling: Cell<bool>,
}

impl Table {
    fn new(draft: &Rc<Draft>, title: &gtk::Label) -> Rc<Self> {
        let list = check_list::new();
        list.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        let fields = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let (text, with) = (spaces::entry(), spaces::entry());
        // Translators: A text is replaced with nothing.
        with.set_placeholder_text(Some(tr!("Nothing")));
        lists::field(&fields, 0, tr!("Re_place"), &text);
        lists::field(&fields, 1, tr!("_With"), &with);
        let list = Rc::new(Self {
            draft: Rc::clone(draft),
            list,
            columns: Columns::new(),
            fields,
            text,
            with,
            remove: glib::WeakRef::new(),
            filling: Cell::new(false),
        });
        list.list.connect_row_selected(glib::clone!(
            #[weak]
            list,
            move |_, row| list.show_fields(row)
        ));
        for entry in [&list.text, &list.with] {
            entry.connect_changed(glib::clone!(
                #[weak]
                list,
                move |_| list.edited()
            ));
        }
        list
    }

    fn fill(self: &Rc<Self>, selected: usize) {
        remove_rows(&self.list);
        let all = self.draft.read(|settings| settings.replacements.0.clone());
        for one in &all {
            self.list.append(&self.row(one));
        }
        let row = lists::select(&self.list, selected, all.len());
        self.show_fields(row.as_ref());
    }

    fn row(self: &Rc<Self>, one: &Replacement) -> gtk::ListBoxRow {
        let label = gtk::Label::new(None);
        let (first, check) = check_list::content(&label, one.on || one.is_needed());
        check.set_sensitive(!one.is_needed());
        let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        content.append(&first);
        for _ in 0..2 {
            let label = gtk::Label::builder().xalign(0.0).build();
            shorten(&label);
            content.append(&label);
        }
        let mut cell = content.first_child();
        for group in &self.columns.0 {
            if let Some(widget) = &cell {
                group.add_widget(widget);
                cell = widget.next_sibling();
            }
        }
        let row = gtk::ListBoxRow::builder().child(&content).build();
        describe(&row, one);
        check.connect_toggled(glib::clone!(
            #[weak(rename_to = list)]
            self,
            #[weak]
            row,
            move |check| list.change(&row, |one| one.on = check.is_active())
        ));
        row
    }

    fn change(&self, row: &gtk::ListBoxRow, change: impl FnOnce(&mut Replacement)) {
        let Ok(index) = usize::try_from(row.index()) else {
            return;
        };
        self.draft.change(|settings| {
            if let Some(one) = settings.replacements.0.get_mut(index) {
                change(one);
                describe(row, one);
            }
        });
    }

    fn show_fields(&self, row: Option<&gtk::ListBoxRow>) {
        let index = row.and_then(|row| usize::try_from(row.index()).ok());
        let one = index.and_then(|index| {
            self.draft
                .read(|settings| settings.replacements.0.get(index).cloned())
        });
        let own = index.is_some_and(is_own);
        self.fields.set_sensitive(one.is_some());
        self.text.set_sensitive(own);
        if let Some(remove) = self.remove.upgrade() {
            remove.set_sensitive(own);
        }
        self.filling.set(true);
        let text = one
            .as_ref()
            .map_or_else(String::new, |one| match &one.found {
                Found::Text(text) => text.clone(),
                other => name(other),
            });
        self.text.set_text(&text);
        self.with.set_text(one.as_ref().map_or("", |one| &one.with));
        self.filling.set(false);
    }

    /// Take what is in the fields.
    fn edited(&self) {
        let Some(row) = self.list.selected_row().filter(|_| !self.filling.get()) else {
            return;
        };
        let own = usize::try_from(row.index()).is_ok_and(is_own);
        self.change(&row, |one| {
            if own {
                one.found = Found::Text(self.text.text().into());
            }
            one.with = self.with.text().into();
        });
    }

    fn add(self: &Rc<Self>) {
        self.draft.change(|settings| {
            settings.replacements.0.push(Replacement {
                on: true,
                found: Found::Text(String::new()),
                with: "_".to_owned(),
            });
        });
        self.fill(usize::MAX);
        self.text.grab_focus();
    }

    fn remove(self: &Rc<Self>) {
        let selected = self.list.selected_row();
        let index = selected.and_then(|row| usize::try_from(row.index()).ok());
        let Some(index) = index.filter(|index| is_own(*index)) else {
            return;
        };
        self.draft.change(|settings| {
            settings.replacements.0.remove(index);
        });
        self.fill(index);
    }
}

/// Whether the user has added the replacement at this place. The others come first.
fn is_own(index: usize) -> bool {
    index >= Replacements::default().0.len()
}

/// Say in a row what is replaced.
fn describe(row: &gtk::ListBoxRow, one: &Replacement) {
    let with = match one.with.as_str() {
        // Translators: A text is replaced with nothing.
        "" => tr!("(nothing)").to_owned(),
        with => visible(with),
    };
    let own = if one.is_own() {
        // Translators: A replacement that the user added. The others name a system here.
        tr_in!("replacement", "Your own")
    } else {
        one.systems()
    };
    let texts = [name(&one.found), with, own.to_owned()];
    let first = row.child().and_then(|content| content.first_child());
    let label = first.as_ref().and_then(WidgetExt::last_child);
    let mut cell = first;
    let mut labels = vec![label];
    while let Some(next) = cell.and_then(|cell| cell.next_sibling()) {
        labels.push(Some(next.clone()));
        cell = Some(next);
    }
    for (label, text) in labels.into_iter().zip(&texts) {
        if let Some(label) = label.and_downcast::<gtk::Label>() {
            label.set_text(text);
        }
    }
    let [text, with, systems] = &texts;
    let about = tr!(
        // Translators: For screen readers. {text} is replaced in the names of files. {systems} says
        // which systems do not allow it, or that the user added this.
        "Replace {text} with {with}, {systems}",
        text,
        with,
        systems
    );
    row.update_property(&[Property::Label(&about)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacements_are_kept_and_complete() {
        let one = |text: &str, with: &str| Replacement {
            on: true,
            found: Found::Text(text.to_owned()),
            with: with.to_owned(),
        };
        let mut replacements = Replacements::default();
        let first_stop = |one: &&mut Replacement| one.found == Found::FirstStop;
        replacements.0.iter_mut().find(first_stop).unwrap().on = false;
        replacements.0[4].with = "？".to_owned();
        replacements.0.push(one(" ; ", ""));
        let file = glib::KeyFile::new();
        assert_eq!(load(&file), Replacements::default());
        store(&replacements, &file);
        assert_eq!(load(&file), replacements);

        // Those without a text or with one that is there already are gone the next time, and those
        // that everyone has cannot be missing.
        let mut untidy = replacements.clone();
        untidy.0.extend([one(" ; ", "x"), one("", "x")]);
        untidy.0.remove(0);
        store(&untidy, &file);
        assert_eq!(load(&file), replacements);

        // One of a kind that a later version adds is passed over.
        file.set_value(GROUP, REPLACEMENTS, "on;pattern;a+;b;off;text;:;-;");
        let colon = |replacements: Replacements| {
            let mut all = replacements.0.into_iter();
            all.find(|one| one.found == Found::Text(":".to_owned()))
        };
        let expected = Replacement {
            // Windows cannot do without it.
            on: cfg!(windows),
            ..one(":", "-")
        };
        assert_eq!(colon(load(&file)), Some(expected));
        assert_eq!(load(&file).0.len(), Replacements::default().0.len());
    }
}
