//! The lyrics of the song that is played. If their lines have times, they move with it.

use std::{
    borrow::Cow,
    cell::{Cell, OnceCell, RefCell},
    ops::Range,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{gdk, gio, glib, graphene, pango, prelude::*};
use media_organizer::{
    lyrics::{self, Lyrics},
    tags::Field,
    tr,
};

/// How opaque the lines are that are not heard now.
const FADED: u16 = u16::MAX / 100 * 60;

/// Which part of the height of the view the line that is heard is kept in. What is above the lyrics
/// stays in view for the first lines, and there are always some of the next lines.
const HEIGHTS: [f32; 2] = [0.2, 0.6];

/// How far the pointer can move in a click, in pixels.
const STILL: f64 = 6.0;

/// Where the player is in the song, and whether that goes on.
#[derive(Clone, Copy, Debug)]
pub(in crate::ui::library) struct Place {
    pub position: Duration,
    pub moves: bool,
}

/// The song that the lyrics are of.
#[derive(Default)]
struct Asked {
    /// The number of its news from the player.
    number: Option<u64>,
    /// The lyrics in its tags. There are none if the user hides them everywhere.
    tags: Option<Vec<String>>,
    /// Those of the file beside it, with its name, once that was read.
    beside: Option<(String, String)>,
}

/// What is told the time of a line that was clicked.
type Chosen = Box<dyn Fn(Duration)>;

pub(in crate::ui::library) struct Words {
    pub(super) widget: gtk::Box,
    label: gtk::Label,
    /// Says which file they are from, if it is not the song.
    source: gtk::Label,
    /// Says that there is more than what is shown.
    more: gtk::Label,
    asked: RefCell<Asked>,
    lyrics: RefCell<Lyrics>,
    /// The bytes of the line that is heard.
    current: RefCell<Option<Range<usize>>>,
    /// Whether the line that was heard was in view when the song ended or this was hidden. The next
    /// one is to be as well then.
    followed: Cell<bool>,
    /// Where the player was, and when.
    place: Cell<Option<(Place, Instant)>>,
    /// Goes on to the next line.
    next: RefCell<Option<glib::SourceId>>,
    chosen: OnceCell<Chosen>,
}

impl Words {
    pub(super) fn new() -> Rc<Self> {
        let title = gtk::Label::builder()
            .label(Field::Lyrics.display_name())
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["card-title"])
            .build();
        let note = || {
            gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .wrap_mode(pango::WrapMode::WordChar)
                .css_classes(["dim-label"])
                .visible(false)
                .build()
        };
        let (source, more) = (note(), note());
        more.set_text(tr!(
            "This is only the start, as the lyrics are too long to show here."
        ));
        let label = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .selectable(true)
            .focus_on_click(false)
            .css_classes(["lyrics"])
            .build();
        let widget = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .css_classes(["card"])
            .visible(false)
            .build();
        widget.append(&title);
        widget.append(&source);
        widget.append(&label);
        widget.append(&more);
        let words = Rc::new(Self {
            widget,
            label,
            source,
            more,
            asked: RefCell::default(),
            lyrics: RefCell::default(),
            current: RefCell::default(),
            followed: Cell::default(),
            place: Cell::default(),
            next: RefCell::default(),
            chosen: OnceCell::new(),
        });
        words.connect_clicks();
        words.widget.connect_unmap(glib::clone!(
            #[weak]
            words,
            move |_| words.hide()
        ));
        words.widget.connect_map(glib::clone!(
            #[weak]
            words,
            move |_| words.go_on()
        ));
        words
    }

    /// Have `chosen` called with the time of a line that the user wants to hear.
    pub(in crate::ui::library) fn connect_chosen(&self, chosen: impl Fn(Duration) + 'static) {
        let first = self.chosen.set(Box::new(chosen)).is_ok();
        assert!(first, "only one can be told");
    }

    /// Show the lyrics that the tags of a song have, or those of the file beside it. The player has
    /// this number for the song. There are no `tags` if the user hides lyrics everywhere.
    pub(super) fn show(
        self: &Rc<Self>,
        number: u64,
        file: Option<PathBuf>,
        tags: Option<Vec<Cow<'_, str>>>,
    ) {
        let number = file.as_ref().map(|_| number);
        let tags = tags.map(|tags| tags.into_iter().map(Cow::into_owned).collect());
        let other = {
            let mut asked = self.asked.borrow_mut();
            let other = asked.number != number || asked.tags.is_some() != tags.is_some();
            if !other && asked.tags == tags {
                return;
            }
            if other {
                asked.beside = None;
            }
            asked.number = number;
            asked.tags = tags;
            other && asked.tags.is_some()
        };
        self.update();
        if other && let Some(song) = file {
            let reading = gio::spawn_blocking(move || {
                let path = lyrics::beside(&song)?;
                let text = lyrics::read(&path).ok()?;
                Some((path, text))
            });
            let words = Rc::downgrade(self);
            glib::spawn_future_local(async move {
                let Ok(Some((path, text))) = reading.await else {
                    return;
                };
                let words = words
                    .upgrade()
                    .filter(|words| words.asked.borrow().number == number);
                if let Some(words) = words {
                    let name = path.file_name().unwrap_or_default().display().to_string();
                    words.asked.borrow_mut().beside = Some((name, text));
                    words.update();
                }
            });
        }
    }

    /// Lyrics with times go before those without. Of both, those in the tags do.
    fn choose(&self) -> (Lyrics, Option<String>) {
        let asked = self.asked.borrow();
        let Some(tags) = &asked.tags else {
            return Default::default();
        };
        let timed = tags.iter().map(|text| Lyrics::new(text));
        if let Some(lyrics) = timed.into_iter().find(Lyrics::is_timed) {
            return (lyrics, None);
        }
        let empty = tags.iter().all(|text| text.trim().is_empty());
        let beside = asked.beside.as_ref();
        let beside = beside.map(|(name, text)| (Lyrics::new(text), Some(name.clone())));
        beside
            .filter(|(lyrics, _)| lyrics.is_timed() || empty)
            .unwrap_or_else(|| (Lyrics::new(&tags.join("\n\n")), None))
    }

    fn update(self: &Rc<Self>) {
        let (mut lyrics, source) = self.choose();
        self.more.set_visible(lyrics.shorten());
        self.source.set_visible(source.is_some());
        if let Some(name) = source {
            // Translators: {file} is the name of the file beside the song that has the lyrics.
            let source = tr!("From {file}", file = name);
            self.source.set_text(&source);
        }
        if *self.lyrics.borrow() == lyrics {
            return;
        }
        self.leave_line();
        // GTK takes a text up to the first NUL.
        self.label.set_text(&lyrics.text().replace('\0', "\n"));
        self.label.set_attributes(None);
        self.label
            .set_cursor_from_name(Some(if lyrics.is_timed() { "pointer" } else { "text" }));
        let has_words = !lyrics.text().trim().is_empty();
        self.lyrics.replace(lyrics);
        // This goes on with the song if it shows the panel's part for lyrics again.
        self.widget.set_visible(has_words);
        if self.widget.is_mapped() {
            self.go_on();
        }
    }

    /// Show the line that is heard by now, also in the view if the one before was there.
    fn go_on(self: &Rc<Self>) {
        let followed = self.followed.get();
        let place = self.place.get();
        self.follow(place.map(|(place, since)| after(place, since)));
        if followed && self.lyrics.borrow().is_timed() && place.is_some() {
            self.followed.set(false);
            self.reveal_later();
        }
    }

    /// Do nothing until this is shown again.
    fn hide(&self) {
        if let Some(next) = self.next.take() {
            next.remove();
        }
        let line = self.current.borrow().clone();
        let line = line.or_else(|| self.lyrics.borrow().first());
        if let Some(line) = line.filter(|_| self.place.get().is_some()) {
            self.followed.set(self.is_within(&line));
        }
    }

    /// No line is heard for now.
    fn leave_line(&self) {
        if let Some(line) = self.current.take()
            && self.widget.is_mapped()
        {
            self.followed.set(self.is_within(&line));
        }
    }

    /// Show the line that is heard at this place, or none if the song has stopped.
    pub(in crate::ui::library) fn follow(self: &Rc<Self>, place: Option<Place>) {
        self.place.set(place.map(|place| (place, Instant::now())));
        if let Some(next) = self.next.take() {
            next.remove();
        }
        let lyrics = self.lyrics.borrow();
        if !lyrics.is_timed() || !self.widget.is_mapped() {
            return;
        }
        if let Some(place) = place {
            let current = lyrics.at(place.position);
            if *self.current.borrow() != current || self.label.attributes().is_none() {
                // Before the first line, that one is what to look at.
                let before = self
                    .current
                    .replace(current.clone())
                    .or_else(|| lyrics.first());
                if before.is_some_and(|line| self.is_within(&line)) {
                    self.reveal_later();
                }
                let faded = faded(current.unwrap_or(0..0), lyrics.text().len());
                self.label.set_attributes(Some(&faded));
            }
        } else {
            self.leave_line();
            self.label.set_attributes(None);
        }
        if let Some(place) = place.filter(|place| place.moves)
            && let Some(next) = lyrics.next(place.position)
        {
            let words = Rc::downgrade(self);
            // The clock of the main loop has whole milliseconds.
            let left = next.saturating_sub(place.position) + Duration::from_millis(1);
            let next = glib::timeout_add_local_once(left, move || {
                if let Some(words) = words.upgrade() {
                    words.next.take();
                    if let Some((place, since)) = words.place.get() {
                        words.follow(Some(after(place, since)));
                    }
                }
            });
            self.next.replace(Some(next));
        }
    }

    /// Where a line is in the view that scrolls: its upper end, its height, and that of the view.
    fn find(&self, line: &Range<usize>) -> Option<(gtk::ScrolledWindow, [f32; 3])> {
        let scrolled = self.label.ancestor(gtk::ScrolledWindow::static_type());
        let scrolled = scrolled.and_downcast::<gtk::ScrolledWindow>()?;
        let (layout, (_, offset)) = (self.label.layout(), self.label.layout_offsets());
        let [start, end] = [line.start, line.end].map(|byte| {
            let place = layout.index_to_pos(i32::try_from(byte).unwrap_or(i32::MAX));
            [place.y(), place.y() + place.height()].map(|y| y / pango::SCALE + offset)
        });
        #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
        let [top, bottom, view] = [start[0], end[1], scrolled.height()].map(|y| y as f32);
        let point = graphene::Point::new(0.0, top);
        let top = self.label.compute_point(&scrolled, &point)?.y();
        #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
        let height = bottom - start[0] as f32;
        Some((scrolled, [top, height, view]))
    }

    /// Whether a line is in the view, or was when it was last shown.
    fn is_within(&self, line: &Range<usize>) -> bool {
        self.find(line)
            .is_some_and(|(_, [top, height, view])| top + height > 0.0 && top < view)
    }

    /// Scroll as far as it takes to read the line that is heard and those around it, once the label has
    /// its place. Before the first line, that one is in place of it.
    fn reveal_later(self: &Rc<Self>) {
        let words = Rc::downgrade(self);
        glib::idle_add_local_full(glib::Priority::LOW, move || {
            if let Some(words) = words.upgrade()
                // A text that is selected would move away under the pointer.
                && words.label.selection_bounds().is_none()
                && let Some(line) = words
                    .current
                    .borrow()
                    .clone()
                    .or_else(|| words.lyrics.borrow().first())
                && let Some((scrolled, [top, height, view])) = words.find(&line)
            {
                let adjustment = scrolled.vadjustment();
                let middle = top + height / 2.0;
                let [from, to] = HEIGHTS.map(|part| part * view);
                let by = middle - middle.clamp(from, to);
                adjustment.set_value(adjustment.value() + f64::from(by));
            }
            glib::ControlFlow::Break
        });
    }

    /// Go to the line with this byte.
    fn choose_line(&self, byte: usize) {
        let start = self.lyrics.borrow().start(byte);
        if let Some(start) = start.filter(|_| self.place.get().is_some())
            && let Some(chosen) = self.chosen.get()
        {
            chosen(start);
        }
    }

    /// The label takes the clicks for itself to select text, so this only looks at them.
    fn connect_clicks(self: &Rc<Self>) {
        let events = gtk::EventControllerLegacy::new();
        events.set_propagation_phase(gtk::PropagationPhase::Capture);
        let pressed = Cell::new(None);
        let words = Rc::downgrade(self);
        events.connect_event(move |_, event| {
            let kind = event.event_type();
            let button = event.downcast_ref::<gdk::ButtonEvent>();
            if button.is_some_and(|event| event.button() == gdk::BUTTON_PRIMARY)
                && let Some(words) = words.upgrade()
            {
                let place = event.position();
                if kind == gdk::EventType::ButtonPress {
                    pressed.set(place);
                } else if let (Some(from), Some(to)) = (pressed.take(), place)
                    && (from.0 - to.0).hypot(from.1 - to.1) < STILL
                    && words.label.selection_bounds().is_none()
                    && let Some(byte) = words.byte_at(to)
                {
                    words.choose_line(byte);
                }
            }
            glib::Propagation::Proceed
        });
        self.label.add_controller(events);
    }

    /// The byte of the text at a place in the window.
    fn byte_at(&self, (x, y): (f64, f64)) -> Option<usize> {
        let native = self.label.native()?;
        let (left, top) = native.surface_transform();
        #[expect(clippy::cast_possible_truncation, reason = "it is on the screen")]
        let point = graphene::Point::new((x - left) as f32, (y - top) as f32);
        let point = native.compute_point(&self.label, &point)?;
        let (left, top) = self.label.layout_offsets();
        #[expect(clippy::cast_possible_truncation, reason = "it is on the screen")]
        let [x, y] = [point.x() as i32 - left, point.y() as i32 - top].map(|at| at * pango::SCALE);
        let (_, byte, _) = self.label.layout().xy_to_index(x, y);
        usize::try_from(byte).ok()
    }
}

/// Where the player is by now.
fn after(place: Place, since: Instant) -> Place {
    let passed = if place.moves {
        since.elapsed()
    } else {
        Duration::ZERO
    };
    Place {
        position: place.position + passed,
        ..place
    }
}

/// Everything in a text of this length but one line in a lighter color.
fn faded(line: Range<usize>, length: usize) -> pango::AttrList {
    let attributes = pango::AttrList::new();
    for part in [0..line.start, line.end..length] {
        let mut lighter = pango::AttrInt::new_foreground_alpha(FADED);
        let [start, end] =
            [part.start, part.end].map(|byte| u32::try_from(byte).unwrap_or(u32::MAX));
        lighter.set_start_index(start);
        lighter.set_end_index(end);
        attributes.insert(lighter);
    }
    attributes
}

#[cfg(test)]
impl Words {
    /// The text that is shown, if there is any.
    pub(in crate::ui::library) fn text(&self) -> Option<String> {
        let shown = self.widget.is_visible();
        shown.then(|| self.label.text().into())
    }

    /// The line that stands out.
    pub(in crate::ui::library) fn current(&self) -> Option<String> {
        let line = self.current.borrow().clone()?;
        Some(self.label.text()[line].to_owned())
    }

    /// Whether the user sees this text of them.
    pub(in crate::ui::library) fn sees(&self, text: &str) -> bool {
        let start = self.label.text().find(text).unwrap();
        self.widget.is_mapped() && self.is_within(&(start..start + text.len()))
    }

    /// Choose the line with this text, as a click on it does.
    pub(in crate::ui::library) fn click(&self, text: &str) {
        self.choose_line(self.label.text().find(text).unwrap());
    }

    /// Whether it says that there is more.
    pub(in crate::ui::library) fn has_more(&self) -> bool {
        self.more.is_visible()
    }

    /// Which file they are from, if it is not the song.
    pub(in crate::ui::library) fn source(&self) -> Option<String> {
        let shown = self.source.is_visible();
        shown.then(|| self.source.text().into())
    }
}
