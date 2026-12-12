mod imp;

use gtk::glib;
use slop_media_organizer::grid::Grid;

pub(super) const ROW_HEIGHT: i32 = 34;
pub(super) const DEFAULT_WIDTH: i32 = 154;

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Canvas {
    pub(super) fn new(grid: Grid) -> Self {
        let canvas: Self = glib::Object::new();
        canvas.set_grid(grid);
        canvas
    }
}
