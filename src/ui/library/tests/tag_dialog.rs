//! The dialog that defines a tag, as the user sees and uses it.

use gtk::{AccessibleRelation, AccessibleState, gdk, prelude::*};
use slop_media_organizer::tags::{Location, Use};

use super::{button, opened, wait_for};
use crate::ui::{press_key, widgets};

pub(super) struct TagDialog {
    pub(super) window: gtk::Window,
    /// The entry for the name of a custom tag.
    pub(super) name: Option<gtk::Entry>,
    /// The entry for a further field.
    pub(super) key: gtk::Entry,
    /// Whether a standard tag has its built-in fields.
    pub(super) built_in: Option<gtk::CheckButton>,
    formats: gtk::DropDown,
    list: gtk::ListBox,
    others: gtk::ListBox,
}

impl TagDialog {
    #[track_caller]
    pub(super) fn opened(title: &str) -> Self {
        let window = opened(title);
        let mut entries = widgets::<gtk::Entry>(&window);
        let key = entries.pop().unwrap();
        let mut lists = widgets::<gtk::ListBox>(&window).into_iter();
        let formats = widgets::<gtk::DropDown>(&window).remove(0);
        for widget in [formats.upcast_ref::<gtk::Widget>(), key.upcast_ref()] {
            assert!(
                gtk::test_accessible_has_relation(widget, AccessibleRelation::LabelledBy),
                "it has a label"
            );
        }
        Self {
            name: entries.pop(),
            key,
            built_in: widgets(&window).pop(),
            formats,
            list: lists.next().unwrap(),
            others: lists.next().unwrap(),
            window,
        }
    }

    pub(super) fn format(&self) -> Location {
        Location::ALL[self.formats.selected() as usize]
    }

    pub(super) fn choose_format(&self, location: Location) {
        self.formats.set_selected(location as u32);
    }

    /// What the rows of a list say, without the use of each field.
    fn texts(list: &gtk::ListBox) -> Vec<String> {
        let rows = (0..).map_while(|index| list.row_at_index(index));
        rows.map(|row| {
            let labels = widgets::<gtk::Label>(&row).into_iter();
            let labels = labels.filter(WidgetExt::is_visible);
            let choice = gtk::DropDown::static_type();
            let labels = labels.filter(|label| label.ancestor(choice).is_none());
            let texts = labels.map(|label| label.text().to_string());
            let texts = texts.filter(|text| !text.is_empty());
            texts.collect::<Vec<_>>().join(" | ")
        })
        .collect()
    }

    /// The fields of the tag, with what the sample has there.
    pub(super) fn rows(&self) -> Vec<String> {
        Self::texts(&self.list)
    }

    /// The choice of each field's use.
    fn choices(&self) -> Vec<gtk::DropDown> {
        widgets(&self.list)
    }

    /// The use of each field.
    pub(super) fn uses(&self) -> Vec<Use> {
        let choices = self.choices().into_iter();
        choices
            .map(|choice| Use::ALL[choice.selected() as usize])
            .collect()
    }

    /// Choose another use for a field.
    pub(super) fn set_use(&self, index: usize, usage: Use) {
        let choice = &self.choices()[index];
        assert!(gtk::test_accessible_has_property(
            choice,
            gtk::AccessibleProperty::Label
        ));
        let place = Use::ALL.iter().position(|other| *other == usage).unwrap();
        choice.set_selected(u32::try_from(place).unwrap());
    }

    /// The other fields of the sample.
    pub(super) fn others(&self) -> Vec<String> {
        Self::texts(&self.others)
    }

    /// The fields of the tag in a format.
    pub(super) fn keys(&self, location: Location) -> Vec<String> {
        self.choose_format(location);
        let key = |row: String| row.split(" | ").next().unwrap().to_owned();
        self.rows().into_iter().map(key).collect()
    }

    pub(super) fn select(&self, index: i32) {
        self.list.select_row(self.list.row_at_index(index).as_ref());
    }

    pub(super) fn selected(&self) -> Option<i32> {
        self.list.selected_row().map(|row| row.index())
    }

    /// Press a key in the list of fields.
    pub(super) fn press(&self, key: gdk::Key, modifiers: gdk::ModifierType) {
        assert!(press_key(&self.list, key, modifiers));
    }

    /// Type a field and press Enter.
    pub(super) fn add(&self, key: &str) {
        self.key.set_text(key);
        self.key.emit_activate();
    }

    /// Give the tag these fields in a format in place of those it has.
    pub(super) fn set_keys(&self, location: Location, keys: &[&str]) {
        for _ in self.keys(location) {
            self.select(0);
            self.button("_Remove").emit_clicked();
        }
        for key in keys {
            self.add(key);
        }
    }

    /// The button with this label, or the one at the end of a row of the other fields.
    pub(super) fn button(&self, label: &str) -> gtk::Button {
        button(self.window.upcast_ref(), label).unwrap()
    }

    /// Why something was refused, if the dialog says so.
    pub(super) fn error(&self) -> Option<String> {
        let mut labels = widgets::<gtk::Label>(&self.window).into_iter();
        let message = labels.find(|label| label.has_css_class("error")).unwrap();
        message.is_visible().then(|| message.text().into())
    }

    /// Whether an entry is marked as wrong.
    pub(super) fn is_wrong(entry: &gtk::Entry) -> bool {
        let marked = entry.has_css_class("error");
        let state = gtk::test_accessible_has_state(entry, AccessibleState::Invalid);
        let described = gtk::test_accessible_has_relation(entry, AccessibleRelation::DescribedBy);
        assert_eq!([state, described], [marked; 2]);
        marked
    }

    pub(super) fn has_focus(&self, widget: &impl IsA<gtk::Widget>) -> bool {
        let focus = gtk::prelude::RootExt::focus(&self.window);
        focus.is_some_and(|focus| focus == *widget.as_ref() || focus.is_ancestor(widget))
    }

    /// Whether a row in the list of fields has the focus.
    pub(super) fn is_in_list(&self) -> bool {
        self.has_focus(&self.list)
    }

    /// Save, which is refused.
    pub(super) fn refused(&self) -> String {
        self.button("_Save").emit_clicked();
        assert!(self.window.is_visible());
        self.error().unwrap()
    }

    pub(super) fn save(self) {
        self.button("_Save").emit_clicked();
        assert_eq!(self.error(), None);
        wait_for(|| !self.window.is_visible());
    }

    pub(super) fn escape(self) {
        let none = gdk::ModifierType::empty();
        assert!(press_key(&self.window, gdk::Key::Escape, none));
        wait_for(|| !self.window.is_visible());
    }
}
