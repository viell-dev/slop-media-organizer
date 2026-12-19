//! Files that show what the fields of a tag format are, for the dialog that chooses them.

use std::rc::Rc;

use slop_media_organizer::{
    library::{Content, Entry, Files},
    tags::{Items, Location, TagKind},
};

use super::{super::custom_tags::Sample, Library, State};

impl Library {
    pub(super) fn connect_samples(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.custom_tags
            .connect_samples(move |location, wanted| weak.upgrade()?.sample(location, wanted));
    }

    /// A file with a tag of this format, or of any: a selected one, or else the first one that is
    /// wanted, or else the first one.
    fn sample(
        &self,
        location: Option<Location>,
        wanted: &dyn Fn(TagKind, &Items) -> bool,
    ) -> Option<Sample> {
        let selected = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let selected = grid.selected_records().into_iter();
            let mut samples = selected.filter_map(|id| read(files.entry(id), location));
            samples.next()?.sample(&self.state.borrow())
        });
        selected.or_else(|| {
            let state = self.state.borrow();
            let mut files = state
                .entries
                .iter()
                .filter_map(|entry| read(entry, location));
            let first = files.next()?;
            if wanted(first.tag, first.items) {
                return first.sample(&state);
            }
            let found = files.find(|file| wanted(file.tag, file.items));
            found.unwrap_or(first).sample(&state)
        })
    }
}

/// A file with its tag, if that is of a format that was asked for.
struct Found<'a> {
    entry: &'a Entry,
    tag: TagKind,
    items: &'a Items,
}

fn read(entry: &Entry, location: Option<Location>) -> Option<Found<'_>> {
    let Content::Readable(info) = &entry.content else {
        return None;
    };
    let own = info.tag.location()?;
    location
        .is_none_or(|location| location == own)
        .then_some(Found {
            entry,
            tag: info.tag,
            items: &info.items,
        })
}

impl Found<'_> {
    fn sample(self, state: &State) -> Option<Sample> {
        let folder = state.root(self.entry.root)?;
        Some(Sample {
            path: folder.path.join(&self.entry.path),
            tag: self.tag,
            items: self.items.clone(),
        })
    }
}
