//! The equalizer: a window beside that of the library, with a slider for each part of the sound.

mod curve;

use std::{
    cell::{Cell, OnceCell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{
    accessible::{Property, Relation},
    glib,
    prelude::*,
};
use media_organizer::{
    player::{BANDS, Equalizer, MOST},
    tr, tr_mark_in,
    translation::find_in,
};

use self::curve::Curve;
use crate::ui::{
    appearance::Panel,
    dialog,
    icons::Icon,
    key_file,
    presets::{BuiltIn, Presets, Presettable, Row},
};

/// Where the settings file has what is set.
const GROUP: &str = "Equalizer";

/// The presets that come with the app: their key in the settings file, their name, the preamp and
/// the bands. The preamp makes room for what is raised the most, to which several bands add.
const BUILT_IN: [(&str, &str, i8, [i8; BANDS.len()]); 8] = [
    (
        "flat",
        tr_mark_in!("equalizer preset", "Flat"),
        0,
        [0; BANDS.len()],
    ),
    (
        "acoustic",
        tr_mark_in!("equalizer preset", "Acoustic"),
        -6,
        [3, 3, 2, 0, -2, -1, 2, 4, 3, 1],
    ),
    (
        "bass-boost",
        tr_mark_in!("equalizer preset", "Bass Boost"),
        -8,
        [6, 6, 4, 2, 1, 0, 0, 0, 0, 0],
    ),
    (
        "classical",
        tr_mark_in!("equalizer preset", "Classical"),
        -5,
        [4, 3, 2, 1, -1, -1, 0, 2, 3, 4],
    ),
    (
        "electronic",
        tr_mark_in!("equalizer preset", "Electronic"),
        -7,
        [5, 4, 1, -2, 0, 2, 0, 2, 4, 5],
    ),
    (
        "rock",
        tr_mark_in!("equalizer preset", "Rock"),
        -8,
        [5, 4, 2, -1, -3, -1, 2, 4, 5, 4],
    ),
    (
        "spoken-word",
        tr_mark_in!("equalizer preset", "Spoken Word"),
        -6,
        [-6, -4, -2, 0, 2, 4, 4, 2, 0, -2],
    ),
    (
        "treble-boost",
        tr_mark_in!("equalizer preset", "Treble Boost"),
        -8,
        [0, 0, 0, 0, 0, 1, 2, 3, 5, 5],
    ),
];

/// The widths of the numbers of the lines, the preamp and a band, and the least height of a slider.
const NUMBERS: i32 = 42;
const PREAMP: i32 = 72;
const BAND: i32 = 52;
const HEIGHT: i32 = 192;

/// What is set, which stays while the equalizer is turned off, and the presets for it.
pub(super) struct Equalizing {
    /// The settings file. That of the user's own presets is beside it.
    settings: PathBuf,
    enabled: Cell<bool>,
    current: Cell<Equalizer>,
    presets: RefCell<Presets<Equalizer>>,
    window: glib::WeakRef<gtk::Window>,
    /// Told after each change of what is heard.
    changed: OnceCell<Box<dyn Fn()>>,
}

/// Decibels as they are shown, with a sign.
fn decibels(gain: i8) -> String {
    match gain {
        0 => "0".to_owned(),
        1.. => format!("+{gain}"),
        ..0 => format!("−{}", gain.unsigned_abs()),
    }
}

/// The name of a band, short and in full.
fn frequency(middle: f64) -> [String; 2] {
    if middle < 1000.0 {
        let middle = middle.round();
        [
            middle.to_string(),
            tr!("{frequency} Hz", frequency = middle),
        ]
    } else {
        let thousands = middle / 1000.0;
        [
            // Translators: {thousands} is a number. The unit below the slider is Hz.
            tr!("{thousands}k", thousands),
            tr!("{frequency} kHz", frequency = thousands),
        ]
    }
}

fn load(file: &glib::KeyFile, group: &str) -> Option<Equalizer> {
    let gain = |gain: i32| i8::try_from(gain.clamp((-MOST).into(), MOST.into())).ok();
    let bands = file.integer_list(group, "bands").ok()?;
    let bands: Option<Vec<_>> = bands.into_iter().map(gain).collect();
    Some(Equalizer {
        preamp: gain(file.integer(group, "preamp").ok()?)?,
        bands: bands?.try_into().ok()?,
    })
}

fn store(equalizer: &Equalizer, file: &glib::KeyFile, group: &str) {
    file.set_integer(group, "preamp", equalizer.preamp.into());
    let bands: String = equalizer.bands.map(|gain| format!("{gain};")).concat();
    file.set_value(group, "bands", &bands);
}

fn presets_file(settings: &Path) -> PathBuf {
    settings.with_file_name("equalizer-presets.ini")
}

impl Equalizing {
    /// What the settings file has. Without one, the equalizer is turned off and changes nothing.
    pub(super) fn new(settings: &Path) -> Rc<Self> {
        let built_in = BUILT_IN.map(|(_, name, preamp, bands)| {
            let equalizer = Equalizer { preamp, bands };
            BuiltIn::new(name, find_in("equalizer preset", name), equalizer)
        });
        let mut presets = Presets::new(built_in.into(), 0);
        presets.load(&key_file::read(&presets_file(settings)), load);
        let file = key_file::read(settings);
        if let Ok(name) = file.string(GROUP, "own") {
            presets.choose_named(&name);
        } else if let Ok(chosen) = file.string(GROUP, "built-in")
            && let Some(index) = BUILT_IN.iter().position(|(key, ..)| *key == chosen)
        {
            presets.choose(index);
        }
        Rc::new(Self {
            settings: settings.to_owned(),
            enabled: Cell::new(file.boolean(GROUP, "enabled").unwrap_or(false)),
            current: Cell::new(load(&file, GROUP).unwrap_or(*presets.chosen())),
            presets: RefCell::new(presets),
            window: glib::WeakRef::new(),
            changed: OnceCell::new(),
        })
    }

    /// Call this after each change of what is heard.
    pub(super) fn connect(&self, changed: impl Fn() + 'static) {
        assert!(self.changed.set(Box::new(changed)).is_ok(), "only one can");
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.enabled.get()
    }

    /// What the player is to do.
    pub(super) fn heard(&self) -> Equalizer {
        if self.is_enabled() {
            self.current.get()
        } else {
            Equalizer::default()
        }
    }

    /// The name of what is set.
    pub(super) fn name(&self) -> String {
        self.presets.borrow().label(self.differs())
    }

    fn differs(&self) -> bool {
        self.current.get() != *self.presets.borrow().chosen()
    }

    fn set(&self, equalizer: Equalizer) {
        self.current.set(equalizer);
        self.tell();
    }

    fn tell(&self) {
        if let Some(changed) = self.changed.get() {
            changed();
        }
    }

    /// Keep the equalizer with the rest of the player.
    pub(super) fn store(&self, file: &glib::KeyFile) {
        let presets = self.presets.borrow();
        file.set_boolean(GROUP, "enabled", self.enabled.get());
        let (key, other, value) = match presets.own_name() {
            Some(name) => ("own", "built-in", name),
            None => ("built-in", "own", BUILT_IN[presets.index()].0),
        };
        file.set_string(GROUP, key, value);
        // Usually, it is not there.
        let _ = file.remove_key(GROUP, other);
        store(&self.current.get(), file, GROUP);
    }

    /// Open the window, or show the one that is open.
    pub(super) fn open(self: &Rc<Self>, parent: &gtk::Window) {
        if let Some(window) = self.window.upgrade() {
            window.present();
            return;
        }
        let (window, content) = dialog::titled(parent, Icon::Equalizer, tr!("Equalizer"), -1);
        window.set_modal(false);
        window.set_resizable(false);
        dialog::set_panel(&window, Panel::Playlist);
        content.set_spacing(14);
        self.window.set(Some(&window));
        let sliders = Rc::new(Sliders::new(Rc::clone(self)));
        let presets = Row::new(Rc::downgrade(&sliders));

        let enabled = gtk::CheckButton::with_mnemonic(tr!("_Enabled"));
        enabled.set_active(self.is_enabled());
        enabled.set_halign(gtk::Align::End);
        enabled.set_hexpand(true);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        top.append(&presets.widget);
        top.append(&enabled);
        content.append(&top);
        content.append(&sliders.widget);

        let flat = gtk::Button::with_mnemonic(tr!("_Reset to Flat"));
        flat.set_halign(gtk::Align::Start);
        flat.set_hexpand(true);
        let close = gtk::Button::with_mnemonic(tr!("_Close"));
        dialog::close_on_click(&close, &window);
        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        bottom.append(&flat);
        bottom.append(&close);
        content.append(&bottom);

        for part in [
            presets.widget.upcast_ref::<gtk::Widget>(),
            sliders.widget.upcast_ref(),
            flat.upcast_ref(),
        ] {
            enabled
                .bind_property("active", part, "sensitive")
                .sync_create()
                .build();
        }
        let this = Rc::downgrade(self);
        enabled.connect_toggled(move |enabled| {
            if let Some(this) = this.upgrade() {
                this.enabled.set(enabled.is_active());
                this.tell();
            }
        });
        let to_flat = Rc::downgrade(&presets);
        flat.connect_clicked(glib::clone!(
            #[weak]
            sliders,
            move |_| {
                sliders.presets().borrow_mut().choose(0);
                sliders.apply();
                if let Some(presets) = to_flat.upgrade() {
                    presets.update();
                }
            }
        ));
        sliders.connect(&presets);
        sliders.show();
        presets.update();
        // The widgets only have weak references to these.
        let open = RefCell::new(Some((sliders, presets)));
        window.connect_destroy(move |_| {
            drop(open.take());
        });
        window.present();
    }

    /// Close the window as the library closes.
    pub(super) fn close(&self) {
        if let Some(window) = self.window.upgrade() {
            window.destroy();
        }
    }
}

/// The sliders in the window.
struct Sliders {
    equalizing: Rc<Equalizing>,
    widget: gtk::Overlay,
    curve: Curve,
    /// That of the preamp and those of the bands, each with its value above it.
    all: Vec<(gtk::Scale, gtk::Label)>,
    /// Whether they are being set to what the equalizer has.
    filling: Cell<bool>,
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::new(Some(text))
}

/// A slider with its value above it, called `short` below it and `name` in full.
fn slider(
    grid: &gtk::Grid,
    column: i32,
    width: i32,
    [short, name]: [&str; 2],
) -> (gtk::Scale, gtk::Label) {
    let most = f64::from(MOST);
    let scale = gtk::Scale::with_range(gtk::Orientation::Vertical, -most, most, 1.0);
    scale.set_draw_value(false);
    scale.set_has_origin(false);
    scale.set_inverted(true);
    scale.set_round_digits(0);
    // A step of the mouse wheel goes by the second one.
    scale.set_increments(1.0, 1.0);
    scale.set_size_request(width, HEIGHT);
    scale.update_property(&[Property::Label(name)]);
    let (value, title) = (label(""), label(short));
    title.add_css_class("dim-label");
    scale.update_relation(&[Relation::DescribedBy(&[value.upcast_ref()])]);
    grid.attach(&value, column, 0, 1, 1);
    grid.attach(&scale, column, 1, 1, 1);
    grid.attach(&title, column, 2, 1, 1);
    (scale, value)
}

impl Sliders {
    fn new(equalizing: Rc<Equalizing>) -> Self {
        let grid = gtk::Grid::builder().row_spacing(6).build();
        let (unit, hertz) = (label(tr!("dB")), label(tr!("Hz")));
        unit.set_width_request(NUMBERS);
        for (row, label) in [(0, &unit), (2, &hertz)] {
            label.add_css_class("dim-label");
            grid.attach(label, 0, row, 1, 1);
        }
        let mut all = vec![slider(&grid, 1, PREAMP, [tr!("Preamp"); 2])];
        let line = gtk::Separator::new(gtk::Orientation::Vertical);
        grid.attach(&line, 2, 0, 1, 3);
        for (column, middle) in (3..).zip(BANDS) {
            let [short, name] = frequency(middle);
            all.push(slider(&grid, column, BAND, [&short, &name]));
        }
        let bands: Vec<_> = all[1..].iter().map(|(scale, _)| scale.clone()).collect();
        let curve = Curve::new(&bands, &unit);
        let widget = gtk::Overlay::builder().child(&curve).build();
        widget.add_overlay(&grid);
        widget.set_measure_overlay(&grid, true);
        widget.set_css_classes(&["view", "equalizer"]);
        Self {
            equalizing,
            widget,
            curve,
            all,
            filling: Cell::default(),
        }
    }

    /// Have the sliders change what is heard, and what the row of the presets shows.
    fn connect(self: &Rc<Self>, presets: &Rc<Row<Self>>) {
        for (index, (scale, _)) in self.all.iter().enumerate() {
            let (sliders, presets) = (Rc::downgrade(self), Rc::downgrade(presets));
            scale.connect_value_changed(move |scale| {
                let Some((sliders, presets)) = sliders.upgrade().zip(presets.upgrade()) else {
                    return;
                };
                if sliders.filling.get() {
                    return;
                }
                #[expect(clippy::cast_possible_truncation, reason = "the ends are smaller")]
                let gain = scale.value().round() as i8;
                let mut equalizer = sliders.equalizing.current.get();
                match index.checked_sub(1) {
                    Some(band) => equalizer.bands[band] = gain,
                    None => equalizer.preamp = gain,
                }
                if equalizer != sliders.equalizing.current.get() {
                    sliders.equalizing.set(equalizer);
                    sliders.show_values();
                    presets.update();
                }
            });
        }
    }

    /// Put the sliders where the equalizer has them.
    fn show(&self) {
        let Equalizer { preamp, bands } = self.equalizing.current.get();
        self.filling.set(true);
        for (gain, (scale, _)) in [preamp].into_iter().chain(bands).zip(&self.all) {
            scale.set_value(gain.into());
        }
        self.filling.set(false);
        self.show_values();
    }

    fn show_values(&self) {
        let Equalizer { preamp, bands } = self.equalizing.current.get();
        for (gain, (scale, value)) in [preamp].into_iter().chain(bands).zip(&self.all) {
            let gain = decibels(gain);
            value.set_text(&gain);
            scale.update_property(&[Property::ValueText(&tr!("{gain} dB", gain))]);
        }
        self.curve.queue_draw();
    }
}

impl Presettable for Sliders {
    type Value = Equalizer;

    fn presets(&self) -> &RefCell<Presets<Equalizer>> {
        &self.equalizing.presets
    }

    fn current(&self, _former: &Equalizer) -> Equalizer {
        self.equalizing.current.get()
    }

    fn changed(&self) -> bool {
        self.equalizing.differs()
    }

    fn apply(&self) {
        let chosen = *self.equalizing.presets.borrow().chosen();
        self.equalizing.set(chosen);
        self.show();
    }

    fn store(&self) {
        let path = presets_file(&self.equalizing.settings);
        let presets = self.equalizing.presets.borrow();
        if let Err(error) = key_file::change(&path, |file| presets.store(file, store)) {
            eprintln!("Could not save the presets of the equalizer: {error}");
        }
        drop(presets);
        self.equalizing.tell();
    }
}

#[cfg(test)]
mod tests {
    use std::{
        f64::consts::{LN_2, TAU},
        fs,
    };

    use super::*;

    #[test]
    fn what_is_set_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("config/settings.ini");
        let first = Equalizing::new(&settings);
        assert!(!first.is_enabled());
        assert_eq!(first.name(), "Flat");
        assert!(!settings.exists(), "nothing was set");

        first.enabled.set(true);
        first.presets.borrow_mut().choose(5);
        let rock = *first.presets.borrow().chosen();
        first.set(rock);
        key_file::change(&settings, |file| first.store(file)).unwrap();
        let again = Equalizing::new(&settings);
        assert_eq!((again.name().as_str(), again.heard()), ("Rock", rock));

        let mut own = rock;
        own.bands[9] = -MOST;
        again.set(own);
        assert_eq!(again.name(), "Custom");
        again.presets.borrow_mut().save("Mine", own);
        let sliders = |it: &Rc<Equalizing>| it.presets.borrow().own().to_vec();
        key_file::change(&presets_file(&settings), |file| {
            again.presets.borrow().store(file, store);
        })
        .unwrap();
        own.preamp = 1;
        again.set(own);
        again.enabled.set(false);
        key_file::change(&settings, |file| again.store(file)).unwrap();
        let last = Equalizing::new(&settings);
        assert_eq!(last.name(), "Mine (changed)");
        assert_eq!(last.current.get(), own);
        assert_eq!(last.heard(), Equalizer::default(), "it is turned off");
        assert_eq!(sliders(&last), sliders(&again));
        let kept = key_file::read(&settings);
        assert!(!kept.has_key(GROUP, "built-in").unwrap());
    }

    #[test]
    fn a_file_with_something_else_is_no_reason_for_noise() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.ini");
        for (values, gains) in [
            (
                "preamp=99\nbands=-99;0;0;0;0;0;0;0;0;300;",
                Some((MOST, -MOST)),
            ),
            ("preamp=1\nbands=1;2;3;", None),
            ("preamp=1\nbands=loud;", None),
            ("bands=1;1;1;1;1;1;1;1;1;1;", None),
        ] {
            let text = format!("[Equalizer]\nenabled=true\nbuilt-in=gone\n{values}\n");
            fs::write(&settings, text).unwrap();
            let heard = Equalizing::new(&settings).heard();
            let found = (heard != Equalizer::default()).then_some((heard.preamp, heard.bands[0]));
            assert_eq!(found, gains, "{values}");
        }
    }

    /// How much louder a tone gets by a band that is raised, in decibels, at this many samples a
    /// second. This is the filter that the player uses: the peaking one of the usual collection by
    /// Robert Bristow-Johnson, an octave wide.
    fn raised(tone: f64, middle: f64, gain: i8, rate: f64) -> f64 {
        let gain = 10_f64.powf(f64::from(gain) / 40.0);
        let angle = TAU * middle / rate;
        let wide = angle.sin() * (LN_2 / 2.0 * angle / angle.sin()).sinh();
        let power = |wide: f64| {
            // Of 1 + wide - 2 * cos(angle) * z + (1 - wide) * z², where z is on the unit circle.
            let (sin, cos) = (TAU * tone / rate).sin_cos();
            let real = 2.0 * (cos - angle.cos());
            real.powi(2) + (2.0 * wide * sin).powi(2)
        };
        10.0 * (power(wide * gain) / power(wide / gain)).log10()
    }

    /// Otherwise, a loud song would be distorted.
    #[test]
    fn the_preamps_of_the_presets_make_room_for_their_bands() {
        for (key, _, preamp, bands) in BUILT_IN {
            let at = |tone, rate| -> f64 {
                let bands = BANDS.iter().zip(bands);
                let raised = bands.map(|(middle, gain)| raised(tone, *middle, gain, rate));
                raised.sum()
            };
            let tones = (0..400).map(|step| 20.0 * 2_f64.powf(f64::from(step) / 40.0));
            let raised = tones.flat_map(|tone| [44_100.0, 48_000.0].map(|rate| at(tone, rate)));
            let most = raised.fold(0.0, f64::max);
            let room = -f64::from(preamp) - most;
            assert!((0.0..1.0).contains(&room), "{key}: {most}");
        }
    }

    #[test]
    fn numbers_are_short_and_have_signs() {
        assert_eq!([-12, 0, 3].map(decibels), ["−12", "0", "+3"]);
        let names = BANDS.map(|middle| frequency(middle)[0].clone());
        let expected = [
            "31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
        ];
        assert_eq!(names, expected);
        assert_eq!(frequency(62.5)[1], "63 Hz");
        assert_eq!(frequency(16000.0)[1], "16 kHz");
    }
}
