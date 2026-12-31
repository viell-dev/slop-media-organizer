//! How the app looks: its themes, light and dark, and the colors of the panels.
//!
//! The style sheets lie on top of each other, each over all rules of those below it: what the
//! desktop has, GTK's own theme in its place, the colors of the app, and last what every theme
//! needs, which the grid [installs](super::canvas).

mod desktop;
mod page;

use std::{cell::RefCell, fmt::Write, rc::Rc};

use gtk::{gdk, glib, prelude::*};
use media_organizer::{tr, tr_mark, translation::Language};

use self::desktop::{Desktop, Preference};
pub(super) use self::page::page;
use super::canvas::Canvas;

/// Where the style sheets are, above the one that users have for all GTK apps. That one often holds
/// a whole theme.
const RESET: u32 = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;
const BASE: u32 = RESET + 1;
const COLORS: u32 = BASE + 1;
/// What the app needs with every theme.
pub(super) const ALWAYS: u32 = COLORS + 1;

/// The group of the settings file.
const GROUP: &str = "Appearance";

/// A choice that the settings file has by a name.
pub(super) trait Choice: Copy + PartialEq + 'static {
    /// Every choice in the order they are offered, with its name in the settings file and on the
    /// page.
    const ALL: &'static [(Self, &'static str, &'static str)];

    fn stored(file: &glib::KeyFile, key: &str) -> Option<Self> {
        let stored = file.string(GROUP, key).ok()?;
        let mut choices = Self::ALL.iter();
        choices.find_map(|(choice, name, _)| (*name == stored).then_some(*choice))
    }

    fn key(self) -> &'static str {
        let mut choices = Self::ALL.iter();
        let known = choices.find(|(choice, ..)| *choice == self);
        known.expect("every choice is listed").1
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Theme {
    /// The app's own colors.
    #[default]
    Own,
    /// The theme that is part of GTK.
    Gtk,
    /// The one that the desktop has for all GTK apps.
    Desktop,
}

impl Choice for Theme {
    const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::Own, "media-organizer", "Media Organizer"),
        (Self::Gtk, "gtk", tr_mark!("GTK (built-in)")),
        (Self::Desktop, "system", tr_mark!("System (desktop theme)")),
    ];
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum ColorMode {
    Light,
    Dark,
    /// Whichever the desktop prefers, also when that changes.
    #[default]
    Desktop,
}

impl Choice for ColorMode {
    const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::Light, "light", tr_mark!("Light")),
        (Self::Dark, "dark", tr_mark!("Dark")),
        (
            Self::Desktop,
            "system",
            tr_mark!("System (desktop preference)"),
        ),
    ];
}

/// A color for a panel, with all the shades that go with it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Swatch {
    Purple,
    Blue,
    Teal,
    Amber,
    Berry,
}

impl Choice for Swatch {
    const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::Purple, "purple", tr_mark!("Purple")),
        (Self::Blue, "blue", tr_mark!("Blue")),
        (Self::Teal, "teal", tr_mark!("Teal")),
        // Translators: A yellowish color.
        (Self::Amber, "amber", tr_mark!("Amber")),
        // Translators: A dark pink color.
        (Self::Berry, "berry", tr_mark!("Berry")),
    ];
}

/// What a swatch has for light or dark.
struct Shades {
    /// Every other row.
    stripe: &'static str,
    /// The lower end of a selected row, which gets lighter towards the top.
    selected: &'static str,
    /// An icon or slider that is on.
    active: &'static str,
}

impl Swatch {
    /// The background of the panel's heading, below white text.
    const fn heading(self) -> &'static str {
        match self {
            Self::Purple => "#512882",
            Self::Blue => "#205898",
            Self::Teal => "#08685e",
            Self::Amber => "#985113",
            Self::Berry => "#953356",
        }
    }

    const fn shades(self, dark: bool) -> Shades {
        let (stripe, selected, active) = match (self, dark) {
            (Self::Purple, false) => ("#f6f1fc", "#e6d9ff", "#9842ef"),
            (Self::Purple, true) => ("#25202e", "#623d96", "#bc88ff"),
            (Self::Blue, false) => ("#eef4fb", "#c4e8ff", "#1479ef"),
            (Self::Blue, true) => ("#1b222c", "#25568c", "#62aaff"),
            (Self::Teal, false) => ("#f0f6f5", "#b9f1d9", "#008170"),
            (Self::Teal, true) => ("#1a2225", "#0a6259", "#44c9ad"),
            (Self::Amber, false) => ("#fcf4ea", "#ffd9ac", "#d56800"),
            (Self::Amber, true) => ("#282119", "#7c4c1b", "#ffa947"),
            (Self::Berry, false) => ("#fcf1f5", "#ffc9dc", "#e32e73"),
            (Self::Berry, true) => ("#2b1d24", "#893659", "#ff719f"),
        };
        Shades {
            stripe,
            selected,
            active,
        }
    }
}

/// What the [`region`](Panel::region) of each panel ends with.
const REGION: &str = "-region";

/// Whether a style class is the [`region`](Panel::region) of a panel.
pub(super) fn is_region(class: &str) -> bool {
    class.ends_with(REGION)
}

/// The rules for all regions, and for what is in none.
fn regions() -> String {
    let rules = include_str!("appearance/region.css");
    let make = |class: &str, name| rules.replace("REGION", class).replace("PANEL", name);
    let panels = Panel::ALL.map(|panel| make(&format!(".{}", panel.region()), panel.key()));
    make("", "accent") + &panels.concat()
}

/// The parts of the window with a color of their own.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Panel {
    Navigation,
    #[default]
    Files,
    Playlist,
    NowPlaying,
}

impl Panel {
    pub(super) const ALL: [Self; 4] = [
        Self::Navigation,
        Self::Files,
        Self::Playlist,
        Self::NowPlaying,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Navigation => tr!("Navigation"),
            Self::Files => tr!("Files"),
            Self::Playlist => tr!("Playlist"),
            Self::NowPlaying => tr!("Now Playing"),
        }
    }

    /// Its name in the settings file, the style sheet and the names of its colors.
    pub(super) const fn key(self) -> &'static str {
        match self {
            Self::Navigation => "navigation",
            Self::Files => "files",
            Self::Playlist => "playlist",
            Self::NowPlaying => "now_playing",
        }
    }

    /// The style classes of the panel itself.
    pub(super) fn classes(self) -> [String; 2] {
        [format!("{}-panel", self.key()), self.region()]
    }

    /// The style class of what has the colors of the panel, such as a dialog that was opened from it.
    pub(super) fn region(self) -> String {
        format!("{}{REGION}", self.key())
    }

    const fn default(self) -> Swatch {
        match self {
            Self::Navigation => Swatch::Purple,
            Self::Files => Swatch::Blue,
            Self::Playlist => Swatch::Teal,
            Self::NowPlaying => Swatch::Berry,
        }
    }
}

/// What the user chooses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Appearance {
    /// None follows the system at the next start.
    pub(super) language: Option<Language>,
    pub(super) theme: Theme,
    pub(super) mode: ColorMode,
    /// Whether the window has buttons such as Close, if that was chosen.
    controls: Option<bool>,
    /// The colors in the order of [`Panel::ALL`].
    swatches: [Swatch; Panel::ALL.len()],
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            language: None,
            theme: Theme::default(),
            mode: ColorMode::default(),
            controls: None,
            swatches: Panel::ALL.map(Panel::default),
        }
    }
}

impl Appearance {
    pub(super) fn load(file: &glib::KeyFile) -> Self {
        let controls = file.string(GROUP, "window-controls").unwrap_or_default();
        Self {
            language: file
                .string(GROUP, "language")
                .ok()
                .and_then(|key| Language::named(&key)),
            theme: Theme::stored(file, "theme").unwrap_or_default(),
            mode: ColorMode::stored(file, "color-mode").unwrap_or_default(),
            controls: match controls.as_str() {
                "show" => Some(true),
                "hide" => Some(false),
                _ => None,
            },
            swatches: Panel::ALL
                .map(|panel| Swatch::stored(file, panel.key()).unwrap_or(panel.default())),
        }
    }

    /// The language that the app is in after its next start.
    pub(super) fn language(self) -> Language {
        self.language.unwrap_or_else(Language::system)
    }

    pub(super) fn store(self, file: &glib::KeyFile) {
        file.set_string(
            GROUP,
            "language",
            self.language.map_or("system", |language| language.key),
        );
        file.set_string(GROUP, "theme", self.theme.key());
        file.set_string(GROUP, "color-mode", self.mode.key());
        let controls = match self.controls {
            Some(true) => "show",
            Some(false) => "hide",
            None => "automatic",
        };
        file.set_string(GROUP, "window-controls", controls);
        for panel in Panel::ALL {
            file.set_string(GROUP, panel.key(), self.swatch(panel).key());
        }
    }

    pub(super) fn swatch(self, panel: Panel) -> Swatch {
        self.swatches[panel as usize]
    }

    pub(super) fn set_swatch(&mut self, panel: Panel, swatch: Swatch) {
        self.swatches[panel as usize] = swatch;
    }

    /// Whether the window has buttons such as Close.
    pub(super) fn shows_controls(self) -> bool {
        self.controls.unwrap_or_else(desktop::has_window_controls)
    }

    /// Show the buttons of the window or not. The usual choice for the desktop follows it.
    pub(super) fn show_controls(&mut self, show: bool) {
        self.controls = (show != desktop::has_window_controls()).then_some(show);
    }

    /// The names of the app's colors, for light or dark.
    fn colors(self, dark: bool) -> String {
        // The colors that GTK's own theme has names for come first.
        let shared = if dark {
            "@define-color window_bg_color #1b1d23; @define-color view_bg_color #14161a;
             @define-color theme_fg_color #e6e8ee; @define-color dim_fg_color #9aa1b0;
             @define-color borders #2d313a; @define-color accent_color #8c9bff;
             @define-color accent_fg_color #12141a; @define-color button_bg_color #2b2f38;
             @define-color icon_color #e6e8ee; @define-color warning_color #e0b050;
             @define-color error_color #ff7b86; @define-color link_color #8bbaff;
             @define-color navigation_bg_color #242835; @define-color favorite_color #ff5366;"
        } else {
            "@define-color window_bg_color #f3f4f7; @define-color view_bg_color #ffffff;
             @define-color theme_fg_color #23262e; @define-color dim_fg_color #666c7a;
             @define-color borders #dfe2e8; @define-color accent_color #4a5bd0;
             @define-color accent_fg_color #ffffff; @define-color button_bg_color #ffffff;
             @define-color icon_color #000000; @define-color warning_color #b7791f;
             @define-color error_color #b62a32; @define-color link_color #064fc4;
             @define-color navigation_bg_color #ffffff; @define-color favorite_color #dc202d;"
        };
        let mut css = shared.to_owned();
        // What is in no panel.
        css +=
            "@define-color accent_control @accent_color; @define-color accent_active @accent_color;
                @define-color accent_selected @files_selected;
                @define-color accent_selected_top @files_selected_top;";
        for panel in Panel::ALL {
            let name = panel.key();
            let swatch = self.swatch(panel);
            let heading = swatch.heading();
            let Shades {
                stripe,
                selected,
                active,
            } = swatch.shades(dark);
            // Less of it keeps pale text legible in the dark.
            let lift = if dark { 0.09 } else { 0.51 };
            // White text on it needs the dark shade in both.
            let button = swatch.shades(false).active;
            let (control, edge) = if dark {
                (active, format!("mix({heading}, white, 0.55)"))
            } else {
                (heading, heading.to_owned())
            };
            write!(
                css,
                "@define-color {name}_heading {heading};
                 @define-color {name}_heading_hover {button};
                 @define-color {name}_stripe {stripe};
                 @define-color {name}_selected {selected};
                 @define-color {name}_selected_top mix({selected}, white, {lift});
                 @define-color {name}_active {active};
                 @define-color {name}_control {control};
                 @define-color {name}_edge {edge};"
            )
            .expect("writing to a string works");
        }
        css
    }
}

/// Puts an [`Appearance`] to use for all windows, and follows the desktop.
pub(super) struct Style {
    display: gdk::Display,
    /// Takes away what the theme and the style sheet of the desktop say.
    reset: gtk::CssProvider,
    base: gtk::CssProvider,
    colors: gtk::CssProvider,
    chosen: RefCell<Appearance>,
    /// What the style sheets were made for.
    loaded: RefCell<Option<(Appearance, Preference)>>,
    desktop: Rc<Desktop>,
}

impl Style {
    /// Follow the desktop's preference, which the service `portal` knows.
    pub(super) fn new(portal: &'static str, appearance: Appearance) -> Rc<Self> {
        let style = Rc::new(Self {
            display: gdk::Display::default().expect("GTK has a display"),
            reset: gtk::CssProvider::new(),
            base: gtk::CssProvider::new(),
            colors: gtk::CssProvider::new(),
            chosen: RefCell::new(appearance),
            loaded: RefCell::default(),
            desktop: Desktop::new(portal),
        });
        for (provider, priority) in [
            (&style.reset, RESET),
            (&style.base, BASE),
            (&style.colors, COLORS),
        ] {
            provider.connect_parsing_error(|_, section, error| {
                glib::g_warning!("appearance", "{}: {error}", section.to_str());
                debug_assert!(false, "a style sheet has an error at {}", section.to_str());
            });
            gtk::style_context_add_provider_for_display(&style.display, provider, priority);
        }
        style.update();
        let weak = Rc::downgrade(&style);
        style.desktop.connect_changed(move || {
            if let Some(style) = weak.upgrade() {
                style.update();
            }
        });
        style
    }

    pub(super) fn show(&self, appearance: Appearance) {
        self.chosen.replace(appearance);
        self.update();
    }

    /// Have the desktop prefer dark, or not.
    #[cfg(all(test, windows))]
    pub(super) fn prefer_dark(&self, dark: bool) {
        self.desktop.set(Preference {
            dark,
            contrast: false,
        });
    }

    /// Whether the app is dark now. The desktop's theme may not have such a version.
    pub(super) fn is_dark(&self) -> bool {
        match self.chosen.borrow().mode {
            ColorMode::Light => false,
            ColorMode::Dark => true,
            ColorMode::Desktop => self.desktop.preference().dark,
        }
    }

    fn update(&self) {
        let appearance = *self.chosen.borrow();
        let preference = Preference {
            dark: self.is_dark(),
            contrast: self.desktop.preference().contrast,
        };
        let wanted = Some((appearance, preference));
        if self.loaded.replace(wanted) == wanted {
            return;
        }
        // GTK does not know what Windows prefers.
        let follows = !cfg!(windows)
            && appearance.theme == Theme::Desktop
            && appearance.mode == ColorMode::Desktop;
        desktop::prefer_dark((!follows).then_some(preference.dark));
        if appearance.theme == Theme::Desktop {
            self.reset.load_from_string("");
            self.base.load_from_string("");
        } else {
            self.reset.load_from_string("* { all: unset; }");
            let variant = match (preference.contrast, preference.dark) {
                (false, false) => "light",
                (false, true) => "dark",
                (true, false) => "hc",
                (true, true) => "hc-dark",
            };
            self.base.load_from_resource(&format!(
                "/org/gtk/libgtk/theme/Default/Default-{variant}.css"
            ));
        }
        // High contrast is GTK's own, as the shades of the app would lower it.
        let own = appearance.theme == Theme::Own && !preference.contrast;
        let mut colors = if own {
            let mut colors = appearance.colors(preference.dark);
            colors += &regions();
            colors += include_str!("appearance/own.css");
            if appearance.swatch(Panel::Files) == appearance.swatch(Panel::Playlist) {
                // Tinted like the playlist, the song that plays would seem to be selected.
                colors += ".example .files-playing {
                    background: @files_stripe;
                    box-shadow: inset 0 0 0 1px @files_edge;
                }";
            }
            colors
        } else {
            include_str!("appearance/other.css").to_owned()
        };
        for (swatch, key, _) in Swatch::ALL {
            let color = swatch.heading();
            write!(colors, ".chip.{key} {{ background: {color}; }}")
                .expect("writing to a string works");
        }
        self.colors.load_from_string(&colors);
        // The grids paint with colors that no rule for them uses, so GTK would not see the change.
        for window in gtk::Window::list_toplevels() {
            redraw_grids(&window);
        }
    }
}

impl Drop for Style {
    fn drop(&mut self) {
        for provider in [&self.reset, &self.base, &self.colors] {
            gtk::style_context_remove_provider_for_display(&self.display, provider);
        }
        desktop::prefer_dark(None);
    }
}

fn redraw_grids(widget: &gtk::Widget) {
    if widget.is::<Canvas>() {
        widget.queue_draw();
    }
    let mut child = widget.first_child();
    while let Some(widget) = child {
        redraw_grids(&widget);
        child = widget.next_sibling();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: &str) -> f64 {
        let part = |start| {
            let part = u8::from_str_radix(&color[start..start + 2], 16).unwrap();
            let part = f64::from(part) / 255.0;
            if part <= 0.04045 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(1) + 0.7152 * part(3) + 0.0722 * part(5)
    }

    fn contrast(a: &str, b: &str) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_and_marks_can_be_read_in_every_swatch() {
        for (swatch, name, _) in Swatch::ALL {
            assert!(contrast(swatch.heading(), "#ffffff") >= 4.5, "{name}");
            for (dark, text, view) in [(false, "#23262e", "#ffffff"), (true, "#e6e8ee", "#14161a")]
            {
                let shades = swatch.shades(dark);
                for background in [shades.stripe, shades.selected] {
                    assert!(contrast(background, text) >= 4.5, "{name} {background}");
                }
                let control = if dark {
                    shades.active
                } else {
                    swatch.heading()
                };
                let on_it = if dark { "#12141a" } else { "#ffffff" };
                assert!(contrast(control, on_it) >= 4.5, "{name} {dark}");
                // The least that marks and controls need.
                assert!(contrast(shades.active, view) >= 3.0, "{name} {dark}");
            }
        }
    }

    #[test]
    fn choices_are_kept_and_unknown_ones_have_their_defaults() {
        let file = glib::KeyFile::new();
        assert_eq!(Appearance::load(&file), Appearance::default());
        let mut appearance = Appearance {
            language: Some(Language::ENGLISH),
            theme: Theme::Gtk,
            mode: ColorMode::Dark,
            ..Appearance::default()
        };
        appearance.set_swatch(Panel::Files, Swatch::Amber);
        for show in [true, false] {
            appearance.show_controls(show);
            assert_eq!(appearance.shows_controls(), show);
            appearance.store(&file);
            assert_eq!(Appearance::load(&file), appearance);
        }
        file.set_string(GROUP, "theme", "later");
        file.set_string(GROUP, "language", "later");
        file.set_string(GROUP, "files", "later");
        let loaded = Appearance::load(&file);
        assert_eq!(loaded.theme, Theme::Own);
        assert_eq!(loaded.language, None);
        assert_eq!(loaded.mode, ColorMode::Dark);
        assert_eq!(loaded.swatch(Panel::Files), Swatch::Blue);
    }
}
