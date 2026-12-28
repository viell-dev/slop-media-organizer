//! A recording from left to right, with the songs in it and borders between them that can be moved.

use std::time::Duration;

use gtk::{glib, prelude::*, subclass::prelude::*};

/// What the user does with the strip.
pub(super) enum Touch {
    /// They have pressed this place, once or twice in a row, and the song there if there is one. A
    /// border is at its start.
    Pressed {
        song: Option<usize>,
        at: Duration,
        twice: bool,
    },
    /// They hold the border at the start of a song here.
    Moved { song: usize, at: Duration },
    /// They have let go of it.
    Dropped { song: usize, at: Duration },
}

/// A song in the strip.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Shown {
    pub start: Duration,
    pub title: String,
}

mod imp {
    use std::{
        cell::{Cell, OnceCell, RefCell},
        time::Duration,
    };

    use gtk::{gdk, glib, graphene, pango, prelude::*, subclass::prelude::*};

    use super::{Shown, Touch};

    /// How high it is, and how far the text is from the edges.
    const HEIGHT: i32 = 56;
    const MARGIN: f32 = 7.0;
    /// How far from a border the pointer can take it.
    const NEAR: f64 = 5.0;
    /// The width of a border, and of the line at the place that is heard.
    const BORDER: f32 = 2.0;
    /// How much of its color a song has, and the one that is selected.
    const SONG: f32 = 0.13;
    const SELECTED: f32 = 0.36;
    /// How much slower a border moves than the pointer while Shift is held.
    const FINE: f64 = 20.0;

    /// A border that is being moved.
    #[derive(Clone, Copy)]
    struct Drag {
        song: usize,
        at: Duration,
        /// Where the pointer has taken it, and where it was last.
        start: f64,
        x: f64,
    }

    #[derive(Default)]
    pub struct Strip {
        pub(super) length: Cell<Duration>,
        pub(super) songs: RefCell<Vec<Shown>>,
        pub(super) selected: Cell<Option<usize>>,
        /// The place that is heard.
        pub(super) place: Cell<Option<Duration>>,
        pub(super) touched: OnceCell<Box<dyn Fn(Touch)>>,
        drag: Cell<Option<Drag>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Strip {
        const NAME: &'static str = "MediaOrganizerStrip";
        type Type = super::Strip;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("strip");
            // The table has the same for those who cannot see it.
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }

    impl ObjectImpl for Strip {
        fn constructed(&self) {
            self.parent_constructed();
            let strip = self.obj();
            strip.set_hexpand(true);
            strip.set_overflow(gtk::Overflow::Hidden);
            self.follow_pointer();
            self.follow_drags();
        }
    }

    impl WidgetImpl for Strip {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let size = if orientation == gtk::Orientation::Vertical {
                HEIGHT
            } else {
                0
            };
            (size, size, -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let strip = self.obj();
            let songs = self.songs.borrow();
            let color = |part: f32| faded(strip.color(), part);
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let (width, height) = (strip.width() as f32, strip.height() as f32);
            let ends = songs.iter().skip(1).map(|song| self.x(song.start));
            let ends = ends.chain([width]);
            for (place, (song, end)) in songs.iter().zip(ends).enumerate() {
                let start = self.x(song.start);
                let part = if self.selected.get() == Some(place) {
                    SELECTED
                } else {
                    SONG
                };
                let area = graphene::Rect::new(start, 0.0, (end - start).max(0.0), height);
                snapshot.append_color(&color(part), &area);
                if songs.len() > 1 {
                    let border = graphene::Rect::new(start, 0.0, BORDER, height);
                    snapshot.append_color(&color(1.0), &border);
                }
                self.draw_name(snapshot, place, song, (start, end));
            }
            if let Some(place) = self.place.get() {
                let x = self.x(place).min(width - BORDER);
                let line = graphene::Rect::new(x, 0.0, BORDER, height);
                snapshot.append_color(&self.text_color(), &line);
            }
        }
    }

    impl Strip {
        #[expect(clippy::cast_possible_truncation, reason = "it is on the screen")]
        pub(super) fn x(&self, at: Duration) -> f32 {
            let length = self.length.get().as_secs_f64().max(f64::MIN_POSITIVE);
            let part = (at.as_secs_f64() / length).clamp(0.0, 1.0);
            (part * f64::from(self.obj().width())).round() as f32
        }

        fn time(&self, x: f64) -> Duration {
            let width = f64::from(self.obj().width().max(1));
            self.length.get().mul_f64((x / width).clamp(0.0, 1.0))
        }

        fn text_color(&self) -> gdk::RGBA {
            let parent = self.obj().parent();
            parent.map_or(gdk::RGBA::BLACK, |parent| parent.color())
        }

        /// Write the number of a song and its title below, as far as there is room.
        fn draw_name(
            &self,
            snapshot: &gtk::Snapshot,
            place: usize,
            song: &Shown,
            (start, end): (f32, f32),
        ) {
            let room = end - start - BORDER - 2.0 * MARGIN;
            let strip = self.obj();
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let height = strip.height() as f32;
            let number = strip.create_pango_layout(Some(&(place + 1).to_string()));
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let (width, line) = {
                let (width, line) = number.pixel_size();
                (width as f32, line as f32)
            };
            if room < width {
                return;
            }
            let title = strip.create_pango_layout(Some(&song.title));
            title.set_ellipsize(pango::EllipsizeMode::End);
            title.set_single_paragraph_mode(true);
            #[expect(clippy::cast_possible_truncation, reason = "it is on the screen")]
            title.set_width(room as i32 * pango::SCALE);
            let color = self.text_color();
            let left = start + BORDER + MARGIN;
            let top = ((height - 2.0 * line) / 2.0).round().max(0.0);
            for (layout, y) in [(number, top), (title, top + line)] {
                snapshot.save();
                snapshot.translate(&graphene::Point::new(left, y));
                snapshot.append_layout(&layout, &color);
                snapshot.restore();
            }
        }

        /// The song whose start is under the pointer. The first one starts where the file does,
        /// unless it is set otherwise in the table.
        fn border_at(&self, x: f64) -> Option<usize> {
            let songs = self.songs.borrow();
            let borders = songs.iter().enumerate().skip(1);
            let borders = borders.map(|(place, song)| {
                let far = (f64::from(self.x(song.start) + BORDER / 2.0) - x).abs();
                (place, far)
            });
            let near = borders.filter(|(_, far)| *far <= NEAR);
            near.min_by(|(_, one), (_, other)| one.total_cmp(other))
                .map(|(place, _)| place)
        }

        fn song_at(&self, at: Duration) -> Option<usize> {
            let songs = self.songs.borrow();
            songs
                .partition_point(|song| song.start <= at)
                .checked_sub(1)
        }

        fn touch(&self, touch: Touch) {
            if let Some(touched) = self.touched.get() {
                touched(touch);
            }
        }

        fn follow_pointer(&self) {
            let motion = gtk::EventControllerMotion::new();
            let strip = self.obj().downgrade();
            motion.connect_motion(move |_, x, _| {
                if let Some(strip) = strip.upgrade() {
                    let imp = strip.imp();
                    let holds = imp.drag.get().is_some() || imp.border_at(x).is_some();
                    strip.set_cursor_from_name(holds.then_some("col-resize"));
                }
            });
            self.obj().add_controller(motion);
        }

        fn follow_drags(&self) {
            let drag = gtk::GestureDrag::new();
            let strip = self.obj().downgrade();
            drag.connect_drag_begin(move |_, x, _| {
                if let Some(strip) = strip.upgrade() {
                    let imp = strip.imp();
                    let border = imp.border_at(x);
                    imp.drag.set(border.map(|song| Drag {
                        song,
                        at: imp.songs.borrow()[song].start,
                        start: x,
                        x,
                    }));
                }
            });
            let strip = self.obj().downgrade();
            drag.connect_drag_update(move |drag, by, _| {
                if let Some(strip) = strip.upgrade() {
                    let keys = drag.current_event_state();
                    let fine = keys.contains(gdk::ModifierType::SHIFT_MASK);
                    strip.imp().drag_by(by, fine);
                }
            });
            let strip = self.obj().downgrade();
            drag.connect_drag_end(move |_, _, _| {
                if let Some(strip) = strip.upgrade()
                    && let Some(Drag { song, at, .. }) = strip.imp().drag.take()
                {
                    strip.imp().touch(Touch::Dropped { song, at });
                }
            });
            self.obj().add_controller(drag);

            let click = gtk::GestureClick::new();
            let strip = self.obj().downgrade();
            click.connect_pressed(move |_, presses, x, _| {
                let Some(strip) = strip.upgrade() else { return };
                let imp = strip.imp();
                let at = imp.time(x);
                if imp.length.get().is_zero() {
                    return;
                }
                let twice = presses == 2;
                // A press on a border is to move it.
                let (song, at) = match imp.border_at(x) {
                    Some(song) => (Some(song), imp.songs.borrow()[song].start),
                    None => (imp.song_at(at), at),
                };
                imp.touch(Touch::Pressed { song, at, twice });
            });
            self.obj().add_controller(click);
        }

        fn drag_by(&self, by: f64, fine: bool) {
            let Some(drag) = self.drag.get() else { return };
            let x = drag.start + by;
            let slower = if fine { FINE } else { 1.0 };
            let by = self.length.get().as_secs_f64() * (x - drag.x)
                / (f64::from(self.obj().width().max(1)) * slower);
            let at = (drag.at.as_secs_f64() + by).max(0.0);
            let at = Duration::from_secs_f64(at).min(self.length.get());
            self.drag.set(Some(Drag { at, x, ..drag }));
            let song = drag.song;
            self.touch(Touch::Moved { song, at });
        }
    }

    fn faded(color: gdk::RGBA, part: f32) -> gdk::RGBA {
        color.with_alpha(color.alpha() * part)
    }
}

glib::wrapper! {
    pub struct Strip(ObjectSubclass<imp::Strip>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Strip {
    pub(super) fn new() -> Self {
        glib::Object::new()
    }

    /// What it shows, with whole seconds.
    #[cfg(test)]
    pub(in crate::ui::library) fn songs(&self) -> Vec<String> {
        let songs = self.imp().songs.borrow();
        let songs = songs.iter();
        songs
            .map(|song| format!("{} {}", song.start.as_secs(), song.title))
            .collect()
    }

    #[cfg(test)]
    pub(in crate::ui::library) fn selected(&self) -> Option<usize> {
        self.imp().selected.get()
    }

    /// Press the place at this part of the width, as with the pointer.
    #[cfg(test)]
    pub(in crate::ui::library) fn press(&self, part: f64, times: i32) {
        let x = f64::from(self.width()) * part;
        self.gesture::<gtk::GestureClick>()
            .emit_by_name::<()>("pressed", &[&times, &x, &1.0]);
    }

    /// Drag what is at one part of the width to another one.
    #[cfg(test)]
    pub(in crate::ui::library) fn drag(&self, from: f64, to: f64) {
        let width = f64::from(self.width());
        self.press(from, 1);
        let drag = self.gesture::<gtk::GestureDrag>();
        drag.emit_by_name::<()>("drag-begin", &[&(width * from), &1.0]);
        let by = width * (to - from);
        for name in ["drag-update", "drag-end"] {
            drag.emit_by_name::<()>(name, &[&by, &0.0]);
        }
    }

    #[cfg(test)]
    fn gesture<T: IsA<glib::Object>>(&self) -> T {
        let controllers = self.observe_controllers().snapshot().into_iter();
        let mut gestures = controllers.filter_map(|item| item.downcast::<T>().ok());
        gestures.next().expect("the strip has it")
    }

    pub(super) fn connect_touched(&self, touched: impl Fn(Touch) + 'static) {
        let set = self.imp().touched.set(Box::new(touched));
        assert!(set.is_ok(), "it is only connected once");
    }

    /// Show the songs of a recording of this length.
    pub(super) fn show(&self, songs: Vec<Shown>, length: Duration) {
        let imp = self.imp();
        if *imp.songs.borrow() != songs || imp.length.get() != length {
            imp.songs.replace(songs);
            imp.length.set(length);
            self.queue_draw();
        }
    }

    pub(super) fn select(&self, song: Option<usize>) {
        if self.imp().selected.replace(song) != song {
            self.queue_draw();
        }
    }

    /// Show the place that is heard.
    pub(super) fn show_place(&self, place: Option<Duration>) {
        let imp = self.imp();
        let before = imp.place.replace(place);
        let x = |place: Option<Duration>| place.map(|place| imp.x(place));
        if x(before) != x(place) {
            self.queue_draw();
        }
    }
}
