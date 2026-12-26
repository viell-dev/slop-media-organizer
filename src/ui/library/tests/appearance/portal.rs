use std::{cell::Cell, rc::Rc};

use gtk::{gio, glib, prelude::*};

use super::super::{Library, Paths, wait_for};

/// Stands in for the service that knows the preferences of the desktop.
pub(super) struct Portal {
    bus: gio::DBusConnection,
    _name: gio::OwnerId,
}

impl Portal {
    pub(super) fn start(_library: &Library, paths: &Paths) -> Self {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).unwrap();
        let owned = Rc::new(Cell::new(false));
        let acquired = Rc::clone(&owned);
        let flags = gio::BusNameOwnerFlags::NONE;
        let id = gio::bus_own_name_on_connection(
            &bus,
            paths.portal,
            flags,
            move |_, _| acquired.set(true),
            |_, _| {},
        );
        wait_for(|| owned.get());
        Self { bus, _name: id }
    }

    /// Prefer dark, or say that there is no preference, as a schedule of the desktop does.
    pub(super) fn prefer_dark(&self, dark: bool) {
        let value = u32::from(dark).to_variant();
        let change = (
            "org.freedesktop.appearance",
            "color-scheme",
            glib::Variant::from_variant(&value),
        );
        self.bus
            .emit_signal(
                None,
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.Settings",
                "SettingChanged",
                Some(&change.to_variant()),
            )
            .unwrap();
    }
}
