//! A row of controls that leaves out some of them where it has too little room for all.

use gtk::{glib, prelude::*, subclass::prelude::*};

/// The space between the controls.
const GAP: i32 = super::controls::ACTIONS;

mod imp {
    use super::{GAP, glib};
    use gtk::{prelude::*, subclass::prelude::*};
    use std::cell::RefCell;

    #[derive(Default)]
    pub struct Yielding {
        /// The controls, and how soon each is left out: the one with the highest rank goes first,
        /// and those with none stay.
        pub(super) controls: RefCell<Vec<(gtk::Widget, Option<u8>)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Yielding {
        const NAME: &'static str = "MediaOrganizerYielding";
        type Type = super::Yielding;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Yielding {
        fn dispose(&self) {
            for (control, _) in self.controls.take() {
                control.unparent();
            }
        }
    }

    impl WidgetImpl for Yielding {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let controls = self.controls.borrow();
            if orientation == gtk::Orientation::Vertical {
                let heights = controls.iter().map(|(control, _)| height(control));
                let height = heights.max().unwrap_or(0);
                return (height, height, -1, -1);
            }
            let stay = controls.iter().filter(|(_, rank)| rank.is_none());
            let least = whole(stay.map(|(control, _)| control));
            let all = whole(controls.iter().map(|(control, _)| control));
            (least, all, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let controls = self.controls.borrow();
            let mut shown = controls.iter().collect::<Vec<_>>();
            while whole(shown.iter().map(|(control, _)| control)) > width {
                let ranks = shown.iter().enumerate();
                let ranks = ranks.filter_map(|(index, (_, rank))| Some((rank.as_ref()?, index)));
                let Some((_, first)) = ranks.max() else {
                    break;
                };
                shown.remove(first);
            }
            for (control, _) in &*controls {
                control.set_child_visible(shown.iter().any(|(other, _)| other == control));
            }
            let mirrored = self.obj().direction() == gtk::TextDirection::Rtl;
            // What is left is for the control that has a use for it.
            let mut spare = (width - whole(shown.iter().map(|(control, _)| control))).max(0);
            let mut x = 0;
            for (control, _) in shown {
                let mut own = natural(control);
                if control.hexpands() {
                    own += std::mem::take(&mut spare);
                }
                let start = if mirrored { width - x - own } else { x };
                control.size_allocate(&gtk::Allocation::new(start, 0, own, height), -1);
                x += own + GAP;
            }
        }
    }

    fn natural(control: &gtk::Widget) -> i32 {
        control.measure(gtk::Orientation::Horizontal, -1).1
    }

    fn height(control: &gtk::Widget) -> i32 {
        control.measure(gtk::Orientation::Vertical, -1).1
    }

    /// The width of a row of these controls.
    fn whole<'a>(controls: impl Iterator<Item = &'a gtk::Widget>) -> i32 {
        let width: i32 = controls.map(|control| natural(control) + GAP).sum();
        (width - GAP).max(0)
    }
}

glib::wrapper! {
    pub struct Yielding(ObjectSubclass<imp::Yielding>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Yielding {
    pub(super) fn new() -> Self {
        glib::Object::new()
    }

    /// Add a control that is always there.
    pub(super) fn keep(&self, control: &impl IsA<gtk::Widget>) {
        self.add(control, None);
    }

    /// Add a control that goes before those with a lower rank.
    pub(super) fn yielding(&self, rank: u8, control: &impl IsA<gtk::Widget>) {
        self.add(control, Some(rank));
    }

    fn add(&self, control: &impl IsA<gtk::Widget>, rank: Option<u8>) {
        control.set_parent(self);
        let mut controls = self.imp().controls.borrow_mut();
        controls.push((control.clone().upcast(), rank));
    }
}
