//! The Files table has a single layout until there is more than one library. While it has
//! several, keep them together in memory so that browsing never waits for a settings file.

use std::{collections::HashMap, path::Path};

use gtk::glib;
use media_organizer::{
    grid::{FieldId, Grid},
    library::LibraryId,
};

use super::{Arrangement, LAYOUT, Layout, Presets, WIDTHS, key_file};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::ui) enum FileView {
    Collection,
    Library(LibraryId),
    Device,
    Tags,
}

pub(super) fn groups(view: Option<FileView>) -> (String, String) {
    let name = match view {
        None => return (LAYOUT.into(), WIDTHS.into()),
        Some(FileView::Collection) => "Collection".into(),
        Some(FileView::Library(LibraryId(id))) => format!("Library {id}"),
        Some(FileView::Device) => "Device".into(),
        Some(FileView::Tags) => "Tags".into(),
    };
    (format!("{LAYOUT} {name}"), format!("{WIDTHS} {name}"))
}

/// The layout being left. Its most recent change may not have reached disk yet.
pub(in crate::ui) struct Current<'a> {
    pub(in crate::ui) grid: &'a Grid,
    pub(in crate::ui) presets: &'a Presets<Arrangement>,
    pub(in crate::ui) widths: &'a HashMap<FieldId, i32>,
}

impl Current<'_> {
    fn store(&self, file: &glib::KeyFile, view: FileView) {
        Layout::write(file, Some(view), self.grid, self.presets, self.widths);
    }
}

#[derive(Default)]
pub(in crate::ui) struct FileLayouts {
    /// None while a single library shares its columns with every view.
    active: Option<FileView>,
    saved: Option<glib::KeyFile>,
    libraries: Vec<LibraryId>,
}

impl FileLayouts {
    pub(in crate::ui) fn separate(&self) -> bool {
        self.active.is_some()
    }

    /// Keep surviving layouts by ID. Start new ones with exactly what is on screen now.
    /// Return the layout to use instead of carrying the current one over, and whether the file
    /// needs updating because libraries were created or removed.
    pub(in crate::ui) fn choose(
        &mut self,
        path: &Path,
        view: FileView,
        libraries: &[LibraryId],
        current: &Current<'_>,
        next: &Grid,
    ) -> (Option<Layout>, bool) {
        if libraries.len() == 1 && self.active.is_none()
            || self.active == Some(view) && self.libraries == libraries
        {
            return (None, false);
        }
        let file = self.saved.get_or_insert_with(|| key_file::read(path));
        // If the index failed to open, only This device works. Its settings must not replace
        // those of the libraries that could not be listed.
        if libraries.is_empty() && !file.has_group(&groups(Some(FileView::Device)).0) {
            return (None, false);
        }
        if let Some(previous) = self.active {
            current.store(file, previous);
        }
        let read = |view| Layout::read(file, Some(view), current.presets.clone(), next);
        if let [only] = libraries {
            let layout = read(FileView::Library(*only));
            *self = Self::default();
            return (Some(layout), true);
        }
        let mut changed = false;
        if libraries != self.libraries {
            for id in self.libraries.iter().filter(|id| !libraries.contains(id)) {
                let (layout, widths) = groups(Some(FileView::Library(*id)));
                let _ = file.remove_group(&layout);
                let _ = file.remove_group(&widths);
                changed = true;
            }
            let shared = [FileView::Collection, FileView::Device, FileView::Tags];
            let own = libraries.iter().copied().map(FileView::Library);
            for item in own.chain(shared) {
                if !file.has_group(&groups(Some(item)).0) {
                    current.store(file, item);
                    changed = true;
                }
            }
            self.libraries = libraries.to_vec();
        }
        self.active = Some(view);
        (Some(read(view)), changed)
    }

    pub(in crate::ui) fn save(&self, path: &Path, current: &Current<'_>) -> Result<(), String> {
        if let (Some(file), Some(view)) = (&self.saved, self.active) {
            current.store(file, view);
            key_file::save(path, file)
        } else {
            Layout::save(path, current.grid, current.presets, current.widths)
        }
    }
}
