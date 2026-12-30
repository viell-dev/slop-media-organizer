//! The page about newer versions of the app. Not every copy of the app has it.

use std::rc::Rc;

use gtk::{glib, prelude::*};
use media_organizer::tr;

use super::{
    Settings,
    dialog::{Category, Draft, Page, note},
    flag,
};
use crate::ui::{dialog, library::Updates};

const LOOK: (&str, &str) = ("Updates", "look");

pub(super) fn load(file: &glib::KeyFile) -> Option<bool> {
    flag(file, LOOK)
}

pub(super) fn store(look: bool, file: &glib::KeyFile) {
    file.set_boolean(LOOK.0, LOOK.1, look);
}

/// The page, with what is known about this version and newer ones.
pub(super) fn page(draft: &Rc<Draft>, updates: &Rc<Updates>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let about = note("");
    updates.describe_in(&about);
    let check = gtk::Button::builder()
        .label(tr!("Check for _Updates"))
        .use_underline(true)
        .halign(gtk::Align::Start)
        .build();
    check.connect_clicked(glib::clone!(
        #[weak]
        updates,
        move |_| updates.check()
    ));
    content.append(&about);
    content.append(&check);
    let look = dialog::option(
        &content,
        tr!("Check _automatically"),
        &note(tr!(
            "When the app starts, and once a day while it is open. A button in the title bar then \
             offers a new version. It is only installed if you choose that. The app asks GitHub \
             for the list of versions, and sends nothing about your library."
        )),
    );
    look.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |look| {
            let look = look.is_active();
            draft.change(|settings| settings.updates = look);
        }
    ));
    Page {
        // Translators: A group of pages in the settings, for this app itself.
        category: Category::App,
        key: "updates",
        name: tr!("Updates"),
        content,
        show: Box::new(glib::clone!(
            #[weak]
            draft,
            move || look.set_active(draft.read(|settings| settings.updates))
        )),
        reset: Box::new(|settings| settings.updates = Settings::default().updates),
    }
}
