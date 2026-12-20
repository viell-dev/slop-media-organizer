//! The page that puts the tags in order, and the list of every tag.

use std::{cell::RefCell, rc::Rc};

use gtk::{accessible::Relation, glib, prelude::*};
use slop_media_organizer::tags::{Custom, Field};

use super::{
    Settings,
    dialog::{Draft, Page, note},
};
use crate::ui::reorder::Reorder;

/// How high the list of tags is at least.
const LIST_HEIGHT: i32 = 310;

/// What the list says about a tag beside its name.
type About = fn(&Custom, Field) -> Option<&'static str>;

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let text = note(
        "Lists of tags have them in this order, unless they have one of their own, as columns do.",
    );
    content.append(&text);
    let list = list(draft, kind, &text);
    content.append(&scrolled(&list));
    let reorder = Reorder::new(
        &list,
        glib::clone!(
            #[weak]
            draft,
            move |from, to| draft.change(|settings| settings.tags.move_field(from, to))
        ),
    );
    list.add_controller(reorder.keys());
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    reorder.add_buttons(
        &buttons,
        "Move the selected tag up (Alt+Up)",
        "Move the selected tag down (Alt+Down)",
    );
    content.append(&buttons);
    content.append(&note(
        "To add tags of your own, or to choose the fields that files store a tag in, go to Tag \
         Mapping under Advanced.",
    ));
    Page {
        category: "Tagging",
        name: "Tags",
        content,
        show: Box::new(shows(draft, &list, kind)),
        // The fields are up to another page, which can be locked.
        reset: Box::new(|settings| settings.tags.reorder([])),
    }
}

/// What kind of tag one is, if not a usual one.
pub(super) fn kind(_: &Custom, tag: Field) -> Option<&'static str> {
    match tag {
        Field::Custom(_) => Some("Custom tag"),
        _ if tag.is_split() => Some("Names and the text between them"),
        _ if tag.companion_of().is_some() => Some("Names for other programs"),
        _ if !tag.has_column() => Some("No column"),
        _ => None,
    }
}

/// A list that shows the tags as `about` does and that `text` describes. It follows the changes that
/// other pages make.
pub(super) fn list(draft: &Rc<Draft>, about: About, text: &gtk::Label) -> gtk::ListBox {
    let list = gtk::ListBox::builder()
        // A click only selects a row.
        .activate_on_single_click(false)
        .build();
    list.update_property(&[gtk::accessible::Property::Label("Tags")]);
    list.update_relation(&[Relation::DescribedBy(&[text.upcast_ref()])]);
    let show = shows(draft, &list, about);
    let known = RefCell::new(draft.read(|settings| settings.tags.clone()));
    draft.connect_changed(glib::clone!(
        #[weak]
        list,
        move |settings: &Settings| {
            if *known.borrow() != settings.tags {
                known.replace(settings.tags.clone());
                // The page in view shows its own changes.
                if !list.is_mapped() {
                    show();
                }
            }
        }
    ));
    list
}

pub(super) fn scrolled(list: &gtk::ListBox) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .height_request(LIST_HEIGHT)
        .has_frame(true)
        .child(list)
        .build()
}

/// Shows the tags of the draft in `list`.
pub(super) fn shows(
    draft: &Rc<Draft>,
    list: &gtk::ListBox,
    about: About,
) -> impl Fn() + Clone + use<> {
    glib::clone!(
        #[weak]
        draft,
        #[weak]
        list,
        move || {
            let selected = list.selected_rows().first().map_or(0, ListBoxRowExt::index);
            fill(&list, &draft, about, selected);
        }
    )
}

/// List the tags, replacing any rows, and select the row at `select` or the last one.
pub(super) fn fill(list: &gtk::ListBox, draft: &Draft, about: About, select: i32) {
    list.remove_all();
    let custom = draft.read(|settings| settings.tags.clone());
    for tag in custom.order() {
        list.append(&row(custom.name(*tag), about(&custom, *tag)));
    }
    let row = (0..=select)
        .rev()
        .find_map(|index| list.row_at_index(index));
    if let Some(row) = row {
        list.select_row(Some(&row));
        // The pages are filled before they show.
        if list.is_mapped() {
            // The list scrolls to the row with the focus, but only once the row has its place.
            glib::idle_add_local_once(glib::clone!(
                #[weak]
                row,
                move || {
                    row.grab_focus();
                }
            ));
        }
    }
}

/// The name of a tag, with what is said about it.
pub(super) fn row(name: &str, about: Option<&str>) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let name = gtk::Label::builder()
        .label(name)
        .hexpand(true)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    content.append(&name);
    if let Some(about) = about {
        content.append(&note(about));
    }
    content
}
