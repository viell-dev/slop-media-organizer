//! Texts in which a space at the end matters, where it is easy to miss.

use gtk::{pango, prelude::*};
use slop_media_organizer::folder::names::visible;

/// Show spaces as a symbol.
pub(super) fn shown() -> pango::AttrList {
    let attributes = pango::AttrList::new();
    attributes.insert(pango::AttrInt::new_show(pango::ShowFlags::SPACES));
    attributes
}

/// A field that shows spaces, and describes its text with them.
pub(super) fn entry() -> gtk::Entry {
    let entry = gtk::Entry::builder().hexpand(true).build();
    let describe = |entry: &gtk::Entry| {
        let text = entry.text();
        // The placeholder of an empty field is no such text.
        entry.set_attributes(&if text.is_empty() {
            pango::AttrList::new()
        } else {
            shown()
        });
        let about = visible(&text);
        entry.update_property(&[gtk::accessible::Property::Description(&about)]);
    };
    describe(&entry);
    entry.connect_changed(describe);
    entry
}
