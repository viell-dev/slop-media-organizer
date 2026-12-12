mod imp;

use gtk::{glib, subclass::prelude::ObjectSubclassIsExt};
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
        canvas.imp().set_grid(grid);
        canvas
    }
    pub(super) fn horizontal_adjustment(&self) -> &gtk::Adjustment {
        self.imp().horizontal_adjustment()
    }

    pub(super) fn vertical_adjustment(&self) -> &gtk::Adjustment {
        self.imp().vertical_adjustment()
    }

    pub(super) fn track_paint(&self) -> imp::PaintSample {
        self.imp().track_paint()
    }
}
