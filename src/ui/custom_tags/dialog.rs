//! The dialog that defines a custom tag or changes one.

use std::{cell::Cell, rc::Rc};

use gtk::{
    AccessibleAnnouncementPriority, AccessibleInvalidState, AccessibleState,
    accessible::{Relation, State},
    gdk, glib,
    prelude::*,
};
use slop_media_organizer::{
    library::Error,
    tags::{CustomId, CustomTag, Draft, Location, Part},
};

use super::{CustomTags, Refused};

/// What a location's key looks like, shown while its entry is empty.
const fn example(location: Location) -> &'static str {
    match location {
        Location::Id3 => "Not stored. For example TXXX:Description",
        Location::Vorbis => "Not stored. For example FIELDNAME",
        Location::Ape => "Not stored. For example Item Key",
        Location::Mp4 => "Not stored. For example ----:com.apple.iTunes:Name",
        Location::Riff => "Not stored. Four letters or digits, for example IKEY",
    }
}

/// The widgets of the dialog that its behaviour needs.
struct Form {
    name: gtk::Entry,
    /// The key of each location, in the order of [`Location::ALL`].
    keys: [gtk::Entry; 5],
    message: gtk::Label,
    /// The part the shown reason is about, which a change to that part clears.
    reported: Rc<Cell<Option<Part>>>,
    cancel: gtk::Button,
    save: gtk::Button,
}

/// Ask for a new custom tag, or for changes to `editing`, in a window over `parent`.
///
/// **Save** stores the definition. A definition the library refuses stays open with the reason
/// and the focus on the part to correct. `saved` runs with the tag's identity once it is
/// stored, by when the grids have its column.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    tags: &Rc<CustomTags>,
    editing: Option<&CustomTag>,
    saved: impl Fn(CustomId) + 'static,
) {
    let content = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let dialog = gtk::Window::builder()
        .title(if editing.is_some() {
            "Edit Custom Tag"
        } else {
            "Add Custom Tag"
        })
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(520)
        .child(&content)
        .build();
    let form = Form::build(&content, editing);
    dialog.set_default_widget(Some(&form.save));
    form.follow_edits(editing.is_none());
    form.cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| dialog.close()
    ));
    let editing = editing.map(|tag| tag.id);
    form.save.clone().connect_clicked(glib::clone!(
        #[weak]
        dialog,
        #[strong]
        tags,
        move |_| {
            let draft = form.draft();
            let result = match editing {
                Some(id) => tags.update(id, &draft),
                None => tags.add(&draft).map_err(Refused::from),
            };
            match result {
                Ok(tag) => {
                    dialog.close();
                    saved(tag.id);
                }
                Err(error) => form.show_error(&error),
            }
        }
    ));
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        dialog,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key == gdk::Key::Escape {
                dialog.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    ));
    dialog.add_controller(keys);
    dialog.present();
}

impl Form {
    /// Lay out a labelled entry for the name and for each location's key, an explanation, a
    /// line for the reason a definition is refused, and the buttons.
    fn build(content: &gtk::Grid, editing: Option<&CustomTag>) -> Self {
        let draft = editing.map_or_default(CustomTag::draft);
        let mut row = 0;
        let mut field = |label: &str, text: &str, placeholder: &str| {
            let label = gtk::Label::builder()
                .label(label)
                .use_underline(true)
                .xalign(0.0)
                .build();
            let entry = gtk::Entry::builder()
                .text(text)
                .placeholder_text(placeholder)
                .hexpand(true)
                .activates_default(true)
                .build();
            label.set_mnemonic_widget(Some(&entry));
            entry.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
            content.attach(&label, 0, row, 1, 1);
            content.attach(&entry, 1, row, 1, 1);
            row += 1;
            entry
        };
        let name = field("_Name", &draft.name, "The column title");
        let keys = Location::ALL.map(|location| {
            field(
                &format!("_{}", location.title()),
                &draft.locations[location as usize],
                example(location),
            )
        });
        let mut note = "Each kind of file stores the tag under a key of its own. A kind of file \
                        whose key is empty does not store the tag."
            .to_owned();
        if editing.is_some() {
            note.push_str(
                " Changing a key does not move the values files already store under the old one.",
            );
        }
        let text = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .wrap(true)
                .max_width_chars(60)
                .xalign(0.0)
                .build()
        };
        content.attach(&text(&note), 0, row, 2, 1);
        let message = text("");
        message.set_visible(false);
        message.add_css_class("error");
        content.attach(&message, 0, row + 1, 2, 1);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label("Cancel");
        let save = gtk::Button::with_mnemonic("_Save");
        buttons.append(&cancel);
        buttons.append(&save);
        content.attach(&buttons, 0, row + 2, 2, 1);
        Self {
            name,
            keys,
            message,
            reported: Rc::default(),
            cancel,
            save,
        }
    }

    /// Drop a reported error once the part it is about changes. With `fill`, as for a new
    /// tag, the keys also follow the name until the user writes one of their own.
    fn follow_edits(&self, fill: bool) {
        // Weak, as each entry's handler names the others.
        let entries: Rc<[glib::WeakRef<gtk::Entry>]> = std::iter::once(&self.name)
            .chain(&self.keys)
            .map(ObjectExt::downgrade)
            .collect();
        let clear = glib::clone!(
            #[strong(rename_to = reported)]
            self.reported,
            #[weak(rename_to = message)]
            self.message,
            move |changed: Part| {
                let about = match (reported.get(), changed) {
                    // The keys are wrong together, so a change to any of them answers it.
                    (Some(Part::Locations), Part::Location(_)) => true,
                    (part, changed) => part == Some(changed),
                };
                if about {
                    reported.set(None);
                    let entries: Vec<_> =
                        entries.iter().filter_map(glib::WeakRef::upgrade).collect();
                    clear_error(&entries, &message);
                }
            }
        );
        let filling = Rc::new(Cell::new(false));
        for (key, location) in self.keys.iter().zip(Location::ALL) {
            let written = Rc::new(Cell::new(!fill));
            key.connect_changed(glib::clone!(
                #[strong]
                filling,
                #[strong]
                written,
                #[strong]
                clear,
                move |_| {
                    if !filling.get() {
                        written.set(true);
                    }
                    clear(Part::Location(location));
                }
            ));
            self.name.connect_changed(glib::clone!(
                #[strong]
                filling,
                #[weak]
                key,
                move |name| {
                    if !written.get() {
                        filling.set(true);
                        key.set_text(&location.default_for(&name.text()));
                        filling.set(false);
                    }
                }
            ));
        }
        self.name.connect_changed(move |_| clear(Part::Name));
    }

    fn draft(&self) -> Draft {
        Draft {
            name: self.name.text().into(),
            locations: self.keys.each_ref().map(|key| key.text().into()),
        }
    }

    /// Show why the definition was refused and move to the entry to correct. An earlier
    /// error gives way, wherever it was.
    fn show_error(&self, error: &Refused) {
        let entries: Vec<_> = std::iter::once(&self.name)
            .chain(&self.keys)
            .cloned()
            .collect();
        clear_error(&entries, &self.message);
        let (part, wrong) = match error {
            Refused::Library(Error::InvalidCustomTag(invalid)) => {
                let wrong = match invalid.part {
                    Part::Name => &self.name,
                    Part::Location(location) => &self.keys[location as usize],
                    Part::Locations => &self.keys[0],
                };
                (Some(invalid.part), Some(wrong))
            }
            // Restoring the keys answers it, and no single entry is wrong.
            Refused::PendingEdits(_) => (Some(Part::Locations), None),
            Refused::Library(_) => (None, None),
        };
        self.reported.set(part);
        let text = error.to_string();
        self.message.set_text(&text);
        self.message.set_visible(true);
        self.message
            .announce(&text, AccessibleAnnouncementPriority::Medium);
        if let Some(entry) = wrong {
            entry.add_css_class("error");
            entry.update_state(&[State::Invalid(AccessibleInvalidState::True)]);
            // `Relation::ErrorMessage` passes a list, which GTK before 4.16 rejects.
            entry.update_relation(&[Relation::DescribedBy(&[self.message.upcast_ref()])]);
            entry.grab_focus();
        }
    }
}

/// Hide the reason and unmark whichever entry it was about.
fn clear_error(entries: &[gtk::Entry], message: &gtk::Label) {
    for entry in entries {
        if entry.has_css_class("error") {
            entry.remove_css_class("error");
            entry.reset_state(AccessibleState::Invalid);
            entry.reset_relation(gtk::AccessibleRelation::DescribedBy);
        }
    }
    message.set_visible(false);
}
