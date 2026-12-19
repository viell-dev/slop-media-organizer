//! The page with every tag, which adds and removes custom ones and says where files store each.

use std::rc::Rc;

use gtk::{accessible::Relation, gio, glib, prelude::*};
use slop_media_organizer::{
    library::Error,
    tags::{Custom, CustomId, Field, Location},
};

use super::{
    Settings,
    dialog::{Draft, Page, note},
};
use crate::ui::custom_tags::{self, CustomTags};

/// How high the list of tags is at least.
const LIST_HEIGHT: i32 = 340;

impl Settings {
    /// Define a tag as `custom` does, which can be not at all.
    fn define(&mut self, tag: Field, custom: &Custom) {
        self.tags.adopt(tag, custom);
        self.search = self.search.complete(&self.tags);
    }
}

pub(super) fn page(draft: &Rc<Draft>, tags: &Rc<CustomTags>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let about = note(
        "Each kind of file stores a tag in fields of its own. Columns, searches, the navigation \
         pane and the tag editor all use the fields chosen here.",
    );
    content.append(&about);
    let list = gtk::ListBox::builder()
        // A click selects a row. Enter and a double click edit its tag.
        .activate_on_single_click(false)
        .build();
    list.update_property(&[gtk::accessible::Property::Label("Tags")]);
    list.update_relation(&[Relation::DescribedBy(&[about.upcast_ref()])]);
    content.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .height_request(LIST_HEIGHT)
            .has_frame(true)
            .child(&list)
            .build(),
    );
    content.append(&buttons(draft, tags, &list));
    content.append(&note(
        "Files keep the values they have when a tag is removed or gets other fields. Reset Page \
         gives the standard tags their built-in fields again, except for fields that a custom tag \
         uses, and keeps custom tags.",
    ));

    let show = glib::clone!(
        #[weak]
        draft,
        #[weak]
        list,
        move || fill(
            &list,
            &draft,
            list.selected_row().map_or(0, |row| row.index())
        )
    );
    Page {
        category: "Tagging",
        name: "Tags",
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.tags = settings.tags.reset()),
    }
}

/// The buttons that add a custom tag, and that change and remove the tag of the selected row.
fn buttons(draft: &Rc<Draft>, tags: &Rc<CustomTags>, list: &gtk::ListBox) -> gtk::Box {
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let button = |label, tooltip| {
        let button = gtk::Button::with_mnemonic(label);
        button.set_tooltip_text(Some(tooltip));
        buttons.append(&button);
        button
    };
    let add = button("Add C_ustom Tag…", "Define a tag of your own");
    let edit = button(
        "_Edit Tag…",
        "Choose the fields that files store the selected tag in, or rename a custom tag (Enter)",
    );
    let remove = button(
        "Re_move Custom Tag",
        "Remove the selected custom tag. Files keep their values",
    );
    list.connect_row_selected(glib::clone!(
        #[weak]
        draft,
        #[weak]
        edit,
        #[weak]
        remove,
        move |_, row| {
            let tag = row.and_then(|row| tag_of(&draft, row));
            edit.set_sensitive(tag.is_some());
            remove.set_sensitive(matches!(tag, Some(Field::Custom(_))));
        }
    ));
    let open = opener(draft, tags, list);
    let opens = open.clone();
    add.connect_clicked(glib::clone!(
        #[weak]
        draft,
        #[strong]
        tags,
        move |add| match next_id(&draft, &tags) {
            Ok(id) => opens(Field::Custom(id)),
            Err(error) => gtk::AlertDialog::builder()
                .modal(true)
                .message("Could not add a custom tag")
                .detail(error.to_string())
                .build()
                .show(add.root().and_downcast::<gtk::Window>().as_ref()),
        }
    ));
    let opens = open.clone();
    list.connect_row_activated(glib::clone!(
        #[weak]
        draft,
        move |_, row| {
            if let Some(tag) = tag_of(&draft, row) {
                opens(tag);
            }
        }
    ));
    edit.connect_clicked(glib::clone!(
        #[weak]
        draft,
        #[weak]
        list,
        move |_| {
            if let Some(tag) = list.selected_row().and_then(|row| tag_of(&draft, &row)) {
                open(tag);
            }
        }
    ));
    remove.connect_clicked(glib::clone!(
        #[weak]
        draft,
        #[strong]
        tags,
        #[weak]
        list,
        move |_| {
            remove_selected(&draft, &tags, &list);
        }
    ));
    buttons
}

/// Remove the custom tag of the selected row. Ask before if values are lost with it.
fn remove_selected(draft: &Rc<Draft>, tags: &CustomTags, list: &gtk::ListBox) {
    let Some(row) = list.selected_row() else {
        return;
    };
    let Some(tag @ Field::Custom(id)) = tag_of(draft, &row) else {
        return;
    };
    let take_out = glib::clone!(
        #[weak]
        draft,
        #[weak]
        list,
        move || {
            draft.change(|settings| settings.define(tag, &Custom::default()));
            fill(&list, &draft, row.index());
        }
    );
    let Some(reason) = tags.lost_with(id) else {
        return take_out();
    };
    let dialog = gtk::AlertDialog::builder()
        .modal(true)
        .message(format!(
            "Remove the custom tag “{}”?",
            draft.read(|settings| settings.tags.name(tag).to_owned())
        ))
        .detail(reason)
        .buttons(["Cancel", "Remove"])
        .cancel_button(0)
        .default_button(0)
        .build();
    let window = list.root().and_downcast::<gtk::Window>();
    dialog.choose(window.as_ref(), gio::Cancellable::NONE, move |answer| {
        if answer == Ok(1) {
            take_out();
        }
    });
}

/// Opens the dialog that defines a tag, and shows the tag in the list once it is defined.
fn opener(
    draft: &Rc<Draft>,
    tags: &Rc<CustomTags>,
    list: &gtk::ListBox,
) -> impl Fn(Field) + Clone + use<> {
    glib::clone!(
        #[weak]
        draft,
        #[strong]
        tags,
        #[weak]
        list,
        move |tag| {
            let Some(window) = list.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let custom = draft.read(|settings| settings.tags.clone());
            let save = glib::clone!(
                #[weak]
                draft,
                #[weak]
                list,
                #[upgrade_or]
                Ok(()),
                move |custom: &Custom| {
                    draft.change(|settings| settings.define(tag, custom));
                    let row =
                        draft.read(|settings| tags_in(&settings.tags).position(|row| row == tag));
                    fill(&list, &draft, i32::try_from(row.unwrap_or(0)).unwrap_or(0));
                    Ok(())
                }
            );
            custom_tags::dialog::open(&window, &tags, &custom, tag, save);
        }
    )
}

/// The identity for a tag that is added to the draft, which can have others that are not stored
/// yet.
fn next_id(draft: &Draft, tags: &CustomTags) -> Result<CustomId, Error> {
    let next = tags.next_id()?;
    let last = draft.read(|settings| settings.tags.iter().map(|tag| tag.id).max());
    Ok(last.map_or(next, |CustomId(last)| next.max(CustomId(last + 1))))
}

/// Every tag in the order of the list.
fn tags_in(custom: &Custom) -> impl Iterator<Item = Field> {
    let custom = custom.iter().map(|tag| Field::Custom(tag.id));
    Field::ALL.into_iter().chain(custom)
}

fn tag_of(draft: &Draft, row: &gtk::ListBoxRow) -> Option<Field> {
    let index = usize::try_from(row.index()).ok()?;
    draft.read(|settings| tags_in(&settings.tags).nth(index))
}

/// List the tags, replacing any rows, and select the row at `select` or the last one.
fn fill(list: &gtk::ListBox, draft: &Draft, select: i32) {
    list.remove_all();
    let custom = draft.read(|settings| settings.tags.clone());
    for tag in tags_in(&custom) {
        list.append(&row(&custom, tag));
    }
    let row = (0..=select)
        .rev()
        .find_map(|index| list.row_at_index(index));
    if let Some(row) = row {
        list.select_row(Some(&row));
        // The pages are filled before they show.
        if list.is_mapped() {
            row.grab_focus();
        }
    }
}

/// The name of a tag, with what the user has decided about it.
fn row(custom: &Custom, tag: Field) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let name = gtk::Label::builder()
        .label(custom.name(tag))
        .hexpand(true)
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    content.append(&name);
    let chosen = |location| custom.chosen(tag, location).is_some();
    let about = match tag {
        Field::Custom(_) => "Custom tag",
        _ if Location::ALL.into_iter().any(chosen) => "Changed fields",
        _ => return content,
    };
    content.append(&note(about));
    content
}
