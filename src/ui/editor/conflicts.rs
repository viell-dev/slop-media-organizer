//! The questions before a save changes, shortens or removes values that the editor does not show: a
//! tag can be stored in several fields, of which it shows the first one with a value, and a file
//! can have other tags besides the one it shows.

use std::{borrow::Cow, cell::RefCell, path::PathBuf, rc::Rc};

use futures_channel::oneshot;
use gtk::{accessible::Property, gio, glib, pango, prelude::*};
use slop_media_organizer::{folder::SEPARATOR, tags::Replaced};

use super::count;
use crate::ui::{close_on_escape, library::printable};

/// What to ask about.
pub(in crate::ui) struct Question {
    pub(in crate::ui) title: &'static str,
    /// What the list has, for a screen reader.
    list: &'static str,
    /// The start of the explanation, for one and for more edits, and its rest.
    note: ([&'static str; 2], &'static str),
    agree: &'static str,
}

/// Fields that have other values than the one shown.
pub(in crate::ui) const DIFFERS: Question = Question {
    title: "Replace Fields That Differ?",
    list: "Edits of fields that differ",
    note: (
        ["edit changes", "edits change"],
        "a tag that is stored in several fields, and the fields have different values. Saving \
         changes them as listed.",
    ),
    agree: "_Replace and Save",
};

/// Values that another tag of the file cannot hold.
pub(in crate::ui) const SHORT: Question = Question {
    title: "Shorten Values in Other Tags?",
    list: "Values that do not fit",
    note: (
        ["value does not fit", "values do not fit"],
        "into another tag of the file. The tag that you see in the editor gets the full text, \
         and the other one what is listed here.",
    ),
    agree: "_Shorten and Save",
};

/// Values that go away with another tag of the file.
pub(in crate::ui) const REMOVED: Question = Question {
    title: "Remove Values With Other Tags?",
    list: "Tags to be removed",
    note: (
        ["tag that Save removes has", "tags that Save removes have"],
        "values that you do not see in the editor. The list shows them, and after the arrow what \
         the file has instead.",
    ),
    agree: "_Remove and Save",
};

/// Values that only the library can hold.
pub(in crate::ui) const KEPT: Question = Question {
    title: "Keep Values Only in the Library?",
    list: "Values that do not fit",
    note: (
        ["value does not fit", "values do not fit"],
        "into the tags of the files. The library keeps these values, so you see and find them in \
         this app, but other programs do not.",
    ),
    agree: "_Keep and Save",
};

/// An edit to ask about.
pub(super) struct Entry {
    pub(super) path: PathBuf,
    pub(super) tag: String,
    /// What the fields have and get.
    pub(super) fields: Vec<Replaced>,
    /// Why this happens, if the question does not say so for all.
    pub(super) reason: Option<Cow<'static, str>>,
}

impl Entry {
    fn title(&self) -> String {
        let file = self.path.file_name().unwrap_or(self.path.as_os_str());
        printable(&format!("{}: {}", file.display(), self.tag))
    }

    /// Where the file is, and the fields with their values and what those become.
    fn text(&self) -> String {
        let folder = self.path.parent().unwrap_or(&self.path);
        let mut lines = vec![folder.display().to_string()];
        let text = |values: &[String]| match values {
            [] => "(empty)".to_owned(),
            _ => values.join(SEPARATOR),
        };
        lines.extend(self.fields.iter().map(|Replaced { key, old, new }| {
            if old == new {
                format!("{key}: {}", text(old))
            } else {
                format!("{key}: {} → {}", text(old), text(new))
            }
        }));
        lines.extend(self.reason.as_deref().map(str::to_owned));
        printable(&lines.join("\n"))
    }
}

/// List the edits in a window over `parent`. Return whether to go on.
pub(super) async fn confirm(
    parent: &gtk::Window,
    question: &Question,
    entries: Vec<Entry>,
) -> bool {
    let total = entries.len();
    let model: gio::ListStore = entries.into_iter().map(glib::BoxedAnyObject::new).collect();
    let list = gtk::ListView::builder()
        .model(&gtk::NoSelection::new(Some(model)))
        .factory(&blocks())
        .show_separators(true)
        .build();
    list.update_property(&[Property::Label(question.list)]);
    let ([one, more], rest) = question.note;
    let note = gtk::Label::builder()
        .label(format!("{} {rest}", count(total, one, more)))
        .wrap(true)
        .max_width_chars(60)
        .xalign(0.0)
        .build();
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_mnemonic("_Cancel");
    let replace = gtk::Button::with_mnemonic(question.agree);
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
        .title(question.title)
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
        let entry = item.item().and_downcast::<glib::BoxedAnyObject>();
        let (Some(entry), Some(block)) = (entry, item.child()) else {
            return;
        };
        let entry = entry.borrow::<Entry>();
        let texts = [entry.title(), entry.text()];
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
