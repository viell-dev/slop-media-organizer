//! Whether the files in the subfolders of the chosen folder are listed too, as a command.

use gtk::{gio, prelude::*};

/// A command of the window that can be on, which the menus of folders show as a check mark.
#[derive(Clone)]
pub(in crate::ui::library) struct Subfolders(pub(in crate::ui::library) gio::SimpleAction);

impl Subfolders {
    pub(super) fn new(on: bool) -> Self {
        let action = gio::SimpleAction::new_stateful("include-subfolders", None, &on.to_variant());
        Self(action)
    }

    pub(in crate::ui::library) fn is_active(&self) -> bool {
        self.0.state().and_then(|state| state.get()) == Some(true)
    }

    pub(in crate::ui::library) fn set_active(&self, on: bool) {
        if self.is_active() != on {
            self.0.set_state(&on.to_variant());
        }
    }

    #[cfg(test)]
    pub(in crate::ui::library) fn is_sensitive(&self) -> bool {
        self.0.is_enabled()
    }

    pub(super) fn set_sensitive(&self, sensitive: bool) {
        self.0.set_enabled(sensitive);
    }

    pub(super) fn connect_toggled(&self, toggled: impl Fn() + 'static) {
        self.0.connect_state_notify(move |_| toggled());
    }
}
