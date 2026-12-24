//! A part of the player that gives way where the window is narrow.

use gtk::{glib, prelude::*, subclass::prelude::*};

mod imp {
    use super::glib;
    use gtk::{prelude::*, subclass::prelude::*};
    use std::cell::Cell;

    #[derive(Default)]
    pub struct Flexible {
        /// The least width, and the one to have if there is room for it.
        pub(super) least: Cell<i32>,
        pub(super) usual: Cell<i32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Flexible {
        const NAME: &'static str = "SlopFlexible";
        type Type = super::Flexible;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Flexible {
        fn dispose(&self) {
            if let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Flexible {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let child = self.obj().first_child();
            let child = child.map_or((0, 0, -1, -1), |child| child.measure(orientation, -1));
            if orientation == gtk::Orientation::Vertical {
                return (child.0, child.1, -1, -1);
            }
            let least = self.least.get();
            (least, self.usual.get().max(child.0).max(least), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            if let Some(child) = self.obj().first_child() {
                let (least, ..) = child.measure(gtk::Orientation::Horizontal, -1);
                child.set_child_visible(least <= width);
                if least <= width {
                    child.size_allocate(&gtk::Allocation::new(0, 0, width, height), -1);
                }
            }
        }
    }
}

glib::wrapper! {
    pub struct Flexible(ObjectSubclass<imp::Flexible>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Flexible {
    fn new(child: &impl IsA<gtk::Widget>, least: i32, usual: i32) -> Self {
        let part: Self = glib::Object::new();
        part.imp().least.set(least);
        part.imp().usual.set(usual);
        child.set_parent(&part);
        part
    }

    /// `child` with a width of `usual` pixels, or fewer down to `least`.
    pub(super) fn between(least: i32, usual: i32, child: &impl IsA<gtk::Widget>) -> Self {
        let (needed, ..) = child.measure(gtk::Orientation::Horizontal, -1);
        Self::new(child, least.max(needed), usual)
    }

    /// `child` as long as there is room for it.
    pub(super) fn optional(child: &impl IsA<gtk::Widget>) -> Self {
        Self::new(child, 0, 0)
    }
}
