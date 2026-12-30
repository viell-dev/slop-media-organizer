//! Having the library forget files that are not in their place. Nothing on any drive changes.

use std::rc::Rc;

use gtk::glib;
use media_organizer::{
    library::{Entry, FileId, Presence},
    tr, tr_count,
};

use super::{Library, worker::Job};

/// What the user is told about files that the library is to forget.
fn detail(files: &[Rc<Entry>]) -> String {
    let forgets = if files.len() == 1 {
        tr!("The library forgets this file. Nothing on your drives changes.")
    } else {
        tr!("The library forgets these files. Nothing on your drives changes.")
    };
    let mut detail = vec![forgets.to_owned()];
    let away = files.iter();
    let away = away.filter(|file| file.presence == Presence::Unreachable);
    let away = away.count();
    if away > 0 {
        detail.push(tr_count!(
            "{files} file is not reachable at the moment, and comes back with the next refresh \
             once the drive is there.",
            "{files} files are not reachable at the moment, and come back with the next refresh \
             once the drive is there.",
            files = away
        ));
    }
    let kept = files.iter().filter(|file| !file.kept.is_empty()).count();
    if kept > 0 {
        detail.push(tr_count!(
            "Only the library has some values of {files} file. They are lost, and do not come \
             back with a refresh.",
            "Only the library has some values of {files} files. They are lost, and do not come \
             back with a refresh.",
            files = kept
        ));
    }
    detail.join("\n\n")
}

impl Library {
    /// Ask whether to forget the selected files that are unavailable.
    pub(super) fn forget_selection(self: &Rc<Self>) {
        let Some(selection) = self.selected_files() else {
            return;
        };
        let files = selection.files.into_iter().map(|(file, _)| file);
        let files: Vec<_> = files
            .filter(|file| file.presence != Presence::Found)
            .collect();
        if !files.is_empty() {
            glib::spawn_future_local(Rc::clone(self).ask_to_forget(files));
        }
    }

    async fn ask_to_forget(self: Rc<Self>, files: Vec<Rc<Entry>>) {
        let question = tr_count!(
            "Remove {files} unavailable file from the library?",
            "Remove {files} unavailable files from the library?",
            files = files.len()
        );
        if self.agrees(&question, &detail(&files), tr!("Cancel")).await {
            let files = files.iter().map(|file| file.id).collect();
            // A long refresh does not keep them in the list until it is done.
            self.send_first(Job::Forget(files));
        }
    }

    /// Ask whether to forget missing files for which only the library has some values.
    pub(super) async fn forget_spared(self: Rc<Self>, files: Vec<FileId>) {
        let question = tr_count!(
            "Remove {files} missing file from the library?",
            "Remove {files} missing files from the library?",
            files = files.len()
        );
        let detail = if files.len() == 1 {
            tr!(
                "The library has values that did not fit into the tags of this file. They are \
                 nowhere else, and are lost if you remove it."
            )
        } else {
            tr!(
                "The library has values that did not fit into the tags of these files. They are \
                 nowhere else, and are lost if you remove them."
            )
        };
        if self.agrees(&question, detail, tr!("Keep")).await {
            self.send(Job::Forget(files));
        }
    }

    /// Ask whether to remove something from the library. The other button says `keep`.
    async fn agrees(&self, question: &str, detail: &str, keep: &str) -> bool {
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(question)
            .detail(detail)
            .buttons([keep, tr!("Remove from Library")])
            .cancel_button(0)
            .default_button(0)
            .build();
        dialog.choose_future(self.window.upgrade().as_ref()).await == Ok(1)
    }
}
