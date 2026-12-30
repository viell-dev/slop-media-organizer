//! The page about the app itself: its version, the ways to the guide, and its license. Every copy
//! of the app has it, as it changes no setting.

use gtk::prelude::*;
use media_organizer::{VERSION, tr};

use super::dialog::{Category, Page, note};
use crate::ui::{editor::APP_NAME, guide};

/// The page has nothing to reset.
pub(super) const KEY: &str = "about";

pub(super) fn page() -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    // What a report names. It can be selected and copied.
    let version = gtk::Label::builder()
        .label(format!("{APP_NAME} {VERSION}"))
        .selectable(true)
        .xalign(0.0)
        .build();
    content.append(&version);
    let guide = button(
        // Translators: The guide is the documentation of the app on its website.
        tr!("Open _Guide"),
        guide::START,
    );
    guide.set_tooltip_text(Some(tr!("Open the guide in your browser (F1)")));
    let report = button(tr!("Report a _Problem"), guide::REPORTING);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.append(&guide);
    buttons.append(&report);
    content.append(&buttons);
    content.append(&note(tr!(
        // Translators: The buttons are “Open Guide” and “Report a Problem”.
        "Both buttons open a page of the guide, which is in English."
    )));
    content.append(&note(tr!(
        "Media Organizer is free software under the GNU General Public License, version 3 or \
         later."
    )));
    Page {
        category: Category::App,
        key: KEY,
        // Translators: A page of the settings, about the app itself.
        name: tr!("About"),
        content,
        show: Box::new(|| ()),
        reset: Box::new(|_| ()),
    }
}

/// A button that opens a page of the guide over the window that it is in.
fn button(label: &str, page: &'static str) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(label)
        .use_underline(true)
        .build();
    button.connect_clicked(move |button| {
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            guide::open(&window, page);
        }
    });
    button
}
