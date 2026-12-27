//! A panel and what is beside it, with an edge between them that the user can move.
//!
//! GTK's own pair only knows where the edge is. A panel that has to give way for a while would stay
//! as small as that, so this one keeps the size that the user chose apart from the room there is.

use gtk::{glib, prelude::*, subclass::prelude::*};

mod imp {
    use super::glib;
    use gtk::{prelude::*, subclass::prelude::*};
    use std::cell::{Cell, OnceCell};

    pub struct Parts {
        pub(super) paned: gtk::Paned,
        pub(super) panel: gtk::Widget,
        pub(super) rest: gtk::Widget,
        /// The size of the panel until the user chooses one, for the room across.
        pub(super) first: Box<dyn Fn(i32) -> i32>,
    }

    #[derive(Default)]
    pub struct Pair {
        pub(super) parts: OnceCell<Parts>,
        /// The size that the user chose for the panel.
        pub(super) chosen: Cell<Option<i32>>,
        /// What the panel and the rest have together.
        pub(super) room: Cell<i32>,
        /// Whether the edge moves because of the room there is.
        pub(super) placing: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Pair {
        const NAME: &'static str = "MediaOrganizerPair";
        type Type = super::Pair;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Pair {
        fn dispose(&self) {
            if let Some(parts) = self.parts.get() {
                parts.paned.unparent();
            }
        }
    }

    impl WidgetImpl for Pair {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            let parts = self.parts.get();
            parts.map_or(gtk::SizeRequestMode::ConstantSize, |parts| {
                parts.paned.request_mode()
            })
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let parts = self.parts.get();
            let size = parts.map(|parts| parts.paned.measure(orientation, for_size));
            size.map_or((0, 0, -1, -1), |size| (size.0, size.1, -1, -1))
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let Some(parts) = self.parts.get() else {
                return;
            };
            self.placing.set(true);
            if parts.panel.is_visible() {
                self.place(parts, width, height);
            }
            let whole = gtk::Allocation::new(0, 0, width, height);
            parts.paned.size_allocate(&whole, -1);
            self.placing.set(false);
        }
    }

    impl Pair {
        /// Move the edge so that the panel has its size, or as much of it as the rest can do without.
        fn place(&self, parts: &Parts, width: i32, height: i32) {
            let orientation = parts.paned.orientation();
            let (whole, across) = match orientation {
                gtk::Orientation::Horizontal => (width, height),
                _ => (height, width),
            };
            let [both, panel, rest] = [parts.paned.upcast_ref(), &parts.panel, &parts.rest]
                .map(|widget: &gtk::Widget| widget.measure(orientation, across).0);
            // The edge itself takes some too.
            let room = whole - (both - panel - rest);
            self.room.set(room);
            let chosen = self.chosen.get().unwrap_or_else(|| (parts.first)(across));
            let size = chosen.min(room - rest).max(panel);
            let position = if self.at_start() { size } else { room - size };
            if parts.paned.position() != position {
                parts.paned.set_position(position);
            }
        }

        /// Whether the panel is before the rest.
        pub(super) fn at_start(&self) -> bool {
            let parts = self.parts.get();
            parts.is_some_and(|parts| parts.paned.start_child().as_ref() == Some(&parts.panel))
        }
    }
}

glib::wrapper! {
    pub struct Pair(ObjectSubclass<imp::Pair>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Pair {
    /// Have `panel` in `split` beside its other child. It has the size `chosen`, or `first` for the
    /// room across as long as there is none.
    pub(super) fn new(
        split: gtk::Paned,
        panel: &impl IsA<gtk::Widget>,
        chosen: Option<i32>,
        first: impl Fn(i32) -> i32 + 'static,
    ) -> Self {
        let pair: Self = glib::Object::new();
        pair.set_hexpand(true);
        pair.set_vexpand(true);
        split.set_shrink_start_child(false);
        split.set_shrink_end_child(false);
        // GTK then leaves the edge where it was put, whatever the size of the window.
        split.set_resize_start_child(false);
        split.set_resize_end_child(true);
        split.set_parent(&pair);
        split.connect_position_notify(glib::clone!(
            #[weak]
            pair,
            move |split| {
                let imp = pair.imp();
                if !imp.placing.get() {
                    let position = split.position();
                    let size = if imp.at_start() {
                        position
                    } else {
                        imp.room.get() - position
                    };
                    imp.chosen.set(Some(size));
                }
            }
        ));
        let children = [split.start_child(), split.end_child()];
        let mut others = children.into_iter().flatten();
        let rest = others.find(|child| child != panel.upcast_ref::<gtk::Widget>());
        let parts = imp::Parts {
            paned: split,
            panel: panel.clone().upcast(),
            rest: rest.expect("the panel is beside something"),
            first: Box::new(first),
        };
        pair.imp().chosen.set(chosen);
        assert!(pair.imp().parts.set(parts).is_ok(), "it is new");
        pair
    }

    /// The size that the user chose for the panel, if any.
    pub(super) fn chosen(&self) -> Option<i32> {
        self.imp().chosen.get()
    }

    /// GTK's pair with the edge.
    #[cfg(test)]
    pub(in crate::ui::library) fn paned(&self) -> &gtk::Paned {
        &self.imp().parts.get().expect("it has its parts").paned
    }
}
