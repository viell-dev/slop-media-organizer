//! The app cannot replace itself on Windows, so it looks for no newer versions.

use std::{io, rc::Rc};

use super::Library;

/// The AppImage that the app runs from, which only Linux has.
#[derive(Clone, Debug)]
pub(in crate::ui) enum AppImage {}

impl AppImage {
    pub(super) fn running() -> Option<Self> {
        None
    }

    pub(in crate::ui) fn start(&self) -> io::Error {
        match *self {}
    }
}

/// What the app knows about newer versions.
pub(super) struct Updates {
    pub(super) button: gtk::Button,
    app: AppImage,
}

impl Updates {
    pub(super) fn new(app: AppImage, _: bool) -> Rc<Self> {
        let button = gtk::Button::new();
        Rc::new(Self { button, app })
    }

    pub(super) fn connect_restart(&self, _: impl Fn(AppImage) + 'static) {
        match self.app {}
    }

    pub(super) fn set_wanted(&self, _: bool) {
        match self.app {}
    }

    pub(super) fn about(&self) -> String {
        match self.app {}
    }
}

impl Library {
    #[expect(clippy::unused_self, reason = "there is something to offer on Linux")]
    pub(super) fn offer_update(&self) {}
}
