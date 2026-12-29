//! Having the library forget files that are not in their place. Nothing on any drive changes.

use std::{fmt::Write as _, rc::Rc};

use gtk::glib;
use media_organizer::library::{Entry, FileId, Presence};

use super::{Library, worker::Job};
use crate::ui::editor::count;

/// What the user is told about files that the library is to forget.
fn detail(files: &[Rc<Entry>]) -> String {
    let these = if files.len() == 1 {
        "this file"
    } else {
        "these files"
    };
    let mut detail = format!("The library forgets {these}. Nothing on your drives changes.");
    let away = files.iter();
    let away = away.filter(|file| file.presence == Presence::Unreachable);
    let away = away.count();
    if away > 0 {
        let come = count(
            away,
            "file is not reachable at the moment, and comes",
            "files are not reachable at the moment, and come",
        );
        let _ = write!(
            detail,
            "\n\n{come} back with the next refresh once the drive is there."
        );
    }
    let kept = files.iter().filter(|file| !file.kept.is_empty()).count();
    if kept > 0 {
        let files = count(kept, "file", "files");
        let _ = write!(
            detail,
            "\n\nOnly the library has some values of {files}. They are lost, and do not come back \
             with a refresh."
        );
    }
    detail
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
        let what = count(files.len(), "unavailable file", "unavailable files");
        if self.agrees(&what, detail(&files), "Cancel").await {
            let files = files.iter().map(|file| file.id).collect();
            // A long refresh does not keep them in the list until it is done.
            self.send_first(Job::Forget(files));
        }
    }

    /// Ask whether to forget missing files for which only the library has some values.
    pub(super) async fn forget_spared(self: Rc<Self>, files: Vec<FileId>) {
        let (these, them) = match files.len() {
            1 => ("this file", "it"),
            _ => ("these files", "them"),
        };
        let what = count(files.len(), "missing file", "missing files");
        let detail = format!(
            "The library has values that did not fit into the tags of {these}. They are nowhere \
             else, and are lost if you remove {them}.",
        );
        if self.agrees(&what, detail, "Keep").await {
            self.send(Job::Forget(files));
        }
    }

    /// Whether the user wants to remove `what` from the library, and not to `keep` it.
    async fn agrees(&self, what: &str, detail: String, keep: &str) -> bool {
        let dialog = gtk::AlertDialog::builder()
            .modal(true)
            .message(format!("Remove {what} from the library?"))
            .detail(detail)
            .buttons([keep, "Remove from Library"])
            .cancel_button(0)
            .default_button(0)
            .build();
        dialog.choose_future(self.window.upgrade().as_ref()).await == Ok(1)
    }
}
