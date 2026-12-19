//! Files that show what the fields of a tag format are, for the dialog that chooses them.

use std::{path::PathBuf, rc::Rc};

use slop_media_organizer::{
    library::{Content, Entry, Files},
    tags::{Items, Location, TagKind},
};

use super::{super::custom_tags::Sample, Library};

impl Library {
    pub(super) fn connect_samples(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.custom_tags
            .connect_samples(move |location, wanted| weak.upgrade()?.sample(location, wanted));
    }

    /// A file with a tag of this format, or of any: a selected one, or else the first one that is
    /// wanted, or else the first one.
    pub(super) fn sample(
        &self,
        location: Option<Location>,
        wanted: &dyn Fn(TagKind, &Items) -> bool,
    ) -> Option<Sample> {
        let selected = self.canvas.read_grid(|grid| {
            // These can also be files of a folder that is not in the library.
            let files = grid.source::<Files>()?;
            let selected = grid.selected_records().into_iter();
            let mut samples = selected.filter_map(|id| {
                let file = read(files.entry(id), location)?;
                Some(file.sample(files.path(id)))
            });
            samples.next()
        });
        selected.or_else(|| {
            let state = self.state.borrow();
            let sample = |file: Found<'_>| {
                let folder = state.root(file.entry.root)?;
                Some(file.sample(folder.path.join(&file.entry.path)))
            };
            let mut files = state
                .entries
                .iter()
                .filter_map(|entry| read(entry, location));
            let first = files.next()?;
            if wanted(first.tag, first.items) {
                return sample(first);
            }
            let found = files.find(|file| wanted(file.tag, file.items));
            sample(found.unwrap_or(first))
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
    fn sample(&self, path: PathBuf) -> Sample {
        Sample {
            path,
            tag: self.tag,
            items: self.items.clone(),
        }
    }
}
