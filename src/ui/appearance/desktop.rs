//! What the desktop prefers: light or dark, high contrast, and who draws the window buttons.

#[cfg_attr(windows, path = "desktop/windows.rs")]
#[cfg_attr(not(windows), path = "desktop/portal.rs")]
mod source;

use std::{
    cell::{Cell, OnceCell, RefCell},
    env,
    rc::Rc,
};

use gtk::{glib, prelude::*};

use source::Source;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Preference {
    pub(super) dark: bool,
    pub(super) contrast: bool,
}

/// Follows the preference of the desktop. It stays light if nothing tells.
pub(super) struct Desktop {
    preference: Cell<Preference>,
    changed: OnceCell<Box<dyn Fn()>>,
    /// What tells the preference, for as long as it is followed.
    source: RefCell<Option<Source>>,
}

impl Desktop {
    /// `portal` is the service that tells, where there is one.
    pub(super) fn new(portal: &'static str) -> Rc<Self> {
        let desktop = Rc::new(Self {
            preference: Cell::default(),
            changed: OnceCell::new(),
            source: RefCell::default(),
        });
        desktop.source.replace(Source::new(portal, &desktop));
        desktop
    }

    pub(super) fn set(&self, preference: Preference) {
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
