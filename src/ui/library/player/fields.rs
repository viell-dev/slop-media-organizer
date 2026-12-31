//! A line of text about a song that leaves out whole fields where it has too little room, rather
//! than cut them off.

use gtk::{accessible::Property, glib, graphene, pango, prelude::*, subclass::prelude::*};

/// A field of the line, and how soon it is left out: the one with the highest rank goes first. The
/// one with the lowest stays, and is cut off if it has to be.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Field {
    /// What is between this field and one before it.
    separator: &'static str,
    text: String,
    rank: u8,
}

impl Field {
    pub(super) fn new(rank: u8, text: impl Into<String>) -> Self {
        Self {
            separator: " · ",
            text: text.into(),
            rank,
        }
    }

    /// A field that belongs to the one before it, and so has no dot in front of it.
    pub(super) fn attached(rank: u8, text: impl Into<String>) -> Self {
        Self {
            separator: " ",
            ..Self::new(rank, text)
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

fn joined(fields: &[Field]) -> String {
    let mut line = String::new();
    for field in fields {
        if !line.is_empty() {
            line.push_str(field.separator);
        }
        line.push_str(&field.text);
    }
    line
}

/// The most of the fields that `fits` accepts, or the most important one.
fn fitting(fields: &[Field], fits: impl Fn(&str) -> bool) -> String {
    let mut left = fields.to_vec();
    loop {
        let line = joined(&left);
        let ranks = left.iter().enumerate();
        let last = ranks.max_by_key(|(_, field)| field.rank);
        match last {
            Some((index, _)) if left.len() > 1 && !fits(&line) => left.remove(index),
            _ => return line,
        };
    }
}

mod imp {
    use super::{Field, fitting, glib, graphene, pango};
    use gtk::{prelude::*, subclass::prelude::*};
    use std::cell::{Cell, RefCell};

    /// The width that a line has at least, and the one it takes before others give way for it.
    const LEAST: i32 = 60;
    const USUAL: i32 = 260;

    /// How many lines a sentence can have. That many fit beside the cover.
    const MOST: i32 = 3;

    #[derive(Default)]
    pub struct Fields {
        pub(super) fields: RefCell<Vec<Field>>,
        /// Whether the text is a sentence instead of fields.
        pub(super) sentence: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Fields {
        const NAME: &'static str = "MediaOrganizerFields";
        type Type = super::Fields;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("label");
            class.set_accessible_role(gtk::AccessibleRole::Label);
        }
    }

    impl ObjectImpl for Fields {}

    impl WidgetImpl for Fields {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            if orientation == gtk::Orientation::Horizontal {
                return (LEAST, USUAL, -1, -1);
            }
            let (_, height) = self.obj().create_pango_layout(Some("Ág")).pixel_size();
            let most = if self.sentence.get() { MOST } else { 1 };
            (height, height * most, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let layout = widget.create_pango_layout(None);
            let shown = fitting(&self.fields.borrow(), |line| {
                layout.set_text(line);
                layout.pixel_size().0 <= widget.width()
            });
            layout.set_text(&shown);
            layout.set_width(widget.width() * pango::SCALE);
            if self.sentence.get() {
                let (_, line) = widget.create_pango_layout(Some("Ág")).pixel_size();
                layout.set_wrap(pango::WrapMode::WordChar);
                layout.set_height(-(widget.height() / line.max(1)).clamp(1, MOST));
                // Its end matters too, such as what a file needs to be played.
                layout.set_ellipsize(pango::EllipsizeMode::Middle);
            } else {
                layout.set_ellipsize(pango::EllipsizeMode::End);
            }
            snapshot.save();
            let (_, height) = layout.pixel_size();
            #[expect(clippy::cast_precision_loss, reason = "it is a few pixels")]
            let top = ((widget.height() - height) / 2) as f32;
            snapshot.translate(&graphene::Point::new(0.0, top));
            snapshot.append_layout(&layout, &widget.color());
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    pub struct Fields(ObjectSubclass<imp::Fields>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Fields {
    pub(super) fn with_class(class: &str) -> Self {
        glib::Object::builder()
            .property("css-classes", [class].as_slice())
            .property("overflow", gtk::Overflow::Hidden)
            .property("visible", false)
            .build()
    }

    pub(super) fn set(&self, fields: Vec<Field>) {
        self.replace(fields, false);
    }

    /// Show a sentence instead of fields, on several lines if it needs them.
    pub(super) fn say(&self, text: &str) {
        self.replace(vec![Field::new(0, text)], true);
    }

    fn replace(&self, fields: Vec<Field>, sentence: bool) {
        if self.imp().sentence.replace(sentence) != sentence {
            self.queue_resize();
        }
        if *self.imp().fields.borrow() != fields {
            self.imp().fields.replace(fields);
            let text = self.text();
            self.update_property(&[Property::Label(&text)]);
            // Three lines can be too few for the reason why a file cannot be played.
            self.set_tooltip_text(sentence.then_some(text.as_str()));
            // The other line is in the middle without it.
            self.set_visible(!text.is_empty());
            self.queue_draw();
        }
    }

    /// All fields, whether there is room for them or not.
    pub(in crate::ui::library) fn text(&self) -> String {
        joined(&self.imp().fields.borrow())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_fields_are_left_out() {
        let line = [
            Field::new(2, "2/38"),
            Field::new(1, "Ada Fern"),
            Field::new(0, "Slow Tide"),
            Field::new(3, "Paper Lanterns"),
            Field::attached(4, "(2019)"),
        ];
        let within = |length| fitting(&line, |text| text.chars().count() <= length);
        let whole = "2/38 · Ada Fern · Slow Tide · Paper Lanterns (2019)";
        assert_eq!(within(whole.chars().count()), whole);
        assert_eq!(
            within(whole.chars().count() - 1),
            "2/38 · Ada Fern · Slow Tide · Paper Lanterns"
        );
        assert_eq!(within(30), "2/38 · Ada Fern · Slow Tide");
        assert_eq!(within(20), "Ada Fern · Slow Tide");
        assert_eq!(within(3), "Slow Tide");
        assert_eq!(fitting(&[], |_| false), "");
    }
}
