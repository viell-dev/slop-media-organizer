mod imp;

use gtk::{glib, subclass::prelude::ObjectSubclassIsExt};
use slop_media_organizer::grid::Grid;

pub(crate) const MAX_ROWS: u32 = 1_000_000;

pub(super) const ROW_HEIGHT: i32 = 34;
pub(super) const DEFAULT_WIDTH: i32 = 154;

glib::wrapper! {
    pub struct Canvas(ObjectSubclass<imp::Canvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Scrollable;
}

impl Canvas {
    pub(super) fn new(grid: Grid) -> Self {
        assert!(
            grid.rows() <= MAX_ROWS,
            "grid supports up to {MAX_ROWS} rows"
        );
        let canvas: Self = glib::Object::new();
        canvas.imp().set_grid(grid);
        canvas
    }
}
