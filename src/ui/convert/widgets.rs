//! The widgets of the window around the table.

use std::path::PathBuf;

use gtk::{
    accessible::{Property, Relation},
    prelude::*,
};
use media_organizer::convert::FOLDER;

use super::{advanced::Advanced, table::Table};
use crate::ui::{dialog, icons::Icon, show_hand};

/// The most space that a list of what went wrong takes from the table.
const PANEL_HEIGHT: i32 = 150;

/// Everything in the window but the table.
pub(super) struct Widgets {
    /// Everything that waits while files are converted.
    pub(super) top: gtk::Box,
    pub(super) format: gtk::DropDown,
    pub(super) settings: gtk::Button,
    pub(super) all: gtk::CheckButton,
    /// What the chosen format is good for.
    pub(super) about: gtk::Label,
    pub(super) advanced: Advanced,
    /// What there is to know about the new files.
    pub(super) warnings: gtk::Box,
    pub(super) beside: gtk::CheckButton,
    pub(super) converted: gtk::CheckButton,
    pub(super) elsewhere: gtk::CheckButton,
    pub(super) choose: gtk::Button,
    /// The folder that was chosen.
    pub(super) folder: gtk::Label,
    /// Stands in the place of the table as long as that has nothing to show.
    pub(super) instead: gtk::Label,
    /// What went wrong, and with which files.
    pub(super) panel: gtk::Box,
    pub(super) note: gtk::Label,
    /// Goes to the other view.
    pub(super) mode: gtk::Button,
    pub(super) bar: gtk::ProgressBar,
    pub(super) cancel: gtk::Button,
    pub(super) commit: gtk::Button,
}

impl Widgets {
    pub(super) fn new(choices: PathBuf) -> Self {
        let line = || {
            let label = gtk::Label::builder()
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build();
            dialog::shorten(&label);
            label
        };
        let option = |label: &str| gtk::CheckButton::with_mnemonic(label);
        let settings = gtk::Button::builder()
            .tooltip_text("Choose the program that converts files")
            .build();
        settings.update_property(&[Property::Label("Settings for converting files")]);
        settings.set_child(Some(&Icon::Settings.image()));
        show_hand(&settings);
        Self {
            top: gtk::Box::new(gtk::Orientation::Vertical, 12),
            format: gtk::DropDown::builder().width_request(200).build(),
            settings,
            all: option("Show _all formats"),
            about: line(),
            advanced: Advanced::new(choices),
            warnings: gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(4)
                .css_classes(["notice"])
                .visible(false)
                .build(),
            beside: option("_Next to the existing files"),
            converted: option(&format!(
                "In the folder “{FOLDER}” of their _library folder"
            )),
            elsewhere: option("In a_nother folder"),
            choose: gtk::Button::with_mnemonic("Ch_oose"),
            folder: line(),
            instead: gtk::Label::builder()
                .css_classes(["dim-label"])
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .justify(gtk::Justification::Center)
                .wrap(true)
                .max_width_chars(60)
                .visible(false)
                .build(),
            panel: gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(4)
                .css_classes(["file-panel"])
                .visible(false)
                .build(),
            note: line(),
            mode: gtk::Button::new(),
            bar: gtk::ProgressBar::builder()
                .valign(gtk::Align::Center)
                .hexpand(true)
                .visible(false)
                .build(),
            cancel: gtk::Button::with_label("Cancel"),
            commit: gtk::Button::with_label("Convert"),
        }
    }

    /// Put them in the window, around the table.
    pub(super) fn arrange(&self, content: &gtk::Box, table: &Table) {
        let grid = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(12)
            .build();
        let format = gtk::Label::with_mnemonic("_Format");
        format.set_mnemonic_widget(Some(&self.format));
        self.format
            .update_relation(&[Relation::LabelledBy(&[format.upcast_ref()])]);
        self.format
            .update_relation(&[Relation::DescribedBy(&[self.about.upcast_ref()])]);
        let formats = gtk::Box::builder().spacing(8).hexpand(true).build();
        formats.append(&self.format);
        formats.append(&self.settings);
        self.all.set_margin_start(8);
        formats.append(&self.all);
        let elsewhere = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        for widget in [
            self.elsewhere.upcast_ref::<gtk::Widget>(),
            self.choose.upcast_ref(),
            self.folder.upcast_ref(),
        ] {
            elsewhere.append(widget);
        }
        self.beside.set_active(true);
        self.converted.set_group(Some(&self.beside));
        self.elsewhere.set_group(Some(&self.beside));
        let save = gtk::Label::new(Some("Save"));
        for label in [&format, &save] {
            label.set_xalign(0.0);
        }
        grid.attach(&format, 0, 0, 1, 1);
        grid.attach(&formats, 1, 0, 1, 1);
        grid.attach(&self.about, 1, 1, 1, 1);
        grid.attach(&self.advanced.view, 0, 2, 2, 1);
        // Below them, so that no choice moves away while it is made.
        grid.attach(&self.warnings, 0, 3, 2, 1);
        grid.attach(&save, 0, 4, 1, 1);
        grid.attach(&self.beside, 1, 4, 1, 1);
        grid.attach(&self.converted, 1, 5, 1, 1);
        grid.attach(&elsewhere, 1, 6, 1, 1);
        self.top.append(&grid);
        content.append(&self.top);

        let view = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let files = dialog::scrolled(&table.list).vexpand(true).build();
        let files = gtk::Overlay::builder().child(&files).build();
        files.add_overlay(&self.instead);
        view.append(&files);
        view.append(&self.panel);
        let frame = gtk::Frame::builder().child(&view).vexpand(true).build();
        content.append(&frame);
        content.append(&self.note);

        let bottom = gtk::Box::builder()
            .spacing(8)
            .halign(gtk::Align::Fill)
            .build();
        // The buttons stay at the end while there is no bar.
        let space = gtk::Box::builder().hexpand(true).build();
        self.bar
            .bind_property("visible", &space, "visible")
            .invert_boolean()
            .sync_create()
            .build();
        self.top
            .bind_property("sensitive", &self.mode, "sensitive")
            .sync_create()
            .build();
        bottom.append(&self.mode);
        bottom.append(&space);
        bottom.append(&self.bar);
        bottom.append(&self.cancel);
        bottom.append(&self.commit);
        content.append(&bottom);
    }

    pub(super) fn is_advanced(&self) -> bool {
        self.advanced.view.get_visible()
    }

    /// Show the simple view or the advanced one.
    pub(super) fn set_advanced(&self, is_advanced: bool) {
        self.advanced.view.set_visible(is_advanced);
        // It says what the usual settings are.
        self.about.set_visible(!is_advanced);
        self.mode.set_label(if is_advanced {
            "Use Simple Settings"
        } else {
            "Show Advanced Settings"
        });
    }

    /// Say what the new files get besides the sound.
    pub(super) fn say_what_comes_along(&self, tags: bool, pictures: bool) {
        let what = match (tags, pictures) {
            (true, true) => "Tags and pictures are copied.",
            (true, false) => "Tags are copied, but no pictures.",
            (false, true) => "Pictures are copied, but no tags.",
            (false, false) => "Neither tags nor pictures are copied.",
        };
        self.note.set_text(&format!(
            "{what} The files that are there stay as they are."
        ));
    }

    /// Show texts with a sign before each, or nothing if there are none.
    pub(super) fn warn(&self, texts: &[String]) {
        while let Some(child) = self.warnings.first_child() {
            self.warnings.remove(&child);
        }
        self.warnings.set_visible(!texts.is_empty());
        for text in texts {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let sign = Icon::Warning.image();
            sign.set_valign(gtk::Align::Start);
            row.append(&sign);
            let label = gtk::Label::builder().label(text).xalign(0.0).wrap(true);
            row.append(&label.build());
            self.warnings.append(&row);
        }
    }

    /// Add lines under a title to the panel below the table.
    pub(super) fn say(&self, title: &str, class: &str, lines: &[String]) {
        if lines.is_empty() {
            return;
        }
        let label = |text: &str, class: &str| {
            let label = gtk::Label::builder().label(text).xalign(0.0).wrap(true);
            let label = label.wrap_mode(gtk::pango::WrapMode::WordChar);
            label.selectable(true).css_classes([class]).build()
        };
        let texts = gtk::Box::new(gtk::Orientation::Vertical, 4);
        texts.append(&label(title, "field-name"));
        texts.append(&label(&lines.join("\n"), class));
        let texts = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(PANEL_HEIGHT)
            .child(&texts)
            .build();
        self.panel.append(&texts);
        self.panel.set_visible(true);
    }

    /// Say something in the place of the table, or show that.
    pub(super) fn say_instead(&self, text: Option<&str>) {
        self.instead.set_text(text.unwrap_or_default());
        self.instead.set_visible(text.is_some());
    }
}
