//! Have the desktop ask before it ends the session, as long as that would lose something.

use std::iter;

use gtk::prelude::*;

/// Keeps the session from ending without a question until this is dropped. The desktop shows the
/// app and the reason, and the user can still end it.
pub(super) struct Hold {
    asked: Option<(gtk::Application, u32)>,
    #[cfg(test)]
    reason: &'static str,
}

impl Hold {
    pub(super) fn new(window: Option<&gtk::Window>, reason: &'static str) -> Self {
        // Windows shows the reason with a window that the application knows. It knows the one that a
        // dialog is over.
        let mut windows = iter::successors(window.cloned(), GtkWindowExt::transient_for);
        let known = windows.find_map(|window| Some((window.application()?, window)));
        let asked = known.map(|(app, window)| {
            let flags = gtk::ApplicationInhibitFlags::LOGOUT;
            let cookie = app.inhibit(Some(&window), flags, Some(reason));
            (app, cookie)
        });
        #[cfg(test)]
        HELD.with_borrow_mut(|held| held.push(reason));
        Self {
            // Not every desktop can do it.
            asked: asked.filter(|(_, cookie)| *cookie != 0),
            #[cfg(test)]
            reason,
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        if let Some((app, cookie)) = self.asked.take() {
            app.uninhibit(cookie);
        }
        #[cfg(test)]
        HELD.with_borrow_mut(|held| {
            let place = held.iter().position(|reason| *reason == self.reason);
            held.remove(place.expect("it was held"));
        });
    }
}

#[cfg(test)]
thread_local! {
    static HELD: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Why the session is held now.
#[cfg(test)]
pub(super) fn held() -> Vec<&'static str> {
    HELD.with_borrow(Clone::clone)
}
