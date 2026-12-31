//! The keys of the player that need no Ctrl, as nothing in the main window but a field takes text.

use std::{cell::Cell, rc::Rc, time::Duration};

use gtk::{gdk, glib, prelude::*};

use super::PlayerBar;

/// How far the keys go in a file.
const FAR: Duration = Duration::from_secs(10);

/// How long after its start a file still counts as being there. A key that goes back leads to the
/// start first, and from there to the file before.
const START: Duration = Duration::from_secs(3);

/// How much the keys change the volume, in percent.
const LOUDER: f64 = 5.0;

impl PlayerBar {
    /// Have the keys work in `window` wherever nothing else uses them, such as a field for text, or
    /// a button that the keyboard has led to.
    pub(in crate::ui::library) fn connect_keys(self: &Rc<Self>, window: &gtk::ApplicationWindow) {
        let keys = gtk::EventControllerKey::new();
        // The key that is down, which the desktop presses again and again.
        let down = Rc::new(Cell::new(None));
        let weak = Rc::downgrade(self);
        let last = Rc::clone(&down);
        keys.connect_key_pressed(move |keys, key, _, modifiers| {
            let key = key.to_lower();
            let held = last.replace(Some(key)) == Some(key);
            let window = keys.widget().and_downcast::<gtk::ApplicationWindow>();
            let (Some(bar), Some(window)) = (weak.upgrade(), window) else {
                return glib::Propagation::Proceed;
            };
            // Keys that an open menu has no use for come here too.
            let elsewhere = gtk::prelude::GtkWindowExt::focus(&window)
                .and_then(|focus| focus.native())
                .is_some_and(|native| &native != window.upcast_ref::<gtk::Native>());
            if elsewhere || !(modifiers & gtk::accelerator_get_default_mod_mask()).is_empty() {
                return glib::Propagation::Proceed;
            }
            match key {
                gdk::Key::space | gdk::Key::KP_Space if held => {}
                gdk::Key::space | gdk::Key::KP_Space => {
                    // Without a file to play, there is no such action.
                    let _ = WidgetExt::activate_action(&window, "win.play-pause", None);
                }
                gdk::Key::i => bar.change_volume(LOUDER),
                gdk::Key::k => bar.change_volume(-LOUDER),
                gdk::Key::j => bar.skip(false, held),
                gdk::Key::l => bar.skip(true, held),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        let last = Rc::clone(&down);
        keys.connect_key_released(move |_, key, _, _| {
            if last.get() == Some(key.to_lower()) {
                last.set(None);
            }
        });
        // Another window gets the news of a key that is let go there.
        window.connect_is_active_notify(move |_| down.set(None));
        window.add_controller(keys);
    }

    fn change_volume(&self, by: f64) {
        self.set_volume(self.volume.value() + by);
        self.video.reveal_player();
    }

    /// Go forward or back in the file that plays, and at its end or its start to the file after or
    /// before it. A key that is `held` stays in the file, or it would run through the playlist.
    fn skip(&self, forward: bool, held: bool) {
        let place = self.played.borrow().as_ref().and_then(|played| {
            let place = (played.destination(), played.length);
            played.can_seek().then_some(place)
        });
        let Some((position, length)) = place else {
            return;
        };
        let leaves = if forward {
            position + FAR >= length
        } else {
            position < START
        };
        match (leaves, forward) {
            (false, _) => self.jump_by(FAR, forward),
            (true, _) if held => {}
            (true, true) => self.next(),
            (true, false) => {
                if !self.previous() {
                    self.jump_by(FAR, false);
                }
            }
        }
    }
}
