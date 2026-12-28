//! Noticing when a text field loses the end of a long text.
//!
//! GTK's text fields hold just under 64 KiB and leave out what does not fit without telling anyone.

use std::{cell::Cell, rc::Rc};

use gtk::prelude::*;

/// A length in bytes that a field can hold for certain. GTK's own limit is four more, but it leaves
/// out a character that would cross it, so a text that was cut can be up to three bytes below that.
const LONGEST: usize = 65_530;

/// Whether a field can hold the whole text.
pub(in crate::ui) fn fits(text: &str) -> bool {
    text.len() <= LONGEST
}

/// Keep track of whether a field may have left something out. That stays missing when other text is
/// deleted, until all of it is.
pub(in crate::ui) fn watch(entry: &gtk::Entry) -> Rc<Cell<bool>> {
    let cut = Rc::new(Cell::new(false));
    entry.connect_changed({
        let cut = cut.clone();
        move |entry| {
            let text = entry.text();
            cut.set(!fits(&text) || (cut.get() && !text.is_empty()));
        }
    });
    cut
}
