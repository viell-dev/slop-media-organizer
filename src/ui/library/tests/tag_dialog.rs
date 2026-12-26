//! The dialog that defines a tag, as the user sees and uses it.

use gtk::{AccessibleRelation, AccessibleState, gdk, prelude::*};
use slop_media_organizer::tags::{Format, Location, Use};

use super::{button, opened, wait_for};
use crate::ui::{
    appearance::Panel,
    custom_tags::dialog::DEFAULT,
    press_key,
    testing::{assert_clear_of_bars, assert_colored},
    widgets,
};

pub(super) struct TagDialog {
    pub(super) window: gtk::Window,
    /// The entry for the name of a custom tag.
    pub(super) name: Option<gtk::Entry>,
    /// The entry for a further field.
    pub(super) key: gtk::Entry,
    formats: gtk::DropDown,
    /// The kind of metadata of a further field.
    kinds: gtk::DropDown,
    list: gtk::ListBox,
    others: gtk::ListBox,
    /// Its name and place.
    sample: (gtk::Label, gtk::Label),
}

/// What can be chosen.
pub(super) fn options(choice: &gtk::DropDown) -> Vec<String> {
    let model = choice.model().and_downcast::<gtk::StringList>().unwrap();
    let options = (0..).map_while(|index| model.string(index));
    options.map(Into::into).collect()
}

/// What is chosen.
pub(super) fn chosen(choice: &gtk::DropDown) -> String {
    options(choice).remove(choice.selected() as usize)
}

/// Choose an option by its title.
#[track_caller]
pub(super) fn choose(choice: &gtk::DropDown, title: &str) {
    let options = options(choice);
    let index = options.iter().position(|option| option == title);
    let index = index.unwrap_or_else(|| panic!("{title} is not one of {options:?}"));
    choice.set_selected(u32::try_from(index).unwrap());
}

impl TagDialog {
    #[track_caller]
    pub(super) fn opened(title: &str) -> Self {
        let window = opened(title);
        // Those of the settings that it was opened from.
        assert_colored(&window, Panel::Files);
        let mut entries = widgets::<gtk::Entry>(&window);
        let key = entries.pop().unwrap();
        let mut lists = widgets::<gtk::ListBox>(&window).into_iter();
        let mut choices = widgets::<gtk::DropDown>(&window);
        let kinds = choices.pop().unwrap();
        assert!(gtk::test_accessible_has_property(
            &kinds,
            gtk::AccessibleProperty::Label
        ));
        let formats = choices.remove(0);
        for widget in [formats.upcast_ref::<gtk::Widget>(), key.upcast_ref()] {
            assert!(
                gtk::test_accessible_has_relation(widget, AccessibleRelation::LabelledBy),
                "it has a label"
            );
        }
        let choose = button(window.upcast_ref(), "Choose _File…").unwrap();
        let place = choose.prev_sibling().and_downcast::<gtk::Label>().unwrap();
        let sample = place.prev_sibling().and_downcast().unwrap();
        Self {
            sample: (sample, place),
            name: entries.pop(),
            key,
            formats,
            kinds,
            list: lists.next().unwrap(),
            others: lists.next().unwrap(),
            window,
        }
    }

    /// The file format that the list is limited to, if it is.
    pub(super) fn format(&self) -> Option<Format> {
        let chosen = chosen(&self.formats);
        Format::ALL
            .into_iter()
            .find(|format| format.title() == chosen)
    }

    pub(super) fn choose_format(&self, format: Option<Format>) {
        choose(
            &self.formats,
            format.map_or("All file formats", Format::title),
        );
    }

    /// The kinds of metadata that a field can be added to.
    pub(super) fn kinds(&self) -> Vec<String> {
        options(&self.kinds)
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

    /// The labels in the row of each field: its kind of metadata, its key, what the sample has there
    /// and what the app does with it by default. A custom tag does not have the last one.
    fn labels(&self) -> Vec<Vec<gtk::Label>> {
        let rows = (0..).map_while(|index| self.list.row_at_index(index));
        rows.map(|row| {
            let labels = widgets::<gtk::Label>(&row).into_iter();
            let choice = gtk::DropDown::static_type();
            labels
                .filter(|label| label.ancestor(choice).is_none())
                .collect()
        })
        .collect()
    }

    /// The fields of the tag, each with its kind of metadata and what the sample has there, which is
    /// `(gray)` if it does not count.
    pub(super) fn rows(&self) -> Vec<String> {
        let rows = self.labels().into_iter();
        rows.map(|labels| {
            let texts = labels[..3].iter().map(|label| label.text().to_string());
            let texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
            let gray = labels[2].has_css_class("dim-label");
            format!("{}{}", texts.join(" | "), if gray { " (gray)" } else { "" })
        })
        .collect()
    }

    /// Why the value of a field does not count.
    pub(super) fn unused(&self, index: usize) -> Option<String> {
        let value = &self.labels()[index][2];
        let described =
            gtk::test_accessible_has_property(value, gtk::AccessibleProperty::Description);
        assert_eq!(described, value.has_css_class("dim-label"));
        let about = value.tooltip_text().filter(|_| described)?;
        Some(about.rsplit('\n').next().unwrap().to_owned())
    }

    /// What the column **Default** says for each field, which is `(gray)` if the user chose something
    /// else.
    pub(super) fn defaults(&self) -> Vec<String> {
        let labels = self.labels().into_iter();
        labels
            .map(|labels| {
                let gray = labels[3].has_css_class("dim-label");
                format!("{}{}", labels[3].text(), if gray { " (gray)" } else { "" })
            })
            .collect()
    }

    /// The choice of each field's use.
    pub(super) fn choices(&self) -> Vec<gtk::DropDown> {
        widgets(&self.list)
    }

    /// The use of each field, which can be the default one.
    pub(super) fn uses(&self) -> Vec<Use> {
        let choices = self.choices().into_iter().enumerate();
        let usage = |(index, choice)| {
            let mut title = chosen(&choice);
            if title == DEFAULT {
                title.clone_from(&self.defaults()[index]);
            }
            Use::ALL.into_iter().find(|usage| usage.title() == title)
        };
        choices.map(|choice| usage(choice).unwrap()).collect()
    }

    /// Choose another use for a field.
    pub(super) fn set_use(&self, index: usize, usage: Use) {
        self.set_choice(index, usage.title());
    }

    /// Choose another use for a field by its title, such as [`DEFAULT`].
    pub(super) fn set_choice(&self, index: usize, title: &str) {
        let choice = &self.choices()[index];
        assert!(gtk::test_accessible_has_property(
            choice,
            gtk::AccessibleProperty::Label
        ));
        choose(choice, title);
        wait_for(|| choice.root().is_none());
    }

    /// Find the next file with a field: open the context menu of its row with the Menu key and use
    /// the command there. Return the name of the sample and what the dialog says about it.
    pub(super) fn find_sample(&self, index: i32) -> [String; 2] {
        self.list.row_at_index(index).unwrap().grab_focus();
        self.press(gdk::Key::Menu, gdk::ModifierType::empty());
        assert_eq!(self.selected(), Some(index));
        let menu = widgets::<gtk::PopoverMenu>(&self.list.parent().unwrap()).remove(0);
        assert!(menu.is_visible());
        let command = menu.menu_model().unwrap();
        let text = |name| command.item_attribute_value(0, name, None).unwrap();
        assert_eq!(text("label").str(), Some("Find Sample with This Field"));
        self.sample.1.set_text("");
        menu.popdown();
        menu.activate_action(text("action").str().unwrap(), None)
            .unwrap();
        wait_for(|| !self.sample.1.text().is_empty());
        self.sample()
    }

    /// The name of the sample, and which one it is of those that were looked for.
    pub(super) fn sample(&self) -> [String; 2] {
        let (name, place) = &self.sample;
        [name, place].map(|label| label.text().into())
    }

    /// The other fields of the sample.
    pub(super) fn others(&self) -> Vec<String> {
        Self::texts(&self.others)
    }

    /// The fields of the tag in a kind of metadata, with the row of each.
    fn fields(&self, location: Location) -> Vec<(i32, String)> {
        let rows = (0..).zip(self.rows());
        let field = |(row, text): (i32, String)| {
            let mut texts = text.split(" | ");
            let kind = texts.next() == Some(location.title());
            kind.then(|| (row, texts.next().unwrap().to_owned()))
        };
        rows.filter_map(field).collect()
    }

    /// The fields of the tag in a kind of metadata.
    pub(super) fn keys(&self, location: Location) -> Vec<String> {
        let fields = self.fields(location).into_iter();
        fields.map(|(_, key)| key).collect()
    }

    /// Scroll to the end and see that the scrollbar covers nothing there.
    pub(super) fn scroll_to_end(&self) {
        assert_clear_of_bars(&self.others);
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

    /// Choose the kind of metadata of a further field, type it and press Enter.
    pub(super) fn add(&self, location: Location, key: &str) {
        choose(&self.kinds, location.title());
        self.key.set_text(key);
        self.key.emit_activate();
    }

    /// Give the tag these fields in a kind of metadata in place of those it has.
    pub(super) fn set_keys(&self, location: Location, keys: &[&str]) {
        while let Some((row, _)) = self.fields(location).first() {
            self.select(*row);
            self.button("_Remove").emit_clicked();
        }
        for key in keys {
            self.add(location, key);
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

    /// Whether a text is in view.
    pub(super) fn says(&self, text: &str) -> bool {
        let mut labels = widgets::<gtk::Label>(&self.window).into_iter();
        labels.any(|label| label.text() == text && label.is_mapped())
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
