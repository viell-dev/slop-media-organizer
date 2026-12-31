//! Close the app and have it start again.

use std::rc::Rc;

use gtk::prelude::*;
use media_organizer::{tr, update::Next};

use super::Library;
use crate::ui::{dialog, settings::Restart};

impl Library {
    /// What starts the app again from the settings, if they are open over the main window. Another
    /// window can have work that would have to end first.
    pub(super) fn restarts_from(&self, window: &gtk::Window) -> Option<Restart> {
        let own = self.window.upgrade()?;
        if own.upcast_ref::<gtk::Window>() != window {
            return None;
        }
        let library = self.this.clone();
        Some(Rc::new(move |dialog, keep| {
            if let Some(library) = library.upgrade() {
                library.restart_after(Some(dialog), keep);
            }
        }))
    }

    /// Start the app again if `keep` has stored what that is for. The user has asked
    /// for it in `dialog`, or in the main window. Return whether it starts again.
    pub(super) fn restart_after(
        &self,
        dialog: Option<&gtk::Window>,
        keep: impl FnOnce() -> bool,
    ) -> bool {
        // If a new version waits for a restart, it starts now. On Windows, only that installs it.
        let updated = self.updates.as_ref().and_then(|updates| updates.next());
        match updated.map_or_else(Next::same, Ok) {
            Ok(next) => keep() && self.restart(next, dialog),
            Err(reason) => {
                let own = self.window.upgrade().map(Cast::upcast);
                if let Some(window) = dialog.cloned().or(own) {
                    dialog::refuse(&window, tr!("Could not restart the app"), &reason);
                }
                false
            }
        }
    }

    /// Close the app as its close button does, and have it start again as `next`. The user has
    /// asked for it in `dialog`, or in the main window. Return whether it starts again.
    pub(super) fn restart(&self, next: Next, dialog: Option<&gtk::Window>) -> bool {
        if let Some(dialog) = dialog {
            dialog.close();
            // GTK 4.14 uses the parent once more when it frees this window, which can be later.
            dialog.set_transient_for(None::<&gtk::Window>);
        }
        let Some(window) = self.window.upgrade() else {
            return false;
        };
        window.close();
        // It stays if the tag editor has opened meanwhile, which only closes then.
        if window.is_visible() {
            return false;
        }
        if let Some(ending) = self.ending.get() {
            ending.next.replace(Some(next));
        }
        true
    }
}
