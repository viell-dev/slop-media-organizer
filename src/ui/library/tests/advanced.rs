//! **Settings**: the lock over the pages that decide what is written to the files.

use std::fs;

use gtk::{AccessibleRelation, prelude::*};

use super::{Library, Paths, button, respond, settings::Dialog, wait_for};
use crate::ui::settings::Settings;

const PAGES: [&str; 2] = ["Metadata in Files", "Tag Mapping"];

fn unlock(dialog: &Dialog) -> Option<gtk::Button> {
    let mut buttons = dialog.page::<gtk::Button>().into_iter();
    buttons.find(|button| button.label().as_deref() == Some("_Unlock Advanced Settings…"))
}

/// Whether the settings of the page in view are there. The first page has choices, the other a
/// list.
fn shown(dialog: &Dialog) -> bool {
    let choices = dialog.page::<gtk::DropDown>().into_iter();
    let lists = dialog.page::<gtk::ListBox>().into_iter();
    let widgets = choices.map(gtk::DropDown::upcast::<gtk::Widget>);
    let mut widgets = widgets.chain(lists.map(gtk::ListBox::upcast));
    widgets.any(|widget| widget.is_mapped())
}

/// Both pages are locked until the user says so twice. That holds for good, also without
/// **Apply**.
pub(super) fn lock(library: &Library, paths: &Paths) {
    let dialog = Dialog::open(library);
    let reset = dialog.button("_Reset Page");
    for page in PAGES {
        dialog.choose(page);
        assert!(!shown(&dialog));
        assert!(!reset.is_sensitive(), "nobody would see what it does");
        let unlock = unlock(&dialog).unwrap();
        let described = AccessibleRelation::DescribedBy;
        assert!(gtk::test_accessible_has_relation(&unlock, described));
        unlock.emit_clicked();
        respond("Cancel");
        assert!(!shown(&dialog) && !paths.settings.exists());
    }
    dialog.choose("Tags");
    assert!(reset.is_sensitive() && shown(&dialog));
    dialog.choose(PAGES[0]);
    let locked = unlock(&dialog).unwrap().downgrade();
    dialog.button("_Close").emit_clicked();
    wait_for(|| !dialog.window.is_visible());
    drop((dialog, reset));
    wait_for(|| locked.upgrade().is_none());

    let dialog = Dialog::open(library);
    dialog.choose(PAGES[1]);
    // If it cannot be stored, the pages stay locked and the dialog says why.
    let asked = unlock(&dialog).unwrap();
    fs::create_dir_all(&paths.settings).unwrap();
    asked.emit_clicked();
    respond("Unlock");
    respond("_Close");
    assert!(!shown(&dialog));
    fs::remove_dir(&paths.settings).unwrap();

    asked.grab_focus();
    asked.emit_clicked();
    respond("Unlock");
    wait_for(|| shown(&dialog));
    assert!(unlock(&dialog).is_none());
    assert!(dialog.button("_Reset Page").is_sensitive());
    let list = dialog.page::<gtk::ListBox>().remove(0);
    let focus = gtk::prelude::RootExt::focus(&dialog.window).unwrap();
    assert_eq!(focus, list.selected_row().unwrap(), "it goes on there");
    assert!(
        button(dialog.window.upcast_ref(), "_Cancel").is_none(),
        "there is nothing to apply or cancel"
    );
    dialog.choose(PAGES[0]);
    assert!(shown(&dialog));

    // It is stored, and no other setting is.
    let stored = fs::read_to_string(&paths.settings).unwrap();
    assert_eq!(stored, "[Advanced]\nunlocked=true\n");
    assert_eq!(Settings::load(&paths.settings), Settings::default());
    dialog.button("_Close").emit_clicked();
    wait_for(|| !dialog.window.is_visible());

    let dialog = Dialog::open(library);
    for page in PAGES {
        dialog.choose(page);
        assert!(shown(&dialog));
        dialog.button("_Reset Page").emit_clicked();
        assert!(shown(&dialog), "a reset does not lock it again");
    }
    dialog.button("_Close").emit_clicked();
    wait_for(|| !dialog.window.is_visible());
}
