//! What there is to choose in the advanced view, which the app remembers for the next time.

use std::path::PathBuf;

use gtk::{
    accessible::{Property, Relation},
    prelude::*,
};
use media_organizer::{
    convert::{
        Bitrate, Channels, Depth, Encoding, Flac, MP3_BITRATES, MP3_RATES, Mp3, Options, Recipe,
        Taken, Target,
    },
    tr, tr_in,
};

use crate::ui::key_file;

/// The highest tones that LAME can be told to keep, in hertz.
const CUTOFFS: [u32; 14] = [
    22_000, 21_000, 20_000, 19_000, 18_000, 17_000, 16_000, 15_000, 14_000, 12_000, 10_000, 8000,
    6000, 4000,
];

/// The sample rates that FLAC files are often made with.
const FLAC_RATES: [u32; 6] = [192_000, 176_400, 96_000, 88_200, 48_000, 44_100];

/// The advanced view. It has the choices for every format, and shows those for one.
pub(super) struct Advanced {
    pub(super) view: gtk::Stack,
    mp3: Mp3Choices,
    flac: FlacChoices,
    /// Where they are kept.
    file: PathBuf,
}

struct Mp3Choices {
    way: Choice<Way>,
    /// How good a variable bitrate is.
    quality: Choice<u8>,
    /// How high another one is, in kbit/s.
    bitrate: Choice<u16>,
    channels: Choice<Channels>,
    effort: Choice<Option<u8>>,
    rate: Choice<Option<u32>>,
    cutoff: Choice<Option<u32>>,
    options: gtk::Entry,
    files: FileChoices,
}

struct FlacChoices {
    level: Choice<u8>,
    depth: Choice<Depth>,
    rate: Choice<Option<u32>>,
    options: gtk::Entry,
    files: FileChoices,
}

/// What there is to choose for every format.
struct FileChoices {
    tags: gtk::CheckButton,
    pictures: gtk::CheckButton,
    again: gtk::CheckButton,
    taken: Choice<Taken>,
}

/// How LAME decides on the size of a file.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Way {
    Variable,
    Constant,
    Average,
}

/// A list of things of which one is chosen.
struct Choice<T> {
    list: gtk::DropDown,
    /// The things, each with the word for it in the file.
    options: Vec<(String, T)>,
}

/// Something with a choice that the file can have.
trait Setting {
    fn word(&self) -> String;
    /// Choose what a word stands for. Nothing changes if it stands for nothing here.
    fn set_word(&self, word: &str);
    fn connect(&self, changed: Box<dyn Fn()>);
}

impl<T: Copy> Choice<T> {
    /// A list of things, each with its word and its title. The first one is chosen.
    fn new<W: ToString>(options: impl IntoIterator<Item = (W, String, T)>) -> Self {
        let options = options.into_iter();
        let (titles, options): (Vec<_>, Vec<_>) = options
            .map(|(word, title, option)| (title, (word.to_string(), option)))
            .unzip();
        let titles: Vec<_> = titles.iter().map(String::as_str).collect();
        let list = gtk::DropDown::from_strings(&titles);
        list.set_hexpand(true);
        Self { list, options }
    }

    /// The same for things that can also be left to something else.
    fn or_none(none: &str, options: impl IntoIterator<Item = (T, String)>) -> Choice<Option<T>>
    where
        T: ToString,
    {
        let first = (String::new(), none.to_owned(), None);
        let others = options.into_iter();
        let others = others.map(|(option, title)| (option.to_string(), title, Some(option)));
        Choice::new([first].into_iter().chain(others))
    }

    fn chosen(&self) -> T {
        let index = usize::try_from(self.list.selected()).unwrap_or(0);
        let option = self.options.get(index).or(self.options.first());
        option.expect("a list has something to choose").1
    }
}

impl<T: Copy> Setting for Choice<T> {
    fn word(&self) -> String {
        let index = usize::try_from(self.list.selected()).ok();
        let option = index.and_then(|index| self.options.get(index));
        option.map_or_default(|(word, _)| word.clone())
    }

    fn set_word(&self, word: &str) {
        let index = self.options.iter().position(|(known, _)| known == word);
        if let Some(index) = index.and_then(|index| u32::try_from(index).ok()) {
            self.list.set_selected(index);
        }
    }

    fn connect(&self, changed: Box<dyn Fn()>) {
        self.list.connect_selected_notify(move |_| changed());
    }
}

impl Setting for gtk::CheckButton {
    fn word(&self) -> String {
        self.is_active().to_string()
    }

    fn set_word(&self, word: &str) {
        if let Ok(is_active) = word.parse() {
            self.set_active(is_active);
        }
    }

    fn connect(&self, changed: Box<dyn Fn()>) {
        self.connect_toggled(move |_| changed());
    }
}

impl Setting for gtk::Entry {
    fn word(&self) -> String {
        self.text().into()
    }

    fn set_word(&self, word: &str) {
        self.set_text(word);
    }

    fn connect(&self, changed: Box<dyn Fn()>) {
        self.connect_changed(move |_| changed());
    }
}

impl Advanced {
    /// The view with the choices of the last time, as far as the file has any.
    pub(super) fn new(file: PathBuf) -> Self {
        let this = Self {
            view: gtk::Stack::builder().vhomogeneous(false).build(),
            mp3: Mp3Choices::new(),
            flac: FlacChoices::new(),
            file,
        };
        for target in Target::ALL {
            let (sound, files) = match target {
                Target::Mp3 => (this.mp3.view(), &this.mp3.files),
                Target::Flac => (this.flac.view(), &this.flac.files),
            };
            let page = gtk::Box::new(gtk::Orientation::Vertical, 6);
            page.append(&title(tr_in!("heading of settings", "Sound")));
            page.append(&sound);
            page.append(&title(tr_in!("heading of settings", "Files")));
            page.append(&files.view());
            this.view.add_named(&page, Some(target.title()));
        }
        this.view.set_visible(false);
        let file = key_file::read(&this.file);
        for (target, key, setting) in this.settings() {
            if let Ok(word) = file.string(target.title(), key) {
                setting.set_word(&word);
            }
        }
        this
    }

    /// All choices, with their formats and their names in the file.
    fn settings(&self) -> Vec<(Target, &'static str, &dyn Setting)> {
        let Self { mp3, flac, .. } = self;
        let own: [(_, _, &dyn Setting); _] = [
            (Target::Mp3, "bitrate-mode", &mp3.way),
            (Target::Mp3, "quality", &mp3.quality),
            (Target::Mp3, "bitrate", &mp3.bitrate),
            (Target::Mp3, "channels", &mp3.channels),
            (Target::Mp3, "effort", &mp3.effort),
            (Target::Mp3, "sample-rate", &mp3.rate),
            (Target::Mp3, "cutoff", &mp3.cutoff),
            (Target::Mp3, "options", &mp3.options),
            (Target::Flac, "level", &flac.level),
            (Target::Flac, "bits", &flac.depth),
            (Target::Flac, "sample-rate", &flac.rate),
            (Target::Flac, "options", &flac.options),
        ];
        let files = [(Target::Mp3, &mp3.files), (Target::Flac, &flac.files)];
        let files = files.into_iter().flat_map(|(target, files)| {
            let settings: [(_, _, &dyn Setting); _] = [
                (target, "tags", &files.tags),
                (target, "pictures", &files.pictures),
                (target, "again", &files.again),
                (target, "taken", &files.taken),
            ];
            settings
        });
        own.into_iter().chain(files).collect()
    }

    /// Call back when something is chosen, and when something is typed.
    pub(super) fn connect_changed(
        &self,
        chosen: impl Fn() + Clone + 'static,
        typed: impl Fn() + Clone + 'static,
    ) {
        for (_, key, setting) in self.settings() {
            if key == "options" {
                setting.connect(Box::new(typed.clone()));
            } else {
                setting.connect(Box::new(chosen.clone()));
            }
        }
    }

    /// Show the choices for a format. `is_mixed` says if some of the files have it already and others
    /// do not. Otherwise, there is nothing to choose about those that have it.
    pub(super) fn show(&self, target: Target, is_mixed: bool) {
        self.view.set_visible_child_name(target.title());
        self.files(target).again.set_visible(is_mixed);
    }

    fn files(&self, target: Target) -> &FileChoices {
        match target {
            Target::Mp3 => &self.mp3.files,
            Target::Flac => &self.flac.files,
        }
    }

    /// What the choices come to for a format, or what is wrong with them.
    pub(super) fn recipe(&self, target: Target) -> Result<Recipe, String> {
        let (encoding, options) = match target {
            Target::Mp3 => (Encoding::Mp3(self.mp3.chosen()), &self.mp3.options),
            Target::Flac => (Encoding::Flac(self.flac.chosen()), &self.flac.options),
        };
        let files = self.files(target);
        Ok(Recipe {
            encoding,
            options: Options::read(&options.text(), target)?,
            tags: files.tags.is_active(),
            pictures: files.pictures.is_active(),
            again: files.again.is_active(),
            taken: files.taken.chosen(),
        })
    }

    /// Keep the choices for a format for the next time.
    pub(super) fn remember(&self, target: Target) {
        let settings = self.settings().into_iter();
        let settings = settings.filter(|(one, ..)| *one == target);
        let stored = key_file::change(&self.file, |file| {
            for (_, key, setting) in settings {
                file.set_string(target.title(), key, &setting.word());
            }
        });
        if let Err(error) = stored {
            eprintln!("Could not save the choices for converting: {error}");
        }
    }
}

impl FileChoices {
    fn new(target: Target) -> Self {
        let check = |label: &str, is_active| {
            let check = gtk::CheckButton::with_mnemonic(label);
            check.set_active(is_active);
            check
        };
        let this = Self {
            tags: check(tr!("Copy _tags"), true),
            pictures: check(tr!("Copy _pictures"), true),
            again: check(
                &tr!(
                    // Translators: {format} is a file format, such as MP3.
                    "Convert {format} files a_gain",
                    format = target.title()
                ),
                false,
            ),
            taken: Choice::new([
                (
                    "leave-out",
                    tr!("Leave this file out").to_owned(),
                    Taken::LeaveOut,
                ),
                ("number", tr!("Add a number").to_owned(), Taken::Number),
            ]),
        };
        this.tags.set_tooltip_text(Some(tr!(
            "Also the list of subtracks. A CUE sheet beside the new file counts in any case."
        )));
        this
    }

    fn view(&self) -> gtk::Box {
        let checks = gtk::Box::new(gtk::Orientation::Horizontal, 24);
        for check in [&self.tags, &self.pictures, &self.again] {
            checks.append(check);
        }
        let names = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        names.append(&label(
            tr!("If a file with the new name is there"),
            &self.taken.list,
        ));
        self.taken.list.set_hexpand(false);
        names.append(&self.taken.list);
        let view = gtk::Box::new(gtk::Orientation::Vertical, 6);
        view.append(&checks);
        view.append(&names);
        view
    }
}

impl Mp3Choices {
    fn new() -> Self {
        let this = Self {
            way: Choice::new([
                (
                    "variable",
                    tr_in!("bitrate", "Variable").to_owned(),
                    Way::Variable,
                ),
                (
                    "constant",
                    tr_in!("bitrate", "Constant").to_owned(),
                    Way::Constant,
                ),
                (
                    "average",
                    tr_in!("bitrate", "Average").to_owned(),
                    Way::Average,
                ),
            ]),
            quality: Choice::new((0..=9).map(|quality| (quality, variable(quality), quality))),
            bitrate: Choice::new(MP3_BITRATES.map(|rate| (rate, tr!("{rate} kbit/s", rate), rate))),
            channels: Choice::new([
                ("joint", tr!("Joint stereo").to_owned(), Channels::Joint),
                (
                    "separate",
                    tr!("Separate stereo").to_owned(),
                    Channels::Separate,
                ),
                ("mono", tr!("Mono").to_owned(), Channels::Mono),
            ]),
            effort: Choice::or_none(
                by_encoder(),
                (0..=9).map(|effort| {
                    let title = match effort {
                        0 => tr!("0 (best and slowest)").to_owned(),
                        9 => tr!("9 (fastest)").to_owned(),
                        _ => effort.to_string(),
                    };
                    (effort, title)
                }),
            ),
            rate: Choice::or_none(
                tr!("Unchanged, up to 48 kHz"),
                MP3_RATES.map(|rate| (rate, kilohertz(rate))),
            ),
            cutoff: Choice::or_none(by_encoder(), CUTOFFS.map(|tone| (tone, kilohertz(tone)))),
            options: more("-reservoir 0"),
            files: FileChoices::new(Target::Mp3),
        };
        // Which of the two there is depends on the kind of bitrate.
        let [quality, bitrate] = [&this.quality.list, &this.bitrate.list].map(Clone::clone);
        bitrate.set_visible(false);
        this.way.list.connect_selected_notify(move |way| {
            quality.set_visible(way.selected() == 0);
            bitrate.set_visible(way.selected() != 0);
        });
        this
    }

    fn view(&self) -> gtk::Grid {
        let grid = grid();
        attach(&grid, (0, 0), tr!("Bitrate"), &self.way.list);
        attach(&grid, (1, 0), tr!("Quality"), &self.quality.list);
        grid.attach(&self.bitrate.list, 3, 0, 1, 1);
        name(&self.bitrate.list, tr!("Quality"));
        attach(&grid, (0, 1), tr!("Channels"), &self.channels.list);
        let effort = tr!(
            // Translators: How much work the encoder puts into a file.
            "Effort"
        );
        attach(&grid, (1, 1), effort, &self.effort.list);
        attach(&grid, (0, 2), tr!("Sample rate"), &self.rate.list);
        let cutoff = tr!(
            // Translators: The highest tone that a file keeps, such as 16 kHz, is chosen after this.
            "Cut off above"
        );
        attach(&grid, (1, 2), cutoff, &self.cutoff.list);
        attach_more(&grid, 3, &self.options);
        grid
    }

    fn chosen(&self) -> Mp3 {
        let bitrate = self.bitrate.chosen();
        Mp3 {
            bitrate: match self.way.chosen() {
                Way::Variable => Bitrate::Variable(self.quality.chosen()),
                Way::Constant => Bitrate::Constant(bitrate),
                Way::Average => Bitrate::Average(bitrate),
            },
            channels: self.channels.chosen(),
            effort: self.effort.chosen(),
            rate: self.rate.chosen(),
            cutoff: self.cutoff.chosen(),
        }
    }
}

impl FlacChoices {
    fn new() -> Self {
        let level = Choice::new((0..=12).map(|level| {
            let title = match level {
                0 => tr!("0 (fastest)").to_owned(),
                8 => tr!("8 (usual)").to_owned(),
                12 => tr!("12 (smallest)").to_owned(),
                _ => level.to_string(),
            };
            (level, title, level)
        }));
        level.set_word("8");
        Self {
            level,
            depth: Choice::new([
                (
                    "same",
                    tr!(
                        // Translators: At most 24 bits for each sample of the sound.
                        "Unchanged, up to 24"
                    )
                    .to_owned(),
                    Depth::Same,
                ),
                ("24", "24".to_owned(), Depth::Bits24),
                ("16", tr!("16, with dither").to_owned(), Depth::Bits16),
                (
                    "16-plain",
                    tr!("16, without dither").to_owned(),
                    Depth::Bits16Plain,
                ),
            ]),
            rate: Choice::or_none(
                tr!("Unchanged"),
                FLAC_RATES.map(|rate| (rate, kilohertz(rate))),
            ),
            options: more("-lpc_type cholesky"),
            files: FileChoices::new(Target::Flac),
        }
    }

    fn view(&self) -> gtk::Grid {
        let grid = grid();
        attach(
            &grid,
            (0, 0),
            tr_in!("compression", "Level"),
            &self.level.list,
        );
        let bits = tr!(
            // Translators: The bits of each sample of the sound.
            "Bits"
        );
        attach(&grid, (1, 0), bits, &self.depth.list);
        attach(&grid, (0, 1), tr!("Sample rate"), &self.rate.list);
        attach_more(&grid, 2, &self.options);
        grid
    }

    fn chosen(&self) -> Flac {
        Flac {
            level: self.level.chosen(),
            depth: self.depth.chosen(),
            rate: self.rate.chosen(),
        }
    }
}

fn by_encoder() -> &'static str {
    tr!("Chosen by the encoder")
}

/// What a variable bitrate of this quality comes to.
fn variable(quality: u8) -> String {
    let rate = Bitrate::Variable(quality).usual();
    match quality {
        0 => tr!(
            // Translators: V0 to V9 are the names of the qualities.
            "V0 (best, about {rate} kbit/s)",
            rate
        ),
        9 => tr!("V9 (smallest, about {rate} kbit/s)", rate),
        _ => tr!("V{quality} (about {rate} kbit/s)", quality, rate),
    }
}

fn kilohertz(rate: u32) -> String {
    tr!("{rate} kHz", rate = f64::from(rate) / 1000.0)
}

/// Where more options for FFmpeg are written.
fn more(example: &str) -> gtk::Entry {
    gtk::Entry::builder()
        .placeholder_text(tr!(
            // Translators: FFmpeg is a program. {example} is an option of it.
            "Options for FFmpeg, such as {example}",
            example
        ))
        .activates_default(true)
        .hexpand(true)
        .build()
}

fn title(text: &str) -> gtk::Label {
    let title = gtk::Label::builder().label(text).xalign(0.0);
    title.css_classes(["heading"]).margin_top(4).build()
}

fn grid() -> gtk::Grid {
    gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(12)
        .build()
}

fn name(widget: &impl IsA<gtk::Widget>, name: &str) {
    widget
        .upcast_ref::<gtk::Widget>()
        .update_property(&[Property::Label(name)]);
}

/// The label of a widget.
fn label(text: &str, widget: &impl IsA<gtk::Widget>) -> gtk::Label {
    let label = gtk::Label::builder().label(text).xalign(0.0).build();
    let widget = widget.upcast_ref::<gtk::Widget>();
    widget.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
    label
}

/// Put a widget with its label into one of the two halves of a row.
fn attach(grid: &gtk::Grid, (half, row): (i32, i32), text: &str, widget: &gtk::DropDown) {
    grid.attach(&label(text, widget), half * 2, row, 1, 1);
    grid.attach(widget, half * 2 + 1, row, 1, 1);
}

fn attach_more(grid: &gtk::Grid, row: i32, options: &gtk::Entry) {
    grid.attach(&label(tr!("More options"), options), 0, row, 1, 1);
    grid.attach(options, 1, row, 3, 1);
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Run by the tests of the windows, which have GTK.
    pub(in crate::ui) fn the_usual_settings_come_first() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("converting.ini");
        let advanced = Advanced::new(file.clone());
        for target in Target::ALL {
            assert_eq!(advanced.recipe(target), Ok(Recipe::usual(target)));
        }

        // All of them come back, and words that stand for nothing change nothing.
        let word = |setting: &dyn Setting, word: &str| {
            setting.set_word(word);
            assert_eq!(setting.word(), word);
        };
        let files = ["false", "false", "true", "number"];
        let words = [
            "average",
            "3",
            "96",
            "separate",
            "2",
            "32000",
            "16000",
            "-reservoir 0",
            "12",
            "16-plain",
            "44100",
            "-lpc_type \"a b\"",
        ];
        let words = words.into_iter().chain(files).chain(files);
        for ((.., setting), text) in advanced.settings().into_iter().zip(words) {
            word(setting, text);
        }
        advanced.remember(Target::Mp3);
        let kept = Advanced::new(file.clone());
        let mp3 = advanced.recipe(Target::Mp3);
        assert_eq!(kept.recipe(Target::Mp3), mp3);
        let usual = Ok(Recipe::usual(Target::Flac));
        assert_eq!(kept.recipe(Target::Flac), usual, "each format has its own");
        advanced.remember(Target::Flac);
        for target in Target::ALL {
            let kept = Advanced::new(file.clone());
            assert_eq!(kept.recipe(target), advanced.recipe(target));
        }
        for (target, key, setting) in advanced.settings() {
            if key != "options" {
                let before = setting.word();
                setting.set_word("nothing");
                assert_eq!(setting.word(), before, "{target:?} {key}");
            }
        }
    }
}
