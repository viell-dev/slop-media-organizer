//! Files that show what the fields of a tag are, for the dialog that chooses them.

use std::{path::PathBuf, rc::Rc};

use slop_media_organizer::{
    library::{Entry, Files},
    tags::{Format, Tags},
};

use super::{super::custom_tags::Sample, Library};

impl Library {
    pub(super) fn connect_samples(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.custom_tags
            .connect_samples(move |format, wanted| weak.upgrade()?.sample(format, wanted));
    }

    /// A file of this format, or of any: a selected one, or else the first one that is wanted, or
    /// else the first one.
    pub(super) fn sample(
        &self,
        format: Option<Format>,
        wanted: &dyn Fn(Format, &Tags) -> bool,
    ) -> Option<Sample> {
        let selected = self.canvas.read_grid(|grid| {
            // These can also be files of a folder that is not in the library.
            let files = grid.source::<Files>()?;
            let selected = grid.selected_records().into_iter();
            let mut samples = selected.filter_map(|id| {
                let file = read(files.entry(id), format)?;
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
            let mut files = state.entries.iter().filter_map(|entry| read(entry, format));
            let first = files.next()?;
            if wanted(first.format, first.tags) {
                return sample(first);
            }
            let found = files.find(|file| wanted(file.format, file.tags));
            sample(found.unwrap_or(first))
        })
    }
}

/// A file with its metadata, if that is of a format that was asked for.
struct Found<'a> {
    entry: &'a Entry,
    format: Format,
    tags: &'a Tags,
}

fn read(entry: &Entry, format: Option<Format>) -> Option<Found<'_>> {
    let info = entry.content.info()?;
    format
        .is_none_or(|format| format == info.format)
        .then_some(Found {
            entry,
            format: info.format,
            tags: &info.tags,
        })
}

impl Found<'_> {
    fn sample(&self, path: PathBuf) -> Sample {
        Sample {
            path,
            format: self.format,
            tags: self.tags.clone(),
        }
    }
}
