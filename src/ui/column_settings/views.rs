//! Files and Edit Tags each have a shared layout and one for every additional library.
//! Keep the layouts in memory so that browsing never waits for a settings file.

use std::{collections::HashMap, path::Path};

use gtk::glib;
use media_organizer::{
    grid::{FieldId, Grid},
    library::LibraryId,
};

use super::{Arrangement, LAYOUT, Layout, Presets, WIDTHS, key_file, sort_order};

/// Where the table was opened. Only a library after the first, or a folder in it, has its own
/// columns. The libraries are in creation order, even when Navigation has another order.
#[derive(Default, Eq, PartialEq)]
pub(in crate::ui) struct FileView {
    pub(in crate::ui) additional: Option<LibraryId>,
    pub(in crate::ui) libraries: Vec<LibraryId>,
}

pub(super) fn groups(view: Option<LibraryId>) -> (String, String) {
    match view {
        None => (LAYOUT.into(), WIDTHS.into()),
        Some(LibraryId(id)) => (
            format!("{LAYOUT} Library {id}"),
            format!("{WIDTHS} Library {id}"),
        ),
    }
}

/// Through beta.3, the first library also had separate columns. Keep those as the shared ones,
/// even on a start that goes straight to a folder of another library.
fn migrate(file: &glib::KeyFile, first: LibraryId) -> bool {
    let (layout, widths) = groups(Some(first));
    if !file.has_group(&layout) {
        return false;
    }
    for (old, shared) in [(&layout, LAYOUT), (&widths, WIDTHS)] {
        let _ = file.remove_group(shared);
        for key in file.keys(old).unwrap_or_default() {
            if key != "sort"
                && let Ok(value) = file.value(old, &key)
            {
                file.set_value(shared, &key, &value);
            }
        }
        let _ = file.remove_group(old);
        for view in ["Collection", "Device", "Tags"] {
            let _ = file.remove_group(&format!("{shared} {view}"));
        }
    }
    true
}

/// The layout being left. Its most recent change may not have reached disk yet.
pub(in crate::ui) struct Current<'a> {
    pub(in crate::ui) grid: &'a Grid,
    pub(in crate::ui) presets: &'a Presets<Arrangement>,
    pub(in crate::ui) widths: &'a HashMap<FieldId, i32>,
}

impl Current<'_> {
    fn store(&self, file: &glib::KeyFile, view: Option<LibraryId>) {
        Layout::write(file, view, self.grid, self.presets, self.widths);
    }
}

#[derive(Default)]
pub(in crate::ui) struct FileLayouts {
    active: FileView,
    saved: Option<glib::KeyFile>,
    /// The shared sorting follows us back to the shared columns, but never goes to disk.
    shared_sort: String,
}

impl FileLayouts {
    pub(in crate::ui) fn separate(&self) -> bool {
        self.active.additional.is_some()
    }

    /// Keep surviving layouts by ID. Start new ones with exactly what is on screen now.
    /// Return the layout to use instead of carrying the current one over, and whether the file
    /// needs updating because libraries were created or removed.
    pub(in crate::ui) fn choose(
        &mut self,
        path: &Path,
        view: FileView,
        current: &Current<'_>,
        next: &Grid,
    ) -> (Option<Layout>, bool) {
        let Some((&first, others)) = view.libraries.split_first() else {
            // The index failed to open. Leave the groups of the unknown libraries alone.
            return (None, false);
        };
        if self.active == view {
            return (None, false);
        }
        let file = self.saved.get_or_insert_with(|| key_file::read(path));
        let mut changed = self.active.libraries.is_empty() && migrate(file, first);
        if !changed {
            current.store(file, self.active.additional);
            if self.active.additional.is_none() {
                self.shared_sort = sort_order(current.grid);
            }
        }
        if view.libraries != self.active.libraries {
            for group in file.groups() {
                if let Some(id) = group
                    .strip_prefix("Layout Library ")
                    .and_then(|id| id.parse().ok())
                    && !others.contains(&LibraryId(id))
                {
                    let _ = file.remove_group(&group);
                    let _ = file.remove_group(&groups(Some(LibraryId(id))).1);
                    changed = true;
                }
            }
            for &id in others {
                if !file.has_group(&groups(Some(id)).0) {
                    current.store(file, Some(id));
                    changed = true;
                }
            }
        }
        let layout = Layout::read(
            file,
            view.additional,
            &self.shared_sort,
            current.presets.clone(),
            next,
        );
        self.active = view;
        (Some(layout), changed)
    }

    pub(in crate::ui) fn save(&self, path: &Path, current: &Current<'_>) -> Result<(), String> {
        if let Some(file) = &self.saved {
            current.store(file, self.active.additional);
            key_file::save(path, file)
        } else {
            Layout::save(path, current.grid, current.presets, current.widths)
        }
    }
}
