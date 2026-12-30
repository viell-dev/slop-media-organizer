//! The parts of a name or a computed column in a row, with the buttons that add and change them.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::Rc,
};

use gtk::{accessible::Relation, glib, prelude::*};
use media_organizer::{
    rename::{Content, Level, Part},
    tr,
};

use super::{
    part,
    picker::{Offer, Picker},
};
use crate::ui::{settings::note, toolbar::Toolbar};

/// Does something with the part at a place.
type Act = fn(&Rc<Parts>, usize);

/// Gets the parts after each change.
type Changed = Box<dyn Fn(&Level)>;

pub(in crate::ui) struct Parts {
    /// The frame with the parts, and the buttons below it.
    pub(in crate::ui) widget: gtk::Box,
    offer: Offer,
    level: RefCell<Level>,
    /// The selected part.
    chosen: Cell<Option<usize>>,
    row: Toolbar,
    /// What there is to know while there are no parts.
    empty: gtk::Label,
    edit: gtk::Button,
    left: gtk::Button,
    right: gtk::Button,
    remove: gtk::Button,
    changed: OnceCell<Changed>,
}

/// A text with symbols for the spaces at its ends.
fn with_spaces(text: &str) -> String {
    let symbols = |count: usize| "␣".repeat(count);
    let start = text.trim_start_matches(' ');
    let middle = start.trim_end_matches(' ');
    let (before, after) = (text.len() - start.len(), start.len() - middle.len());
    format!("{}{middle}{}", symbols(before), symbols(after))
}

impl Parts {
    /// An editor for the parts below the heading `title`, which has none until [`show`](Self::show)
    /// is called.
    pub(in crate::ui) fn new(offer: Offer, title: &gtk::Label) -> Rc<Self> {
        let button = |label: &str| gtk::Button::builder().label(label).build();
        let row = Toolbar::new(tr!("Parts"));
        row.set_css_classes(&["name-parts"]);
        row.update_relation(&[Relation::LabelledBy(&[title.upcast_ref()])]);
        let this = Rc::new(Self {
            widget: gtk::Box::new(gtk::Orientation::Vertical, 10),
            offer,
            level: RefCell::default(),
            chosen: Cell::default(),
            row,
            empty: note(""),
            edit: button(tr!("Edit")),
            left: button(tr!("Move Left")),
            right: button(tr!("Move Right")),
            remove: button(tr!("Remove")),
            changed: OnceCell::new(),
        });
        let parts = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["view", "name-box"])
            .build();
        parts.append(&this.row);
        parts.append(&this.empty);
        this.widget
            .append(&gtk::Frame::builder().child(&parts).build());
        this.widget.append(&this.buttons());
        this
    }

    /// Have `changed` get the parts whenever the user has changed them.
    pub(in crate::ui) fn connect_changed(&self, changed: impl Fn(&Level) + 'static) {
        assert!(self.changed.set(Box::new(changed)).is_ok());
    }

    /// Have no part selected, as others are shown next.
    pub(super) fn unselect(&self) {
        self.chosen.set(None);
    }

    /// Show these parts. `empty` is what to say if there are none.
    pub(in crate::ui) fn show(self: &Rc<Self>, level: Level, empty: &str) {
        self.empty.set_text(empty);
        self.level.replace(level);
        self.fill();
    }

    /// The buttons that add parts and act on the selected one.
    fn buttons(self: &Rc<Self>) -> gtk::Box {
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let tag = Picker::new(
            tr!("Add Tag"),
            &self.offer,
            glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |value| this.edit_part(None, Part::value(value))
            ),
        );
        // Its name is short and stays the same, unlike that of a chosen tag.
        tag.label.set_ellipsize(gtk::pango::EllipsizeMode::None);
        buttons.append(&tag.button);
        let text = gtk::Button::with_label(tr!("Add Text"));
        text.connect_clicked(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |_| this.edit_part(None, Part::text(""))
        ));
        buttons.append(&text);
        let space = gtk::Box::builder().hexpand(true).build();
        buttons.append(&space);
        let run: [(_, Act); 4] = [
            (&self.edit, Self::edit),
            (&self.left, |this, at| this.move_part(at, at - 1)),
            (&self.right, |this, at| this.move_part(at, at + 1)),
            (&self.remove, |this, at| this.set_part(Some(at), None)),
        ];
        for (button, run) in run {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = this)]
                self,
                move |_| {
                    if let Some(at) = this.chosen.get() {
                        run(&this, at);
                    }
                }
            ));
            buttons.append(button);
        }
        buttons
    }

    /// Open the window for a part: the one at a place, or a new one.
    fn edit_part(self: &Rc<Self>, at: Option<usize>, part: Part) {
        let Some(window) = self.widget.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let done = glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |part| this.set_part(at, part)
        );
        part::open(&window, &self.offer, part, done);
    }

    fn edit(self: &Rc<Self>, at: usize) {
        let part = self.level.borrow().get(at).cloned();
        if let Some(part) = part {
            self.edit_part(Some(at), part);
        }
    }

    /// Put a part at a place, or at the end. Without a part, remove the one that is there.
    fn set_part(self: &Rc<Self>, at: Option<usize>, part: Option<Part>) {
        self.change(|parts| match (at, part) {
            (Some(at), Some(part)) => {
                parts[at] = part;
                Some(at)
            }
            (Some(at), None) => {
                parts.remove(at);
                None
            }
            (None, Some(part)) => {
                parts.push(part);
                Some(parts.len() - 1)
            }
            (None, None) => None,
        });
    }

    fn move_part(self: &Rc<Self>, from: usize, to: usize) {
        self.change(|parts| {
            parts.swap(from, to);
            Some(to)
        });
    }

    /// Change the parts. `change` returns which one is selected then.
    fn change(self: &Rc<Self>, change: impl FnOnce(&mut Level) -> Option<usize>) {
        let chosen = change(&mut self.level.borrow_mut());
        self.chosen.set(chosen);
        self.fill();
        if let Some(changed) = self.changed.get() {
            let level = self.level.borrow().clone();
            changed(&level);
        }
    }

    fn fill(self: &Rc<Self>) {
        while let Some(part) = self.row.first_child() {
            part.unparent();
        }
        let level = self.level.borrow().clone();
        let mut group = None;
        for (index, part) in level.iter().enumerate() {
            let button = self.part_button(index, part);
            button.set_group(group.as_ref());
            button.set_active(self.chosen.get() == Some(index));
            self.row.append(&button);
            group.get_or_insert(button);
        }
        self.row.set_visible(!level.is_empty());
        self.empty.set_visible(level.is_empty());
        self.show_chosen();
    }

    /// The button that selects a part. A double-click opens the window for it.
    fn part_button(self: &Rc<Self>, index: usize, part: &Part) -> gtk::ToggleButton {
        let text = with_spaces(&part.outline(&self.offer.custom));
        let button = gtk::ToggleButton::builder()
            .label(text)
            .css_classes(["name-part"])
            .build();
        if matches!(part.content, Content::Text(_)) {
            button.add_css_class("text");
        }
        button.connect_toggled(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |button| {
                if button.is_active() && this.chosen.get() != Some(index) {
                    this.chosen.set(Some(index));
                    this.show_chosen();
                }
            }
        ));
        let clicks = gtk::GestureClick::builder()
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        clicks.connect_pressed(glib::clone!(
            #[weak(rename_to = this)]
            self,
            move |clicks, count, _, _| {
                if count == 2 {
                    clicks.set_state(gtk::EventSequenceState::Claimed);
                    this.chosen.set(Some(index));
                    this.show_chosen();
                    this.edit(index);
                }
            }
        ));
        button.add_controller(clicks);
        button
    }

    /// Offer what can be done with the selected part.
    fn show_chosen(&self) {
        let count = self.level.borrow().len();
        let chosen = self.chosen.get();
        self.edit.set_sensitive(chosen.is_some());
        self.remove.set_sensitive(chosen.is_some());
        self.left.set_sensitive(chosen.is_some_and(|at| at > 0));
        self.right
            .set_sensitive(chosen.is_some_and(|at| at + 1 < count));
    }
}
