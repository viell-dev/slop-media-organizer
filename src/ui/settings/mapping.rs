//! The page with the fields that files store each tag in, which also adds and removes custom tags.

use std::rc::Rc;

use gtk::{gio, glib, prelude::*};
use slop_media_organizer::{
    library::Error,
    tags::{Custom, CustomId, Field, Use},
};

use super::{
    Settings, advanced,
    dialog::{Draft, Page, note},
    tags::{fill, kind, list, scrolled, shows},
};
use crate::ui::custom_tags::{self, CustomTags};

impl Settings {
    /// Define a tag as `custom` does, which can be not at all.
    fn define(&mut self, tag: Field, custom: &Custom) {
        self.tags.adopt(tag, custom);
        self.search = self.search.complete(&self.tags);
    }

    /// Give the standard tags their built-in fields again. The rest is up to other pages.
    fn reset_fields(&mut self) {
        self.tags = self.tags.with_built_in_keys();
    }
}

pub(super) fn page(draft: &Rc<Draft>, tags: &Rc<CustomTags>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let text = note(
        "Select a range with Shift or individual tags with Ctrl. Set All Fields applies one \
         choice to every field of the selected tags. Edit Tag changes individual fields.",
    );
    content.append(&text);
    let list = list(draft, about, &text);
    list.set_selection_mode(gtk::SelectionMode::Multiple);
    content.append(&scrolled(&list));
    content.append(&buttons(draft, tags, &list));
    content.append(&note(
        "Each custom tag has a column, which Manage Columns can hide and move. Files keep the \
         values they have when a tag is removed or gets other fields, unless a save removes all \
         unmapped fields.",
    ));
    content.append(&note(
        "Reset Page restores the built-in fields, except for those that a custom tag uses. It \
         keeps custom tags.",
    ));
    Page {
        category: advanced::CATEGORY,
        name: "Tag Mapping",
        content,
        show: Box::new(shows(draft, &list, about)),
        reset: Box::new(Settings::reset_fields),
    }
}

/// What the user has decided about a tag, or else its kind.
fn about(custom: &Custom, tag: Field) -> Option<&'static str> {
    if !matches!(tag, Field::Custom(_)) && custom.chosen(tag).is_some() {
        return Some("Changed fields");
    }
    kind(custom, tag)
}

/// The buttons that change and remove the tag of the selected row, and that add one.
fn buttons(draft: &Rc<Draft>, tags: &Rc<CustomTags>, list: &gtk::ListBox) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let button = |label, tooltip| {
        let button = gtk::Button::with_mnemonic(label);
        button.set_tooltip_text(Some(tooltip));
        row.append(&button);
        button
    };
    let edit = button(
        "_Edit Tag…",
        "Choose the fields that files store the selected tag in, or rename a custom tag (Enter)",
    );
    let add = button("Add C_ustom Tag…", "Define a tag of your own");
    let remove = button(
        "Re_move Custom Tag",
        "Remove the selected custom tag. Files keep their values unless unmapped fields are \
         removed",
    );
    let bulk = bulk_menu(draft, list);
    row.append(&bulk);
    list.connect_selected_rows_changed(glib::clone!(
        #[weak]
        draft,
        #[weak]
        edit,
        #[weak]
        remove,
        #[weak]
        bulk,
        move |list| {
            let tag = single(list).and_then(|row| tag_of(&draft, &row));
            bulk.set_sensitive(!list.selected_rows().is_empty());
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
        move |list, row| {
            if single(list).as_ref() == Some(row)
                && let Some(tag) = tag_of(&draft, row)
            {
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
            if let Some(tag) = single(&list).and_then(|row| tag_of(&draft, &row)) {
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
    row
}

fn single(list: &gtk::ListBox) -> Option<gtk::ListBoxRow> {
    match list.selected_rows().as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// Offer only choices shared by every field. In particular a selection with pictures can
/// always be removed or ignored, but cannot be made writable as text.
fn bulk_menu(draft: &Rc<Draft>, list: &gtk::ListBox) -> gtk::MenuButton {
    let menu = gtk::MenuButton::builder()
        .label("Set All _Fields")
        .use_underline(true)
        .build();
    let popover = gtk::Popover::new();
    menu.set_popover(Some(&popover));
    popover.connect_show(glib::clone!(
        #[weak]
        draft,
        #[weak]
        list,
        move |popover| {
            let selected = list.selected_rows();
            let tags: Vec<_> = selected
                .iter()
                .filter_map(|row| tag_of(&draft, row))
                .collect();
            let custom = draft.read(|settings| settings.tags.clone());
            let keys = tags
                .iter()
                .flat_map(|&tag| custom.keys(tag).map(move |key| key.uses(tag)));
            let choices: Vec<_> = keys.collect();
            let content = gtk::Box::new(gtk::Orientation::Vertical, 3);
            content.append(&note(&format!("Selected tags: {}", tags.len())));
            for usage in Use::ALL {
                let button = gtk::Button::with_label(usage.title());
                button.add_css_class("flat");
                let enabled =
                    !choices.is_empty() && choices.iter().all(|uses| uses.contains(&usage));
                button.set_sensitive(enabled);
                if !enabled {
                    button.set_tooltip_text(Some(
                        "This choice is not available for every selected field.",
                    ));
                }
                button.connect_clicked(glib::clone!(
                    #[weak]
                    draft,
                    #[weak]
                    list,
                    #[weak]
                    popover,
                    #[strong]
                    tags,
                    move |_| {
                        popover.popdown();
                        apply_use(&draft, &list, &tags, usage);
                    }
                ));
                content.append(&button);
            }
            popover.set_child(Some(&content));
        }
    ));
    menu
}

/// Change the draft once for the selection. Keep the rows selected so the user can change
/// the choice again before applying the settings.
fn apply_use(draft: &Draft, list: &gtk::ListBox, tags: &[Field], usage: Use) {
    draft.change(|settings| settings.tags.choose_for_all(tags, usage));
    draft.read(|settings| {
        let custom = &settings.tags;
        for row in list.selected_rows() {
            if let Ok(index) = usize::try_from(row.index()) {
                let tag = custom.order()[index];
                row.set_child(Some(&super::tags::row(
                    custom.name(tag),
                    about(custom, tag),
                )));
            }
        }
    });
}

/// Remove the custom tag of the selected row. Ask before if values are lost with it.
fn remove_selected(draft: &Rc<Draft>, tags: &CustomTags, list: &gtk::ListBox) {
    let Some(row) = single(list) else {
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
            fill(&list, &draft, about, row.index());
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
                    let order = |settings: &Settings| settings.tags.order().to_vec();
                    let row = draft.read(order).into_iter().position(|row| row == tag);
                    let row = i32::try_from(row.unwrap_or(0)).unwrap_or(0);
                    fill(&list, &draft, about, row);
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

fn tag_of(draft: &Draft, row: &gtk::ListBoxRow) -> Option<Field> {
    let index = usize::try_from(row.index()).ok()?;
    draft.read(|settings| settings.tags.order().get(index).copied())
}

#[cfg(test)]
mod tests {
    use slop_media_organizer::tags::{CustomTag, Location, NativeKey};

    use super::*;

    #[test]
    fn a_reset_of_the_fields_keeps_the_order_and_custom_tags() {
        let mut settings = Settings::default();
        let shelf = Field::Custom(CustomId(1));
        let defined = Custom::from_iter([CustomTag::named(CustomId(1), "Shelf")]);
        settings.define(shelf, &defined);
        settings.tags.move_field(Field::ALL.len(), 0);
        let before = settings.clone();
        for (field, key) in [(Field::Isrc, "ISRCNO"), (Field::Label, "SHELF MARK")] {
            let key = NativeKey::new(Location::Vorbis, key);
            settings.tags.add_key(field, &key).unwrap();
        }
        assert_ne!(settings, before);
        settings.reset_fields();
        assert_eq!(settings, before);
        assert_eq!(settings.tags.order()[..2], [shelf, Field::Title]);

        settings.define(shelf, &Custom::default());
        assert!(settings.tags.is_empty());
    }
}
