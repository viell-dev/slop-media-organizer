//! The list of the folders and the file name, each further in than the one before.

use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::{
    rename::{Level, outline},
    tr, tr_in,
};

use super::Editor;
use crate::ui::{dialog, icons::Icon, remove_rows, reorder::Reorder, show_hand};

/// How much further in a step is than the one before.
const INDENT: i32 = 20;

pub(super) struct Steps {
    pub(super) list: gtk::ListBox,
    /// Whether the rows are being replaced, when a selection is not the user's.
    filling: Rc<Cell<bool>>,
}

impl Steps {
    pub(super) fn new(editor: Weak<Editor>) -> Self {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Browse)
            .css_classes(["column-list", "steps"])
            .build();
        let filling = Rc::new(Cell::new(false));
        let reorder = Reorder::managed(&list, {
            let editor = editor.clone();
            move |from, to, _| {
                let editor = editor.upgrade()?;
                let folders = editor.folders();
                // What is dropped below the last folder goes to its place.
                let to = to.min(folders.saturating_sub(1));
                if from < folders && from != to {
                    editor.move_folder(from, to);
                }
                None
            }
        });
        list.add_controller(reorder.keys());
        list.connect_row_selected(glib::clone!(
            #[strong]
            filling,
            #[strong]
            editor,
            move |_, row| {
                let row = row.filter(|_| !filling.get());
                if let (Some(row), Some(editor)) = (row, editor.upgrade()) {
                    let folders = editor.folders();
                    // The row for a new folder is between the last one and the file.
                    let index = usize::try_from(row.index()).unwrap_or(folders);
                    editor.select(index.min(folders));
                    editor.show_parts();
                }
            }
        ));
        list.connect_row_activated(move |_, row| {
            if let Some(editor) = editor.upgrade()
                && !row.is_selectable()
            {
                editor.add_folder();
            }
        });
        Self { list, filling }
    }

    /// List the steps of the draft, with the row for a new folder above the file.
    pub(super) fn show(&self, editor: &Rc<Editor>) {
        let focused = self.list.focus_child().is_some();
        self.filling.set(true);
        remove_rows(&self.list);
        let folders = editor.folders();
        let draft = editor.draft.borrow();
        let text = |level: &Level| outline(level, &editor.custom).trim().to_owned();
        for (index, level) in draft.folders.iter().take(folders).enumerate() {
            let row = step(index, Icon::Folder, &text(level), false);
            let remove = gtk::Button::builder()
                .child(&Icon::Close.image())
                .tooltip_text(tr!("Remove this folder"))
                .has_frame(false)
                .css_classes(["step-button"])
                .build();
            remove.update_property(&[Property::Label(tr!("Remove this folder"))]);
            show_hand(&remove);
            remove.connect_clicked(glib::clone!(
                #[weak]
                editor,
                move |_| editor.remove_folder(index)
            ));
            if let Some(content) = row.child().and_downcast::<gtk::Box>() {
                content.append(&remove);
            }
            self.list.append(&row);
        }
        self.list.append(&add_row(folders));
        let row = step(folders, Icon::Genre, &text(&draft.file), true);
        self.list.append(&row);
        drop(draft);

        let step = editor.step.get();
        // The row for a new folder is before the file.
        let index = step + usize::from(step == folders);
        let row = i32::try_from(index).ok();
        let row = row.and_then(|index| self.list.row_at_index(index));
        self.list.select_row(row.as_ref());
        self.filling.set(false);
        if let Some(row) = row.filter(|_| focused) {
            row.grab_focus();
        }
    }
}

/// The start of a row: the place for its handle, and the space before what it shows.
fn indented(depth: usize, handle: bool) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let image = Icon::Handle.image();
    image.add_css_class("drag-handle");
    if !handle {
        // It keeps the space.
        image.set_opacity(0.0);
    }
    content.append(&image);
    let depth = i32::try_from(depth).unwrap_or(i32::MAX / INDENT);
    image.set_margin_end(depth * INDENT);
    content
}

/// What a step is called.
pub(super) fn name(depth: usize, file: bool) -> String {
    if file {
        tr!("File name").to_owned()
    } else {
        tr!(
            // Translators: {number} says how far in the folder is: 1 for the outermost one.
            "Folder {number}",
            number = depth + 1
        )
    }
}

/// The row of a folder, or of the file.
fn step(depth: usize, icon: Icon, text: &str, file: bool) -> gtk::ListBoxRow {
    let content = indented(depth, !file);
    content.append(&icon.image());
    let label = gtk::Label::builder()
        .label(if text.is_empty() {
            tr_in!(
                // Translators: Stands for the name of a folder or a file without any parts yet.
                "name", "(empty)"
            )
        } else {
            text
        })
        .xalign(0.0)
        .hexpand(true)
        .build();
    if text.is_empty() {
        label.add_css_class(if file { "error" } else { "dim-label" });
    }
    dialog::shorten(&label);
    content.append(&label);
    let row = gtk::ListBoxRow::builder().child(&content).build();
    let name = name(depth, file);
    row.update_property(&[Property::Label(&format!("{name}: {}", label.text()))]);
    row
}

/// The row that adds a folder.
fn add_row(depth: usize) -> gtk::ListBoxRow {
    let content = indented(depth, false);
    content.append(&gtk::Label::new(Some(tr!("+ Add Folder"))));
    content.add_css_class("add-step");
    let row = gtk::ListBoxRow::builder()
        .child(&content)
        .selectable(false)
        .tooltip_text(tr!("Add a folder above the file"))
        .build();
    show_hand(&row);
    row.update_property(&[Property::Label(tr!("Add Folder"))]);
    row
}
