//! What is around the cells of an editor: the path of the current file, the commands, and what a save
//! is going to do.

use gtk::{accessible::Relation, gio, pango, prelude::*};
use media_organizer::tr;

use super::{cells::Cells, issues::ListButton};

pub(super) struct Frame {
    pub(super) cells: Cells,
    pub(super) layout: gtk::Box,
    /// The row with the path of the file that the cursor is on. It is hidden without files.
    pub(super) path_row: gtk::Box,
    pub(super) path: gtk::Entry,
    /// What the button **More** offers.
    pub(super) more: gio::Menu,
    /// The row at the bottom, with space for more at its end.
    pub(super) footer: gtk::Box,
    /// What a save or a calculation makes insensitive.
    pub(super) parts: Vec<gtk::Widget>,
    pub(super) status: gtk::Label,
    /// How many files a save changes.
    pub(super) changes: gtk::Label,
    pub(super) info: ListButton,
    pub(super) issues: ListButton,
}

impl Frame {
    /// Put the file path, `commands` and the status line below `body`, which shows these cells. The
    /// last button of the commands is **More**, with the menu `more`.
    pub(super) fn new(
        cells: &Cells,
        body: &gtk::Box,
        commands: &gtk::Box,
        more: gio::Menu,
    ) -> Self {
        let edit_status = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.0)
            .ellipsize(pango::EllipsizeMode::End)
            .build();
        cells.set_status(&edit_status);
        let status = gtk::Label::builder()
            .ellipsize(pango::EllipsizeMode::Start)
            .build();
        let changes = gtk::Label::builder()
            .ellipsize(pango::EllipsizeMode::End)
            .visible(false)
            .build();
        let info = ListButton::info();
        let issues = ListButton::issues();
        let lists = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        lists.append(&info.widget);
        lists.append(&issues.widget);
        let footer = gtk::Box::builder()
            .spacing(6)
            .css_classes(["editor-footer"])
            .build();
        footer.append(commands);
        footer.append(&edit_status);
        footer.append(&status);
        footer.append(&changes);
        footer.append(&lists);

        let (path_row, path) = path_row();
        body.append(&path_row);
        let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
        layout.append(body);
        layout.append(&footer);
        Self {
            cells: cells.clone(),
            layout,
            path_row,
            path,
            more,
            footer,
            parts: vec![
                body.clone().upcast(),
                commands.clone().upcast(),
                lists.upcast(),
            ],
            status,
            changes,
            info,
            issues,
        }
    }
}

/// A field with a path that can be selected and copied, but not changed.
fn path_row() -> (gtk::Box, gtk::Entry) {
    let path = gtk::Entry::builder().editable(false).hexpand(true).build();
    let label = gtk::Label::new(Some(tr!("Filepath:")));
    path.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
    let row = gtk::Box::builder()
        .spacing(8)
        .css_classes(["editor-path"])
        .visible(false)
        .build();
    row.append(&label);
    row.append(&path);
    (row, path)
}
