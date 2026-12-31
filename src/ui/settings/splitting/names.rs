//! The names that are never split.

use std::rc::Rc;

use gtk::{
    accessible::{Property, Relation},
    glib, pango,
    prelude::*,
};
use media_organizer::{folder::splitting::WholeNames, tr};

use super::super::{dialog::Draft, lists};

/// The height of the list.
const HEIGHT: i32 = 160;

/// The names that stay whole, with the field that finds and adds them.
pub(super) struct Names {
    draft: Rc<Draft>,
    view: gtk::ListView,
    selection: gtk::MultiSelection,
    name: gtk::Entry,
    add: gtk::Button,
}

impl Names {
    /// Add the list to the page below its title.
    pub(super) fn new(draft: &Rc<Draft>, title: &gtk::Label, content: &gtk::Box) -> Rc<Self> {
        let selection = gtk::MultiSelection::new(None::<gtk::StringList>);
        let view = gtk::ListView::builder()
            .model(&selection)
            .factory(&lines())
            .build();
        view.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        let name = gtk::Entry::builder()
            .placeholder_text(tr!("Find or add a name"))
            .hexpand(true)
            .build();
        name.update_property(&[Property::Label(tr!("Find or add a name"))]);
        let add = gtk::Button::builder()
            .label(tr!("Add"))
            .tooltip_text(tr!("Never split the name in the field (Enter)"))
            .sensitive(false)
            .build();
        let remove = gtk::Button::builder()
            .label(tr!("Remove"))
            .tooltip_text(tr!("Split the selected names like any other text"))
            .sensitive(false)
            .build();
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        controls.append(&name);
        controls.append(&add);
        controls.append(&remove);
        content.append(&lists::frame(&view, HEIGHT));
        content.append(&controls);
        let names = Rc::new(Self {
            draft: Rc::clone(draft),
            view,
            selection,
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

    /// List the names that have the text of the field in them.
    pub(super) fn fill(&self) {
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
        self.change(|names| names.insert(&name));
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
        self.change(|names| {
            for name in &selected {
                names.remove(name);
            }
        });
        self.fill();
    }

    fn change(&self, change: impl FnOnce(&mut WholeNames)) {
        self.draft
            .change(|settings| change(&mut settings.splitting.whole));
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
