//! What the windows that make files have in common: the format with its settings, the buttons, and what
//! there is to say around the table.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};

use gtk::{
    accessible::{Property, Relation},
    prelude::*,
};
use media_organizer::{
    convert::{Recipe, Target},
    tr,
};

use super::{advanced::Advanced, table::Table};
use crate::ui::{dialog, icons::Icon, show_hand};

/// The most space that a list of what went wrong takes from the table.
const PANEL_HEIGHT: i32 = 150;

/// The list of formats to choose from.
pub(super) struct Formats {
    pub(super) list: gtk::DropDown,
    offered: RefCell<Vec<Target>>,
    /// Whether the list is being filled, which is no choice of the user.
    filling: Rc<Cell<bool>>,
}

/// The widgets of both windows.
pub(super) struct Common {
    /// Everything that waits while files are made.
    pub(super) top: gtk::Box,
    pub(super) formats: Formats,
    /// Opens the settings for the program that makes files.
    pub(super) settings: gtk::Button,
    pub(super) advanced: Advanced,
    /// What there is to know about the new files.
    pub(super) warnings: gtk::Box,
    /// Stands in the place of the table as long as that has nothing to show.
    instead: gtk::Label,
    /// What went wrong, and with which files.
    panel: gtk::Box,
    pub(super) note: gtk::Label,
    /// Goes to the other view.
    pub(super) mode: gtk::Button,
    pub(super) bar: gtk::ProgressBar,
    pub(super) cancel: gtk::Button,
    pub(super) commit: gtk::Button,
}

impl Formats {
    fn new() -> Self {
        Self {
            list: gtk::DropDown::builder().width_request(200).build(),
            offered: RefCell::default(),
            filling: Rc::default(),
        }
    }

    /// List these formats. The chosen one stays if it is among them, and is the first one otherwise.
    /// `none` stands there instead if there are no formats.
    pub(super) fn offer(&self, targets: Vec<Target>, none: Option<&str>) {
        let chosen = self.chosen();
        let mut names: Vec<_> = targets.iter().map(|target| target.title()).collect();
        if names.is_empty() {
            names.extend(none);
        }
        self.filling.set(true);
        self.list.set_model(Some(&gtk::StringList::new(&names)));
        self.list.set_sensitive(!targets.is_empty());
        self.offered.replace(targets);
        self.list.set_selected(0);
        if let Some(chosen) = chosen {
            self.choose(chosen);
        }
        self.filling.set(false);
    }

    /// Choose a format, if it is in the list.
    pub(super) fn choose(&self, target: Target) {
        let place = self.offered.borrow().iter().position(|one| *one == target);
        if let Some(place) = place.and_then(|place| u32::try_from(place).ok()) {
            self.list.set_selected(place);
        }
    }

    pub(super) fn chosen(&self) -> Option<Target> {
        let selected = usize::try_from(self.list.selected()).ok()?;
        self.offered.borrow().get(selected).copied()
    }

    /// Call back when the user chooses another one.
    pub(super) fn connect_chosen(&self, chosen: impl Fn() + 'static) {
        let filling = Rc::clone(&self.filling);
        self.list.connect_selected_notify(move |_| {
            if !filling.get() {
                chosen();
            }
        });
    }
}

impl Common {
    /// `choices` is the file with those of the advanced view.
    pub(super) fn new(choices: PathBuf) -> Self {
        let settings = gtk::Button::builder()
            .tooltip_text(tr!("Choose the program that converts files"))
            .build();
        settings.update_property(&[Property::Label(tr!("Settings for converting files"))]);
        settings.set_child(Some(&Icon::Settings.image()));
        show_hand(&settings);
        let this = Self {
            top: gtk::Box::new(gtk::Orientation::Vertical, 12),
            formats: Formats::new(),
            settings,
            advanced: Advanced::new(choices),
            warnings: gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(4)
                .css_classes(["notice"])
                .visible(false)
                .build(),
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
            cancel: gtk::Button::with_label(tr!("Cancel")),
            commit: gtk::Button::new(),
        };
        this.set_advanced(false);
        this
    }

    /// Put the list of formats in a row of the grid at the top. More can go into the box with it.
    pub(super) fn attach_formats(&self, grid: &gtk::Grid, row: i32) -> gtk::Box {
        let label = gtk::Label::with_mnemonic(tr!("_Format"));
        label.set_xalign(0.0);
        label.set_mnemonic_widget(Some(&self.formats.list));
        self.formats
            .list
            .update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
        let formats = gtk::Box::builder().spacing(8).hexpand(true).build();
        formats.append(&self.formats.list);
        formats.append(&self.settings);
        grid.attach(&label, 0, row, 1, 1);
        grid.attach(&formats, 1, row, 1, 1);
        formats
    }

    /// Put the grid of choices in the window, the table below it, and the buttons at the bottom.
    pub(super) fn arrange(&self, content: &gtk::Box, grid: &gtk::Grid, table: &Table) {
        self.top.append(grid);
        // Below all of them, so that no choice moves away while it is made.
        self.top.append(&self.warnings);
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
        self.mode.set_label(if is_advanced {
            tr!("Use Simple Settings")
        } else {
            tr!("Show Advanced Settings")
        });
    }

    /// How files of this format are made, as the view that is shown says, or what is wrong with it.
    pub(super) fn recipe(&self, target: Target) -> Result<Recipe, String> {
        if self.is_advanced() {
            self.advanced.recipe(target)
        } else {
            Ok(Recipe::usual(target))
        }
    }

    /// Offer to stop in place of everything else, as files are being made now.
    pub(super) fn start(&self, window: Option<&gtk::Window>, target: Target) {
        if self.is_advanced() {
            self.advanced.remember(target);
        }
        self.top.set_sensitive(false);
        self.mode.set_visible(false);
        self.commit.set_visible(false);
        self.cancel.set_label(tr!("Stop"));
        self.bar.set_visible(true);
        if let Some(window) = window {
            // This can take long, and the app can go on playing meanwhile.
            window.set_modal(false);
            // Otherwise, a second Enter would stop it.
            gtk::prelude::GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
        }
    }

    /// Offer to close the window, as all files are made.
    pub(super) fn end(&self) {
        self.bar.set_visible(false);
        self.cancel.set_label(tr!("Close"));
        self.cancel.set_sensitive(true);
        self.cancel.grab_focus();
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

/// A line of text that gets shorter before the window gets wider.
pub(super) fn line() -> gtk::Label {
    let label = gtk::Label::builder()
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build();
    dialog::shorten(&label);
    label
}
