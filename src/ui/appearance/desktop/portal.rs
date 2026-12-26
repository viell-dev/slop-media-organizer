//! The settings portal, which desktops other than Windows have. GTK asks it by itself only since 4.20.

use std::rc::{Rc, Weak};

use gtk::{gio, glib, prelude::*};

use super::Desktop;

const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const DARK: &str = "color-scheme";
const CONTRAST: &str = "contrast";

/// How long the window waits for the portal, in milliseconds. It then starts light, and follows
/// the portal once that answers.
const PATIENCE: i32 = 500;

/// Hears of changes until it is dropped.
pub(super) struct Source {
    _subscription: gio::SignalSubscription,
}

impl Source {
    /// Tell the preference to `desktop`, now and when it changes, if there is a session bus.
    pub(super) fn new(portal: &'static str, desktop: &Rc<Desktop>) -> Option<Self> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
        let weak = Rc::downgrade(desktop);
        let subscription = bus.subscribe_to_signal(
            Some(portal),
            Some(INTERFACE),
            Some("SettingChanged"),
            Some(PATH),
            Some(NAMESPACE),
            gio::DBusSignalFlags::NONE,
            move |signal| {
                if let Some(desktop) = weak.upgrade()
                    && let Some(key) = signal.parameters.try_child_value(1)
                    && let Some(value) = signal.parameters.try_child_value(2)
                {
                    set(&desktop, key.str().unwrap_or_default(), &value);
                }
            },
        );
        for key in [DARK, CONTRAST] {
            let read = bus.call_sync(
                Some(portal),
                PATH,
                INTERFACE,
                "Read",
                Some(&(NAMESPACE, key).to_variant()),
                None,
                gio::DBusCallFlags::NONE,
                PATIENCE,
                gio::Cancellable::NONE,
            );
            match read {
                Ok(value) => set(desktop, key, &value),
                Err(error) if error.matches(gio::IOErrorEnum::TimedOut) => {
                    read_later(portal, &bus, key, Rc::downgrade(desktop));
                }
                // There is no portal, or it does not know this setting.
                Err(_) => {}
            }
        }
        Some(Self {
            _subscription: subscription,
        })
    }
}

fn read_later(
    portal: &'static str,
    bus: &gio::DBusConnection,
    key: &'static str,
    desktop: Weak<Desktop>,
) {
    let read = bus.call_future(
        Some(portal),
        PATH,
        INTERFACE,
        "Read",
        Some(&(NAMESPACE, key).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        -1,
    );
    glib::spawn_future_local(async move {
        if let Ok(value) = read.await
            && let Some(desktop) = desktop.upgrade()
        {
            set(&desktop, key, &value);
        }
    });
}

/// Take the value of a setting, which comes inside of other values.
fn set(desktop: &Desktop, key: &str, value: &glib::Variant) {
    let mut value = value.clone();
    while let Some(inner) = value.try_child_value(0) {
        value = inner;
    }
    let on = value.get::<u32>() == Some(1);
    let mut preference = desktop.preference();
    match key {
        DARK => preference.dark = on,
        CONTRAST => preference.contrast = on,
        _ => return,
    }
    desktop.set(preference);
}
