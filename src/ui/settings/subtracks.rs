//! The page about where the Subtrack Editor saves the songs in a recording.

use std::rc::Rc;

use gtk::{glib, prelude::*};
use media_organizer::tr;

use super::{
    Settings,
    dialog::{Category, Draft, Page, heading, note},
    flag,
};
use crate::ui::dialog;

const BESIDE: (&str, &str) = ("Subtracks", "new-in-cue-files");

pub(super) fn load(file: &glib::KeyFile) -> Option<bool> {
    flag(file, BESIDE)
}

pub(super) fn store(beside: bool, file: &glib::KeyFile) {
    file.set_boolean(BESIDE.0, BESIDE.1, beside);
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&heading(tr!("Where new subtracks are saved")));
    let tags = dialog::option(
        &content,
        tr!("In the _tags of the audio file"),
        &note(tr!(
            "They cannot get separated from it. A file whose tags have no place for them gets a \
             CUE file."
        )),
    );
    let beside = dialog::option(
        &content,
        tr!("In a _CUE file beside it"),
        &note(tr!(
            "The audio file stays as it is. The CUE file has the same name, such as Concert.cue \
             for Concert.flac."
        )),
    );
    beside.set_group(Some(&tags));
    content.append(&note(tr!(
        // Translators: Edit Subtracks is the name of a command and of its window.
        "This is what Edit Subtracks starts with for a file that has no subtracks yet. Choose \
         something else there for a single file. A file that has subtracks keeps them where they \
         are until you change that there."
    )));
    beside.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |beside| {
            let beside = beside.is_active();
            draft.change(|settings| settings.subtracks_beside = beside);
        }
    ));
    Page {
        category: Category::Tagging,
        key: "subtracks",
        name: tr!("Subtracks"),
        content,
        show: Box::new(glib::clone!(
            #[weak]
            draft,
            move || {
                let chosen = draft.read(|settings| settings.subtracks_beside);
                [&tags, &beside][usize::from(chosen)].set_active(true);
            }
        )),
        reset: Box::new(|settings| {
            settings.subtracks_beside = Settings::default().subtracks_beside;
        }),
    }
}
