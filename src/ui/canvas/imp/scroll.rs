use std::cell::RefCell;

use gtk::{glib, prelude::*, subclass::prelude::*};

use super::Widget;

#[derive(Default)]
pub(super) struct Axis(RefCell<Option<(gtk::Adjustment, glib::SignalHandlerId)>>);

impl Axis {
    pub(super) fn ensure(&self, canvas: &Widget) {
        if self.0.borrow().is_none() {
            self.replace(canvas, None);
        }
    }

    pub(super) fn get(&self) -> gtk::Adjustment {
        self.0
            .borrow()
            .as_ref()
            .expect("initialized adjustment")
            .0
            .clone()
    }

    pub(super) fn replace(&self, canvas: &Widget, adjustment: Option<gtk::Adjustment>) {
        let adjustment = adjustment.unwrap_or_default();
        let handler = adjustment.connect_value_changed(glib::clone!(
            #[weak]
            canvas,
            move |_| {
                if canvas.imp().editor.borrow().is_some() {
                    canvas.queue_allocate();
                }
                canvas.queue_draw();
            }
        ));
        if let Some((old, handler)) = self.0.replace(Some((adjustment, handler))) {
            old.disconnect(handler);
        }
    }
}

impl Drop for Axis {
    fn drop(&mut self) {
        if let Some((adjustment, handler)) = self.0.get_mut().take() {
            adjustment.disconnect(handler);
        }
    }
}
