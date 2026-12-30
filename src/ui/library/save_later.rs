//! Keep settings while the window is open, including when a desktop ends the session
//! without asking the window to close.

use std::{
    cell::Cell,
    rc::{Rc, Weak},
    time::Duration,
};

use gtk::glib;

/// One timer for the changes that go into the same file. A drag of a slider
/// or the edge of a panel starts the wait over at every step.
pub(super) struct SaveLater {
    timer: Cell<Option<glib::SourceId>>,
    save: Box<dyn Fn()>,
}

impl SaveLater {
    pub(super) fn new<T: 'static>(owner: &Weak<T>, save: fn(&T)) -> Rc<Self> {
        let owner = owner.clone();
        Rc::new(Self {
            timer: Cell::default(),
            save: Box::new(move || {
                if let Some(owner) = owner.upgrade() {
                    save(&owner);
                }
            }),
        })
    }

    pub(super) fn later(self: &Rc<Self>) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
        }
        let this = Rc::clone(self);
        let timer = glib::timeout_add_local_once(Duration::from_millis(500), move || {
            this.timer.take();
            (this.save)();
        });
        self.timer.set(Some(timer));
    }

    /// Do not lose the last change when the user closes the window right away.
    pub(super) fn flush(&self) {
        if let Some(timer) = self.timer.take() {
            timer.remove();
            (self.save)();
        }
    }
}
