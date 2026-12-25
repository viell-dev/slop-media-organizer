//! The choice of a preset with the buttons to save and delete one.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use gtk::{accessible::Relation, gio, glib, prelude::*};

use super::Presets;
use crate::ui::{dialog, icons::Icon};

/// Something with a working configuration and presets for it.
pub(in crate::ui) trait Presettable: 'static {
    type Value;

    fn presets(&self) -> &RefCell<Presets<Self::Value>>;

    /// The working configuration.
    fn current(&self) -> Self::Value;

    /// Whether the working configuration differs from the chosen preset.
    fn changed(&self) -> bool;

    /// Make the chosen preset the working configuration.
    fn apply(&self);

    /// Keep the presets after one was saved or deleted.
    fn store(&self);
}

/// The row at the top of a dialog. Closing the dialog keeps the working configuration.
pub(in crate::ui) struct Row<P> {
    pub(in crate::ui) widget: gtk::Box,
    host: Weak<P>,
    label: gtk::Label,
    choice: gtk::MenuButton,
    delete: gtk::Button,
    /// Which preset the working configuration is the same as, or [`NONE`].
    action: gio::SimpleAction,
}

/// The state of the choice while the working configuration is that of no preset.
const NONE: i32 = -1;

impl<P: Presettable> Row<P> {
    /// The row for the presets of `host`. Call [`update`](Self::update) once that is ready, and
    /// after each change to its working configuration.
    pub(in crate::ui) fn new(host: Weak<P>) -> Rc<Self> {
        let widget = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let label = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        // A list to select from cannot show another text than that of its rows, and does not notice
        // when the selected one is chosen again to undo changes.
        let choice = gtk::MenuButton::builder()
            .child(&label)
            .always_show_arrow(true)
            .width_request(246)
            .build();
        choice.add_css_class("preset-choice");
        let title = gtk::Label::with_mnemonic("_Preset");
        title.set_mnemonic_widget(Some(&choice));
        choice.update_relation(&[Relation::LabelledBy(&[
            title.upcast_ref(),
            label.upcast_ref(),
        ])]);
        let save = gtk::Button::with_mnemonic("_Save");
        let delete = gtk::Button::with_mnemonic("_Delete");
        widget.append(&title);
        widget.append(&choice);
        widget.append(&save);
        widget.append(&delete);

        let action =
            gio::SimpleAction::new_stateful("choose", Some(glib::VariantTy::INT32), &NONE.into());
        let actions = gio::SimpleActionGroup::new();
        actions.add_action(&action);
        widget.insert_action_group("preset", Some(&actions));
        let row = Rc::new(Self {
            widget,
            host,
            label,
            choice,
            delete,
            action,
        });
        row.action.connect_activate(glib::clone!(
            #[weak]
            row,
            move |_, index| {
                let index = index.and_then(glib::Variant::get::<i32>);
                if let Some(host) = row.host.upgrade()
                    && let Some(index) = index.and_then(|index| usize::try_from(index).ok())
                {
                    host.presets().borrow_mut().choose(index);
                    host.apply();
                    row.update();
                }
            }
        ));
        save.connect_clicked(glib::clone!(
            #[weak]
            row,
            move |_| row.ask_name()
        ));
        row.delete.connect_clicked(glib::clone!(
            #[weak]
            row,
            move |_| row.ask_delete()
        ));
        row
    }

    /// Show which preset is in use, and which there are.
    pub(in crate::ui) fn update(&self) {
        let Some(host) = self.host.upgrade() else {
            return;
        };
        let changed = host.changed();
        let presets = host.presets().borrow();
        self.label.set_text(&presets.label(changed));
        let own = presets.own_name().is_some();
        if !own && self.delete.has_focus() {
            self.choice.grab_focus();
        }
        self.delete.set_visible(own);
        let state = |index| i32::try_from(index).expect("there are few presets");
        let chosen = if changed {
            NONE
        } else {
            state(presets.index())
        };
        self.action.set_state(&chosen.into());

        // A menu draws a line between its sections.
        let menu = gio::Menu::new();
        let mut index = 0;
        for section in [&presets.built_in, &presets.own] {
            let items = gio::Menu::new();
            for (name, _) in section {
                let item = gio::MenuItem::new(None, None);
                // An underscore in a name is no mnemonic.
                item.set_label(Some(&name.replace('_', "__")));
                item.set_action_and_target_value(
                    Some("preset.choose"),
                    Some(&state(index).to_variant()),
                );
                items.append_item(&item);
                index += 1;
            }
            if items.n_items() > 0 {
                menu.append_section(None, &items);
            }
        }
        self.choice.set_menu_model(Some(&menu));
    }

    fn window(&self) -> Option<gtk::Window> {
        self.widget.root().and_downcast()
    }

    /// Ask for the name to save the working configuration under.
    fn ask_name(self: &Rc<Self>) {
        let (Some(host), Some(parent)) = (self.host.upgrade(), self.window()) else {
            return;
        };
        let (window, content) = dialog::titled(&parent, Icon::Save, "Save preset", 402);
        let name = gtk::Entry::builder()
            .placeholder_text("Enter a preset name")
            .activates_default(true)
            .build();
        let title = gtk::Label::builder().label("Name").xalign(0.0).build();
        name.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        let warning = gtk::Label::builder().xalign(0.0).wrap(true).build();
        name.update_relation(&[Relation::DescribedBy(&[warning.upcast_ref()])]);
        let note = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        note.append(&Icon::Warning.image());
        note.append(&warning);
        let field = gtk::Box::new(gtk::Orientation::Vertical, 6);
        field.append(&title);
        field.append(&name);
        content.append(&field);
        content.append(&note);
        let save = gtk::Button::with_label("Save");
        save.add_css_class("suggested-action");
        dialog::buttons(&window, &content, &save);

        let check = glib::clone!(
            #[strong]
            host,
            #[weak]
            save,
            move |name: &gtk::Entry| {
                let presets = host.presets().borrow();
                let text = name.text();
                let text = text.trim();
                let reserved = presets.is_reserved(text);
                let known = presets.position(text).is_some();
                note.set_visible(reserved || known);
                warning.set_text(if reserved {
                    "This name is reserved.\nEnter another one."
                } else {
                    "Saving will overwrite this preset.\nChange the name to save a copy."
                });
                save.set_sensitive(!text.is_empty() && !reserved);
                save.set_label(if known { "Overwrite" } else { "Save" });
            }
        );
        if let Some(own) = host.presets().borrow().own_name() {
            name.set_text(own);
        }
        check(&name);
        name.connect_changed(check);
        save.connect_clicked(glib::clone!(
            #[weak(rename_to = row)]
            self,
            #[weak]
            window,
            #[weak]
            name,
            move |_| {
                let current = host.current();
                host.presets()
                    .borrow_mut()
                    .save(name.text().trim(), current);
                host.store();
                row.update();
                window.close();
            }
        ));
        window.present();
        // This selects the text too, so that typing gives another name.
        name.grab_focus();
    }

    /// Ask before the chosen preset is deleted. The working configuration stays.
    fn ask_delete(self: &Rc<Self>) {
        let (Some(host), Some(parent)) = (self.host.upgrade(), self.window()) else {
            return;
        };
        let presets = host.presets().borrow();
        let Some(name) = presets.own_name() else {
            return;
        };
        let (window, content) = dialog::titled(&parent, Icon::Delete, "Delete preset", 389);
        content.set_spacing(16);
        content.append(
            &gtk::Label::builder()
                .label(format!("Are you sure you want to delete “{name}”?"))
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .max_width_chars(40)
                .xalign(0.0)
                .build(),
        );
        drop(presets);
        let delete = gtk::Button::with_label("Delete");
        delete.add_css_class("destructive-action");
        let cancel = dialog::buttons(&window, &content, &delete);
        window.set_default_widget(Some(&cancel));
        delete.connect_clicked(glib::clone!(
            #[weak(rename_to = row)]
            self,
            #[weak]
            window,
            move |_| {
                host.presets().borrow_mut().delete();
                host.store();
                row.update();
                window.close();
            }
        ));
        window.present();
        cancel.grab_focus();
    }
}
