//! The page with the fields that files store each tag in, which also adds and removes custom tags.

use std::rc::Rc;

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    library::Error,
    tags::{Custom, CustomId, Field, Use},
    tr,
};

use super::{
    Settings,
    dialog::{Category, Draft, Page, note},
    tags::{Item, Table},
};
use crate::ui::custom_tags::{self, CustomTags, dialog::use_title};

impl Settings {
    /// Define a tag as `custom` does, which can be not at all.
    fn define(&mut self, tag: Field, custom: &Custom) {
        self.tags.adopt(tag, custom);
        self.search = self.search.complete(&self.tags);
    }

    /// Give the standard tags their default fields again. The rest is up to other pages.
    fn reset_fields(&mut self) {
        self.tags = self.tags.with_default_keys();
    }
}

pub(super) fn page(draft: &Rc<Draft>, tags: &Rc<CustomTags>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let table = Table::new(draft, &content, true);
    content.append(&buttons(draft, tags, &table));
    content.append(&note(tr!(
        // Translators: Space, Shift and Ctrl are keys. Set All Fields is a menu.
        "Space hides or shows a tag without changing how it is saved. Select several rows with \
         Shift or Ctrl. Set All Fields applies to every tag in a selected group."
    )));
    content.append(&note(tr!(
        // Translators: Reset Page is a button. Default is what the column Fields says then.
        "Reset Page puts the fields of every tag on Default, except those used by custom tags. It \
         keeps visibility, order and custom tags."
    )));
    Page {
        category: Category::Advanced,
        key: "mapping",
        name: tr!("Tag Mapping"),
        content,
        show: Box::new(move || table.fill(None)),
        reset: Box::new(Settings::reset_fields),
    }
}

/// The buttons that change and remove the tag of the selected row, and that add one.
fn buttons(draft: &Rc<Draft>, tags: &Rc<CustomTags>, table: &Rc<Table>) -> gtk::Box {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    table.moves(&row);
    let custom = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    body.append(&row);
    body.append(&custom);
    let button = |row: &gtk::Box, label, tooltip| {
        let button = gtk::Button::with_mnemonic(label);
        button.set_tooltip_text(Some(tooltip));
        row.append(&button);
        button
    };
    let edit = button(
        &row,
        tr!("_Edit Tag"),
        tr!(
            "Choose the fields that files store the selected tag in, or rename a custom tag (Enter)"
        ),
    );
    let add = button(
        &custom,
        tr!("Add C_ustom Tag"),
        tr!("Define a tag of your own"),
    );
    let remove = button(
        &custom,
        tr!("Re_move Custom Tag"),
        tr!(
            "Remove the selected custom tag. Files keep their values unless unmapped fields are \
             removed"
        ),
    );
    let bulk = bulk_menu(draft, table);
    row.append(&bulk);
    table.list.connect_selected_rows_changed(glib::clone!(
        #[weak]
        table,
        #[weak]
        edit,
        #[weak]
        remove,
        #[weak]
        bulk,
        move |list| {
            let tag = table.single();
            bulk.set_sensitive(!list.selected_rows().is_empty());
            edit.set_sensitive(tag.is_some());
            remove.set_sensitive(matches!(tag, Some(Field::Custom(_))));
        }
    ));
    let open = opener(draft, tags, table);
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
                .message(tr!("Could not add a custom tag"))
                .detail(error.to_string())
                .build()
                .show(add.root().and_downcast::<gtk::Window>().as_ref()),
        }
    ));
    table.activate(open.clone());
    edit.connect_clicked(glib::clone!(
        #[weak]
        table,
        move |_| {
            if let Some(tag) = table.single() {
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
        table,
        move |_| {
            remove_selected(&draft, &tags, &table);
        }
    ));
    body
}

/// Offer only choices shared by every field. In particular a selection with pictures can
/// always be removed or ignored, but cannot be made writable as text.
fn bulk_menu(draft: &Rc<Draft>, table: &Rc<Table>) -> gtk::MenuButton {
    let menu = gtk::MenuButton::builder()
        // Translators: A menu. A choice there applies to all fields of the selected tags.
        .label(tr!("Set All _Fields"))
        .use_underline(true)
        .build();
    let popover = gtk::Popover::new();
    menu.set_popover(Some(&popover));
    popover.connect_show(glib::clone!(
        #[weak]
        draft,
        #[weak]
        table,
        move |popover| {
            let tags = table.selection();
            let custom = draft.read(|settings| settings.tags.clone());
            let content = gtk::Box::new(gtk::Orientation::Vertical, 3);
            let count = tags.len();
            content.append(&note(&tr!("Selected tags: {count}", count)));
            let mut reasons = Vec::new();
            for usage in [None].into_iter().chain(Use::BULK.map(Some)) {
                let button = gtk::Button::with_label(use_title(usage));
                button.add_css_class("flat");
                let allowed = usage.map_or_else(
                    || custom.check_defaults(&tags),
                    |usage| custom.check_bulk_use(&tags, usage),
                );
                if let Err(reason) = allowed {
                    button.set_sensitive(false);
                    if !reasons.contains(&reason) {
                        reasons.push(reason);
                    }
                }
                button.connect_clicked(glib::clone!(
                    #[weak]
                    draft,
                    #[weak]
                    table,
                    #[weak]
                    popover,
                    #[strong]
                    tags,
                    move |_| {
                        popover.popdown();
                        apply_use(&draft, &table, &tags, usage);
                    }
                ));
                content.append(&button);
            }
            for reason in reasons {
                let reason = note(&reason);
                reason.set_max_width_chars(40);
                content.append(&reason);
            }
            popover.set_child(Some(&content));
        }
    ));
    menu
}

/// Change the draft once for the selection, which leaves it to the app without a use. Keep the rows
/// selected so the user can change the choice again before applying the settings.
fn apply_use(draft: &Draft, table: &Rc<Table>, tags: &[Field], usage: Option<Use>) {
    let mut updated = draft.read(|settings| settings.tags.clone());
    match usage {
        Some(usage) if updated.choose_for_all(tags, usage).is_err() => return,
        Some(_) => {}
        None => updated.reset(tags),
    }
    draft.change(|settings| settings.tags = updated);
    table.refresh();
}

/// Remove the custom tag of the selected row. Ask before if values are lost with it.
fn remove_selected(draft: &Rc<Draft>, tags: &CustomTags, table: &Rc<Table>) {
    let Some(tag @ Field::Custom(id)) = table.single() else {
        return;
    };
    let take_out = glib::clone!(
        #[weak]
        draft,
        #[weak]
        table,
        move || {
            draft.change(|settings| settings.define(tag, &Custom::default()));
            table.fill(None);
        }
    );
    let Some(reason) = tags.lost_with(id) else {
        return take_out();
    };
    let dialog = gtk::AlertDialog::builder()
        .modal(true)
        .message(tr!(
            "Remove the custom tag “{name}”?",
            name = draft.read(|settings| settings.tags.display_name(tag).to_owned())
        ))
        .detail(reason)
        .buttons([tr!("Cancel"), tr!("Remove")])
        .cancel_button(0)
        .default_button(0)
        .build();
    let window = table.list.root().and_downcast::<gtk::Window>();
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
    table: &Rc<Table>,
) -> impl Fn(Field) + Clone + use<> {
    glib::clone!(
        #[weak]
        draft,
        #[strong]
        tags,
        #[weak]
        table,
        move |tag| {
            let Some(window) = table.list.root().and_downcast::<gtk::Window>() else {
                return;
            };
            let custom = draft.read(|settings| settings.tags.clone());
            let save = glib::clone!(
                #[weak]
                draft,
                #[weak]
                table,
                #[upgrade_or]
                Ok(()),
                move |custom: &Custom| {
                    draft.change(|settings| settings.define(tag, custom));
                    table.fill(Some(Item::Tag(tag)));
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

#[cfg(test)]
mod tests {
    use media_organizer::tags::{CustomTag, Location, NativeKey};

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
