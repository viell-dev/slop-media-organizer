mod imp;

use gtk::glib;

pub(super) const ROW_HEIGHT: i32 = 34;
pub(super) const DEFAULT_WIDTH: i32 = 154;

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    pub(super) fn new(rows: u32) -> Self {
        glib::Object::builder().property("rows", rows).build()
    }
}
