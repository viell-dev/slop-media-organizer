//! A row of controls that goes on in further lines where the window is too narrow for it. A
//! separator between two controls is only there while they are on the same line.

use gtk::{glib, prelude::*, subclass::prelude::*};

/// The space between controls and between lines.
const GAP: i32 = 6;
const LINE_GAP: i32 = 4;

mod imp {
    use super::{BoxedLines, GAP, LINE_GAP, glib};
    use gtk::{prelude::*, subclass::prelude::*};
    use std::cell::RefCell;

    #[derive(Default)]
    pub struct Toolbar {
        /// The controls at the right end. They are the first to go to a line of their own.
        pub(super) end: RefCell<Option<gtk::Widget>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Toolbar {
        const NAME: &'static str = "MediaOrganizerToolbar";
        type Type = super::Toolbar;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("toolbar");
            class.set_accessible_role(gtk::AccessibleRole::Group);
        }
    }

    impl ObjectImpl for Toolbar {
        fn dispose(&self) {
            self.end.take();
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Toolbar {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let widths = |child: &gtk::Widget| child.measure(gtk::Orientation::Horizontal, -1);
            let children = super::children(self.obj().upcast_ref());
            let (minimum, natural) = if orientation == gtk::Orientation::Horizontal {
                let minimum = children.iter().map(|child| widths(child).0).max();
                let gaps = i32::try_from(children.len().saturating_sub(1)).unwrap_or(0) * GAP;
                let natural: i32 = children.iter().map(|child| widths(child).1).sum();
                (minimum.unwrap_or(0), natural + gaps)
            } else {
                let width = if for_size < 0 { i32::MAX } else { for_size };
                let lines = self.lines(width);
                let heights: i32 = lines.iter().map(|(height, _)| height).sum();
                let gaps = i32::try_from(lines.len().saturating_sub(1)).unwrap_or(0) * LINE_GAP;
                (heights + gaps, heights + gaps)
            };
            (minimum, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, _height: i32, _baseline: i32) {
            let mut y = 0;
            let lines = self.lines(width);
            for child in super::children(self.obj().upcast_ref()) {
                let mut placed = lines.iter().flat_map(|(_, places)| places);
                child.set_child_visible(placed.any(|(placed, ..)| *placed == child));
            }
            for (height, places) in lines {
                for (child, x, width) in places {
                    child.size_allocate(&gtk::Allocation::new(x, y, width, height), -1);
                }
                y += height + LINE_GAP;
            }
        }
    }

    impl Toolbar {
        /// The height of each line within `width`, and where it has which controls.
        fn lines(&self, width: i32) -> BoxedLines {
            let end = self.end.borrow();
            let mut start = super::children(self.obj().upcast_ref());
            start.retain(|child| end.as_ref() != Some(child));
            let wide = |child: &gtk::Widget| {
                let (_, natural, ..) = child.measure(gtk::Orientation::Horizontal, -1);
                natural.min(width)
            };
            let high =
                |child: &gtk::Widget, width| child.measure(gtk::Orientation::Vertical, width).1;
            let mut lines: BoxedLines = Vec::new();
            let mut x = 0;
            // It has a place once the next control has one on the same line.
            let mut divider = None;
            for child in start {
                if child.is::<gtk::Separator>() {
                    divider = Some(child);
                    continue;
                }
                let (child_width, height) = (wide(&child), high(&child, wide(&child)));
                let divider = divider.take().map(|divider| (wide(&divider), divider));
                let before = divider.as_ref().map_or(0, |(width, _)| width + GAP);
                if lines.is_empty() || x + before + child_width > width {
                    lines.push((0, Vec::new()));
                    x = 0;
                }
                let line = lines.last_mut().expect("there is a line");
                line.0 = line.0.max(height);
                if let Some((width, divider)) = divider.filter(|_| x > 0) {
                    line.1.push((divider, x, width));
                    x += width + GAP;
                }
                line.1.push((child, x, child_width));
                x += child_width + GAP;
            }
            if let Some(child) = end.as_ref().filter(|child| child.is_visible()) {
                let (child_width, height) = (wide(child), high(child, wide(child)));
                if lines.is_empty() || x + child_width > width {
                    lines.push((0, Vec::new()));
                }
                let line = lines.last_mut().expect("there is a line");
                line.0 = line.0.max(height);
                let x = if width == i32::MAX {
                    x
                } else {
                    width - child_width
                };
                line.1.push((child.clone(), x, child_width));
            }
            lines
        }
    }
}

/// The lines from the top, each with its height and the start and width of its controls.
type BoxedLines = Vec<(i32, Vec<(gtk::Widget, i32, i32)>)>;

glib::wrapper! {
    pub struct Toolbar(ObjectSubclass<imp::Toolbar>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Toolbar {
    pub(super) fn new(name: &str) -> Self {
        let toolbar: Self = glib::Object::new();
        toolbar.add_css_class("panel-toolbar");
        toolbar.update_property(&[gtk::accessible::Property::Label(name)]);
        toolbar
    }

    pub(super) fn append(&self, child: &impl IsA<gtk::Widget>) {
        child.set_parent(self);
    }

    /// Put `child` at the right end.
    pub(super) fn append_end(&self, child: &impl IsA<gtk::Widget>) {
        self.append(child);
        self.imp().end.replace(Some(child.clone().upcast()));
    }
}

fn children(toolbar: &gtk::Widget) -> Vec<gtk::Widget> {
    let children = std::iter::successors(toolbar.first_child(), WidgetExt::next_sibling);
    children.filter(WidgetExt::is_visible).collect()
}
