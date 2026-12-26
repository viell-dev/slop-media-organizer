use std::rc::Rc;

use super::super::{Library, Paths};
use crate::ui::appearance::Style;

/// Stands in for the settings of Windows, which a test cannot change for itself alone.
pub(super) struct Portal(Rc<Style>);

impl Portal {
    pub(super) fn start(library: &Library, _paths: &Paths) -> Self {
        Self(Rc::clone(&library.style))
    }

    pub(super) fn prefer_dark(&self, dark: bool) {
        self.0.prefer_dark(dark);
    }
}
