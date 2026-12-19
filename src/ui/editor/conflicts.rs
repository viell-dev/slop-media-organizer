//! The question before an edit replaces values that differ: a tag that is stored in several
//! fields shows the first one with a value, so the user has not seen what the others have.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use futures_channel::oneshot;
use gtk::{accessible::Property, gio, glib, pango, prelude::*};
use slop_media_organizer::{folder::SEPARATOR, tags::Stored};

use super::count;
use crate::ui::{close_on_escape, library::printable};

pub(in crate::ui) const TITLE: &str = "Replace Fields That Differ?";

/// An edit of a tag whose fields have different values in the file.
pub(super) struct Conflict {
    pub(super) path: PathBuf,
    pub(super) tag: String,
    /// What the fields have.
    pub(super) stored: Vec<Stored>,
    /// What all of them get, empty to clear them.
    pub(super) edit: Vec<String>,
}

impl Conflict {
    fn title(&self) -> String {
        let file = self.path.file_name().unwrap_or(self.path.as_os_str());
        printable(&format!("{}: {}", file.display(), self.tag))
    }

    /// Where the file is, the fields with their values, and what becomes of them.
    fn text(&self) -> String {
        let folder = self.path.parent().unwrap_or(&self.path);
        let mut lines = vec![folder.display().to_string()];
        let present = self.stored.iter().filter(|field| !field.values.is_empty());
        lines.extend(
            present.map(|field| format!("{}: {}", field.key, field.values.join(SEPARATOR))),
        );
        lines.push(if self.edit.is_empty() {
            "The edit clears them.".to_owned()
        } else {
            format!("New value: {}", self.edit.join(SEPARATOR))
        });
        printable(&lines.join("\n"))
    }
}

/// List the conflicts in a window over `parent`. Return whether to replace the values.
pub(super) async fn confirm(parent: &gtk::Window, conflicts: Vec<Conflict>) -> bool {
    let total = conflicts.len();
    let model: gio::ListStore = conflicts
        .into_iter()
        .map(glib::BoxedAnyObject::new)
        .collect();
    let list = gtk::ListView::builder()
        .model(&gtk::NoSelection::new(Some(model)))
        .factory(&blocks())
        .show_separators(true)
        .build();
    list.update_property(&[Property::Label("Edits of fields that differ")]);
    let note = gtk::Label::builder()
        .label(format!(
            "{} a tag that is stored in several fields, and the fields have different values. \
             Saving replaces all of them.",
            count(total, "edit changes", "edits change")
        ))
        .wrap(true)
        .max_width_chars(60)
        .xalign(0.0)
        .build();
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let replace = gtk::Button::with_mnemonic("_Replace and Save");
    buttons.append(&cancel);
    buttons.append(&replace);
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    content.append(&note);
    content.append(
        &gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .has_frame(true)
            .child(&list)
            .build(),
    );
    content.append(&buttons);
    let window = gtk::Window::builder()
        .title(TITLE)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(560)
        .default_height(400)
        .child(&content)
        .build();
    window.set_default_widget(Some(&cancel));
    close_on_escape(&window);

    let (agree, agreed) = oneshot::channel();
    let agree = Rc::new(RefCell::new(Some(agree)));
    cancel.connect_clicked(glib::clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    replace.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[strong]
        agree,
        move |_| {
            if let Some(agree) = agree.take() {
                // The editor waits for it, unless its window has gone.
                let _ = agree.send(());
            }
            window.close();
        }
    ));
    window.connect_close_request(move |_| {
        agree.take();
        glib::Propagation::Proceed
    });
    window.present();
    cancel.grab_focus();
    agreed.await.is_ok()
}

/// The blocks of text in the list: the file with the tag, and its fields.
fn blocks() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let block = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        for classes in [&["heading"][..], &[]] {
            let line = gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .css_classes(classes)
                .build();
            block.append(&line);
        }
        item.set_child(Some(&block));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let conflict = item.item().and_downcast::<glib::BoxedAnyObject>();
        let (Some(conflict), Some(block)) = (conflict, item.child()) else {
            return;
        };
        let conflict = conflict.borrow::<Conflict>();
        let texts = [conflict.title(), conflict.text()];
        let lines = [block.first_child(), block.last_child()];
        for (line, text) in lines.into_iter().zip(&texts) {
            if let Some(line) = line.and_downcast::<gtk::Label>() {
                line.set_text(text);
            }
        }
        let [title, text] = texts;
        item.set_accessible_label(&title);
        item.set_accessible_description(&text);
    });
    factory
}
