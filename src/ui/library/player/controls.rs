//! What the player bar consists of.

use gtk::{accessible::Property, pango, prelude::*};
use media_organizer::tags::Field;

use media_organizer::{tr, tr_in};

use super::{super::artwork::Cover, FULL, fields::Fields, flexible::Flexible, yielding::Yielding};
use crate::ui::{
    appearance::Panel,
    icons::Icon,
    stars::{self, Stars},
};

/// The widths of the seek track and of what is at the right end.
const SEEK: (i32, i32) = (150, 384);
/// The space between the buttons that are only an icon.
pub(super) const ACTIONS: i32 = 12;
/// The size of the cover.
const COVER: i32 = 56;
/// The seconds that the seek track moves by with the arrow keys and with Page Up and Page Down.
const STEPS: (f64, f64) = (5.0, 30.0);

pub(in crate::ui::library) struct Controls {
    pub(in crate::ui::library) widget: gtk::Box,
    pub(in crate::ui::library) button: gtk::Button,
    pub(in crate::ui::library) shuffle: gtk::ToggleButton,
    pub(in crate::ui::library) repeat: gtk::ToggleButton,
    pub(in crate::ui::library) crossfade: gtk::ToggleButton,
    pub(in crate::ui::library) equalizer: gtk::ToggleButton,
    /// Opens the picture of a video or the visualizer, which says how it looks.
    pub(in crate::ui::library) picture: gtk::ToggleButton,
    pub(in crate::ui::library) seek: gtk::Scale,
    pub(in crate::ui::library) time: gtk::Label,
    pub(in crate::ui::library) cover: Cover,
    pub(in crate::ui::library) text: Fields,
    pub(in crate::ui::library) about: Fields,
    pub(in crate::ui::library) favorite: gtk::ToggleButton,
    pub(in crate::ui::library) stars: Stars,
    pub(in crate::ui::library) mute: gtk::ToggleButton,
    pub(in crate::ui::library) volume: gtk::Scale,
    pub(in crate::ui::library) level: gtk::Label,
}

impl Controls {
    pub(super) fn new() -> Self {
        let button =
            control::<gtk::Button>("win.play-pause", tr_in!("command", "Play"), Icon::Play);
        let transport = row(8);
        for button in [
            &control("win.previous", tr!("Previous (Ctrl+B)"), Icon::Previous),
            &button,
            &control("win.stop", tr!("Stop (Ctrl+Shift+P)"), Icon::Stop),
            &control("win.next", tr!("Next (Ctrl+N)"), Icon::Next),
        ] {
            button.set_css_classes(&["transport"]);
            button.set_valign(gtk::Align::Center);
            transport.append(button);
        }
        let digits = pango::AttrList::new();
        // Keeps them from moving as they change.
        digits.insert(pango::AttrFontFeatures::new("tnum=1"));
        let time = gtk::Label::builder()
            .attributes(&digits)
            .hexpand(true)
            .xalign(1.0)
            .build();
        let level = gtk::Label::builder()
            .attributes(&digits)
            .width_chars(5)
            .xalign(1.0)
            .build();
        let shuffle = icon("win.shuffle", tr!("Shuffle (Ctrl+U)"), Icon::Shuffle);
        let repeat = icon("win.repeat", tr!("Repeat: off"), Icon::Repeat);
        let crossfade = icon("win.crossfade", tr!("Crossfade"), Icon::Crossfade);
        let equalizer = icon("win.equalizer", tr!("Equalizer: off"), Icon::Equalizer);
        let picture = icon("win.picture", tr!("Visualizer"), Icon::Visualizer);
        let mute = icon("win.mute", tr!("Mute (Ctrl+M)"), Icon::Speaker(3));
        let seek = track(tr_in!("player", "Position"), 1.0);
        seek.set_increments(STEPS.0, STEPS.1);
        seek.set_sensitive(false);
        let volume = track(tr_in!("player", "Volume"), FULL);
        volume.set_increments(5.0, 20.0);
        volume.set_round_digits(0);
        let favorite = icon(
            "win.favorite",
            Field::Favorite.display_name(),
            Icon::Heart(false),
        );
        favorite.add_css_class("favorite");
        let stars = Stars::new();

        let below = Yielding::new();
        below.keep(&shuffle);
        below.keep(&repeat);
        below.keep(&crossfade);
        below.yielding(1, &equalizer);
        below.keep(&picture);
        below.yielding(0, &time);
        let place = gtk::Box::new(gtk::Orientation::Vertical, 6);
        place.set_valign(gtk::Align::Center);
        place.append(&seek);
        place.append(&below);

        let cover = Cover::slot(COVER);
        let text = Fields::with_class("song");
        let about = Fields::with_class("dim-label");
        let lines = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        lines.append(&text);
        lines.append(&about);

        let widget = row(12);
        widget.add_css_class("player");
        // It plays the playlist.
        widget.add_css_class(&Panel::Playlist.region());
        widget.append(&transport);
        widget.append(&Flexible::new(SEEK.0, SEEK.1, &place));
        widget.append(&divider());
        widget.append(&cover);
        widget.append(&lines);
        widget.append(&divider());
        widget.append(&marks_above_volume(
            &favorite, &stars, &mute, &volume, &level,
        ));
        Self {
            widget,
            button,
            shuffle,
            repeat,
            crossfade,
            equalizer,
            picture,
            seek,
            time,
            cover,
            text,
            about,
            favorite,
            stars,
            mute,
            volume,
            level,
        }
    }
}

fn row(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

fn divider() -> gtk::Separator {
    let divider = gtk::Separator::new(gtk::Orientation::Vertical);
    divider.set_margin_top(4);
    divider.set_margin_bottom(4);
    divider
}

/// The heart and the stars, in line with the volume below them.
fn marks_above_volume(
    favorite: &gtk::ToggleButton,
    stars: &Stars,
    mute: &gtk::ToggleButton,
    volume: &gtk::Scale,
    level: &gtk::Label,
) -> gtk::Grid {
    volume.set_width_request(stars::WIDTH);
    // The stars have this space before them already.
    volume.set_margin_start(stars::BEFORE);
    level.set_margin_start(stars::BEFORE);
    let grid = gtk::Grid::builder()
        .column_spacing(ACTIONS - stars::BEFORE)
        .row_spacing(4)
        .valign(gtk::Align::Center)
        .build();
    grid.attach(favorite, 0, 0, 1, 1);
    grid.attach(stars, 1, 0, 1, 1);
    grid.attach(mute, 0, 1, 1, 1);
    grid.attach(volume, 1, 1, 1, 1);
    grid.attach(level, 2, 1, 1, 1);
    grid
}

fn track(label: &str, end: f64) -> gtk::Scale {
    let track = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, end, 1.0);
    track.set_draw_value(false);
    track.update_property(&[Property::Label(label)]);
    track
}

/// A button of the player for an action of the window.
fn control<B: IsA<gtk::Button> + Default>(action: &str, label: &str, icon: Icon) -> B {
    let control = B::default();
    let button: &gtk::Button = control.upcast_ref();
    button.set_action_name(Some(action));
    button.set_child(Some(&icon.image()));
    button.set_tooltip_text(Some(label));
    // Clicking it keeps keyboard focus in the list.
    button.set_focus_on_click(false);
    button.update_property(&[Property::Label(label)]);
    control
}

/// The same with nothing but its icon, which shows whether it is on.
fn icon(action: &str, label: &str, icon: Icon) -> gtk::ToggleButton {
    let button = control::<gtk::ToggleButton>(action, label, icon);
    button.add_css_class("icon-only");
    button.set_has_frame(false);
    button
}
