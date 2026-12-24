//! What the desktop prefers: light or dark, high contrast, and who draws the window buttons.
//!
//! The settings portal is asked for that. GTK does so by itself only since 4.20.

use std::{
    cell::{Cell, OnceCell, RefCell},
    env,
    rc::Rc,
};

use gtk::{gio, glib, prelude::*};

const PATH: &str = "/org/freedesktop/portal/desktop";
const INTERFACE: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const DARK: &str = "color-scheme";
const CONTRAST: &str = "contrast";

/// How long the window waits for the portal, in milliseconds. It then starts light, and follows
/// the portal once that answers.
const PATIENCE: i32 = 500;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Preference {
    pub(super) dark: bool,
    pub(super) contrast: bool,
}

/// Follows the preference of the desktop. Without the portal it stays light.
pub(super) struct Desktop {
    portal: &'static str,
    preference: Cell<Preference>,
    changed: OnceCell<Box<dyn Fn()>>,
    subscription: RefCell<Option<gio::SignalSubscription>>,
}

impl Desktop {
    pub(super) fn new(portal: &'static str) -> Rc<Self> {
        let desktop = Rc::new(Self {
            portal,
            preference: Cell::default(),
            changed: OnceCell::new(),
            subscription: RefCell::default(),
        });
        let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
            return desktop;
        };
        let weak = Rc::downgrade(&desktop);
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
                    desktop.set(key.str().unwrap_or_default(), &value);
                }
            },
        );
        desktop.subscription.replace(Some(subscription));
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
                Ok(value) => desktop.set(key, &value),
                Err(error) if error.matches(gio::IOErrorEnum::TimedOut) => {
                    desktop.read_later(&bus, key);
                }
                // There is no portal, or it does not know this setting.
                Err(_) => {}
            }
        }
        desktop
    }

    fn read_later(self: &Rc<Self>, bus: &gio::DBusConnection, key: &'static str) {
        let read = bus.call_future(
            Some(self.portal),
            PATH,
            INTERFACE,
            "Read",
            Some(&(NAMESPACE, key).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            -1,
        );
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            if let Ok(value) = read.await
                && let Some(desktop) = weak.upgrade()
            {
                desktop.set(key, &value);
            }
        });
    }

    /// Take the value of a setting, which comes inside of other values.
    fn set(&self, key: &str, value: &glib::Variant) {
        let mut value = value.clone();
        while let Some(inner) = value.try_child_value(0) {
            value = inner;
        }
        let on = value.get::<u32>() == Some(1);
        let mut preference = self.preference.get();
        match key {
            DARK => preference.dark = on,
            CONTRAST => preference.contrast = on,
            _ => return,
        }
        if self.preference.replace(preference) != preference
            && let Some(changed) = self.changed.get()
        {
            changed();
        }
    }

    pub(super) fn preference(&self) -> Preference {
        self.preference.get()
    }

    pub(super) fn connect_changed(&self, changed: impl Fn() + 'static) {
        let first = self.changed.set(Box::new(changed)).is_ok();
        assert!(first, "only one can be told");
    }
}

/// Tell GTK and the theme of the desktop whether the app is dark, or leave it to the desktop.
pub(super) fn prefer_dark(dark: Option<bool>) {
    let Some(settings) = gtk::Settings::default() else {
        return;
    };
    // Since GTK 4.20 the desktop's preference comes before the older setting.
    let scheme = "gtk-interface-color-scheme";
    let Some(newer) = settings.find_property(scheme) else {
        match dark {
            Some(dark) => settings.set_gtk_application_prefer_dark_theme(dark),
            None => settings.reset_property("gtk-application-prefer-dark-theme"),
        }
        return;
    };
    let values = glib::EnumClass::with_type(newer.value_type());
    let name = dark.map(|dark| if dark { "dark" } else { "light" });
    match name.and_then(|name| values?.to_value_by_nick(name)) {
        Some(value) => settings.set_property_from_value(scheme, &value),
        None => settings.reset_property(scheme),
    }
}

/// Whether windows have buttons such as Close unless the user chooses otherwise. Hyprland has
/// other ways to close and resize them.
pub(super) fn has_window_controls() -> bool {
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let hyprland = desktops
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("hyprland"));
    !hyprland && env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none()
}
