//! The page about the entry in the application menu. Only an AppImage has it, as every other copy of
//! the app comes with one.

use std::rc::Rc;

use gtk::{glib, prelude::*};
use media_organizer::{
    menu_entry::{MenuEntry, Opens},
    tr,
};

use super::{
    Settings,
    dialog::{Category, Draft, Page, note},
};
use crate::ui::dialog;

pub(super) fn page(draft: &Rc<Draft>, entry: &MenuEntry) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let about = note(&about(entry));
    let option = dialog::option(&content, tr!("Show in the application _menu"), &about);
    option.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |option| {
            let wanted = option.is_active();
            draft.change(|settings| settings.in_menu = wanted);
        }
    ));
    // Applying the settings can change what the entry opens.
    let entry = entry.clone();
    draft.connect_changed(move |_| about.set_text(&self::about(&entry)));
    Page {
        category: Category::App,
        key: "menu-entry",
        name: tr!("Application Menu"),
        content,
        show: Box::new(glib::clone!(
            #[weak]
            draft,
            move || option.set_active(draft.read(|settings| settings.in_menu))
        )),
        reset: Box::new(|settings| settings.in_menu = Settings::default().in_menu),
    }
}

fn about(entry: &MenuEntry) -> String {
    let app = entry.app().display();
    let about = tr!(
        // Translators: {app} is the path of this app.
        "Your desktop then lists Media Organizer with its other apps and offers it for songs and \
         videos, for you only. The entry opens {app}. If you move this file, turn this on again from \
         its new place.",
        app
    );
    let Opens::Other(program) = entry.opens() else {
        return about;
    };
    let replaces = tr!(
        // Translators: “This copy” is this copy of the app. {program} is a path.
        "There is an entry already that this copy has not made. It opens {program}. If you turn \
         this on, it is replaced.",
        program
    );
    format!("{about}\n\n{replaces}")
}
