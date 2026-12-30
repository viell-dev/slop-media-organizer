//! A picture in the list.

use std::{cell::RefCell, rc::Rc};

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::{
    folder::pictures::{Fate, Shown},
    grid::{Grid, RecordId},
    tr, tr_count, tr_in,
};

use super::{super::split::song, named};
use crate::ui::{cells::Cells, dialog, icons::Icon, picture::Preview};

/// The most songs that a tooltip names.
const MOST_NAMES: usize = 20;

/// The widgets of a picture in the list.
pub(super) struct Row {
    pub(super) number: usize,
    pub(super) widget: gtk::ListBoxRow,
    content: gtk::Box,
    image: gtk::Image,
    name: gtk::Label,
    facts: gtk::Label,
    state: gtk::Label,
    count: gtk::Label,
    files: Rc<RefCell<Vec<RecordId>>>,
}

fn label(classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .xalign(0.0)
        .css_classes(classes.to_vec())
        .build()
}

impl Row {
    pub(super) fn new(number: usize, cells: &Cells) -> Self {
        let lines = |hexpand, spacing| {
            gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .valign(gtk::Align::Center)
                .spacing(spacing)
                .hexpand(hexpand)
                .build()
        };
        let [name, facts, state, count] = [
            &["heading"][..],
            &["dim-label"],
            &["dim-label"],
            &["dim-label"],
        ]
        .map(label);
        dialog::shorten(&name);
        let about = lines(true, 2);
        about.append(&name);
        about.append(&facts);
        let place = lines(false, 2);
        for label in [&state, &count] {
            label.set_xalign(1.0);
            place.append(label);
        }
        let image = gtk::Image::builder()
            .pixel_size(Preview::SIDE)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let content = gtk::Box::builder()
            .spacing(10)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(6)
            .margin_end(6)
            .build();
        content.append(&image);
        content.append(&about);
        content.append(&place);
        let widget = gtk::ListBoxRow::builder()
            .activatable(false)
            .child(&content)
            .build();
        let files = Rc::new(RefCell::new(Vec::new()));
        count.set_has_tooltip(true);
        count.connect_query_tooltip(glib::clone!(
            #[weak]
            cells,
            #[strong]
            files,
            #[upgrade_or]
            false,
            move |_, _, _, _, tooltip| {
                tooltip.set_text(Some(&names(&cells.grid(), &files.borrow())));
                true
            }
        ));
        Self {
            number,
            widget,
            content,
            image,
            name,
            facts,
            state,
            count,
            files,
        }
    }

    pub(super) fn show(&self, shown: &Shown<'_>, total: usize, preview: Option<&Preview>) {
        let set = |label: &gtk::Label, text: &str| {
            if label.text() != text {
                label.set_text(text);
            }
            label.set_visible(!text.is_empty());
        };
        let damage = match shown.damaged {
            files if files == shown.files.len() => tr!("Damaged by Windows").to_owned(),
            files => tr_count!(
                "Damaged by Windows in {files} file",
                "Damaged by Windows in {files} files",
                files
            ),
        };
        let state = match shown.fate {
            Fate::Replaced => tr!("Replaced by the new cover"),
            Fate::Locked(reason) => reason,
            // Translators: Such a picture in a WebM file can be removed, but not changed.
            _ if shown.remove_only => tr!("WebM · Remove only"),
            _ if shown.picture.is_new() => tr_in!("picture", "New"),
            _ if shown.damaged > 0 => &damage,
            _ => "",
        };
        let count = match shown.files.len() {
            _ if total == 1 => String::new(),
            files if files == total => {
                tr_count!("All {total} file", "All {total} files", total)
            }
            files => tr_count!(
                "{files} of {total} file",
                "{files} of {total} files",
                total,
                files
            ),
        };
        let name = shown.picture.name();
        let facts = shown.picture.facts(preview.map(Preview::size)).join(" · ");
        let parts = [&*name, &facts, state, &count].into_iter();
        let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
        self.widget
            .update_property(&[Property::Label(&parts.join(", "))]);
        set(&self.name, &name);
        set(&self.facts, &facts);
        set(&self.state, state);
        set(&self.count, &count);
        match preview {
            Some(preview) => self.image.set_paintable(Some(preview.texture())),
            None => Icon::Picture.show(&self.image),
        }
        let stays = shown.fate == Fate::Stays;
        self.content.set_opacity(if stays { 1.0 } else { 0.55 });
        self.files.replace(shown.files.to_vec());
    }
}

#[cfg(test)]
impl Row {
    pub(super) fn texts(&self) -> [String; 4] {
        let labels = [&self.name, &self.facts, &self.state, &self.count];
        labels.map(|label| label.text().into())
    }
}

/// The names of some songs, one in each line.
fn names(grid: &Grid, files: &[RecordId]) -> String {
    let shown = files.iter().take(MOST_NAMES);
    let mut names: Vec<_> = shown.map(|file| song(grid, named(*file))).collect();
    if files.len() > MOST_NAMES {
        names.push(tr_count!(
            // Translators: The last line below the names of some songs.
            "and {songs} more",
            "and {songs} more",
            songs = files.len() - MOST_NAMES
        ));
    }
    names.join("\n")
}
