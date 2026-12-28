//! The visualizer: a bar for each part of the sound, which moves with it.

use gtk::{accessible::Property, glib, prelude::*, subclass::prelude::*};
use media_organizer::player::{Moment, Sight};

/// What the bars are to follow, and whether that is paused.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui::library) struct Shown {
    pub sight: Sight,
    pub paused: bool,
}

mod imp {
    use std::cell::{Cell, RefCell};

    use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
    use media_organizer::player::{Moment, PARTS};

    use super::Shown;

    /// The space around the bars.
    const AROUND: i32 = 12;
    /// The least distance from one bar to the next, and what of it is between them.
    const DISTANCE: i32 = 5;
    const BETWEEN: i32 = 2;
    /// How many steps a bar has at most, with a line at every fifth.
    const STEPS: i32 = 22;
    const LINES: usize = 5;
    /// How much of the text color a line has.
    const LINE: f32 = 0.11;
    /// How much of its color the lowest step has, and how much more each one above it.
    const LOWEST: f32 = 0.42;
    const MORE: f32 = 0.029;
    /// How high a mark is, and how many steps it is above the bar that has set it.
    const MARK: f32 = 2.0;
    const ABOVE: f32 = 1.5;
    /// The square in the middle while the song is paused, the size of its symbol, and how black it is.
    const SQUARE: f32 = 46.0;
    const SYMBOL: f32 = 18.0;
    const BLACK: f32 = 0.65;

    type Look = Box<dyn Fn() -> Shown>;

    #[derive(Default)]
    pub struct Bars {
        pub(super) moment: Cell<Option<Moment>>,
        pub(super) paused: Cell<bool>,
        pub(super) look: RefCell<Option<Look>>,
        pub(super) ticks: RefCell<Option<gtk::TickCallbackId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Bars {
        const NAME: &'static str = "MediaOrganizerBars";
        type Type = super::Bars;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Bars {}

    impl WidgetImpl for Bars {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let bars = self.obj();
            let (width, height) = (bars.width() - 2 * AROUND, bars.height() - 2 * AROUND);
            if width < DISTANCE || height < 2 * STEPS {
                return;
            }
            let count = ((width + BETWEEN) / DISTANCE).min(PARTS.try_into().unwrap_or(i32::MAX));
            // Whole pixels, so that all bars look the same.
            let left = |bar: i32| AROUND + bar * (width + BETWEEN) / count;
            let top = |step: i32| AROUND + height - step * (height + 1) / STEPS + 1;
            let text = bars
                .parent()
                .map_or(gdk::RGBA::BLACK, |parent| parent.color());
            for step in (0..STEPS).step_by(LINES) {
                let line = rect(AROUND, top(step) - 1, width, 1);
                snapshot.append_color(&text.with_alpha(text.alpha() * LINE), &line);
            }
            if let Some(moment) = self.moment.get() {
                let color = bars.color();
                for bar in 0..count {
                    let (x, end) = (left(bar), left(bar + 1) - BETWEEN);
                    let level = highest(&moment.levels, bar, count) * steps();
                    let mut share = LOWEST;
                    let mut step = 0;
                    while step < STEPS && above(step) <= level {
                        let place = rect(x, top(step + 1), end - x, top(step) - top(step + 1) - 1);
                        snapshot.append_color(
                            &color.with_alpha(color.alpha() * share.min(1.0)),
                            &place,
                        );
                        share += MORE;
                        step += 1;
                    }
                    let mark = highest(&moment.marks, bar, count) * steps();
                    if mark > 0.0 {
                        #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
                        let (bottom, height) = ((AROUND + height) as f32, height as f32);
                        let y = bottom - (mark + ABOVE).min(steps()) / steps() * height;
                        #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
                        let place =
                            graphene::Rect::new(x as f32, y.round(), (end - x) as f32, MARK);
                        snapshot.append_color(&color, &place);
                    }
                }
            }
            if self.paused.get() {
                self.draw_pause(snapshot);
            }
        }
    }

    impl Bars {
        fn draw_pause(&self, snapshot: &gtk::Snapshot) {
            let bars = self.obj();
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let [x, y] =
                [bars.width(), bars.height()].map(|size| ((size as f32 - SQUARE) / 2.0).round());
            let square = graphene::Rect::new(x, y, SQUARE, SQUARE);
            let round = gsk::RoundedRect::from_rect(square, 4.0);
            snapshot.push_rounded_clip(&round);
            snapshot.append_color(&gdk::RGBA::BLACK.with_alpha(BLACK), &square);
            snapshot.pop();
            let inside = (SQUARE - SYMBOL) / 2.0;
            let wide = SYMBOL / 3.0;
            for start in [0.0, SYMBOL - wide] {
                let part = graphene::Rect::new(x + inside + start, y + inside, wide, SYMBOL);
                snapshot.append_color(&gdk::RGBA::WHITE, &part);
            }
        }
    }

    #[expect(clippy::cast_precision_loss, reason = "there are few")]
    const fn steps() -> f32 {
        STEPS as f32
    }

    /// The level that this step begins to be lit at.
    fn above(step: i32) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "there are few")]
        let step = step as f32;
        step + 0.5
    }

    /// The highest of the levels that one of so many bars has.
    fn highest(levels: &[f32; PARTS], bar: i32, count: i32) -> f32 {
        let index = |bar: i32| {
            usize::try_from(bar).unwrap_or(0) * PARTS / usize::try_from(count).unwrap_or(1)
        };
        levels[index(bar)..index(bar + 1)]
            .iter()
            .copied()
            .fold(0.0, f32::max)
    }

    #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
    fn rect(x: i32, y: i32, width: i32, height: i32) -> graphene::Rect {
        graphene::Rect::new(x as f32, y as f32, width as f32, height as f32)
    }
}

glib::wrapper! {
    pub struct Bars(ObjectSubclass<imp::Bars>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Bars {
    pub(super) fn new() -> Self {
        let bars: Self = glib::Object::builder()
            .property("css-name", "bars")
            .property("accessible-role", gtk::AccessibleRole::Img)
            .property("focusable", true)
            .property("visible", false)
            .build();
        bars.update_property(&[Property::Label("Visualizer")]);
        bars.connect_map(Self::follow);
        bars.connect_unmap(|bars| {
            if let Some(ticks) = bars.imp().ticks.take() {
                ticks.remove();
            }
        });
        bars
    }

    /// Have `look` tell what to show.
    pub(in crate::ui::library) fn connect_look(&self, look: impl Fn() -> Shown + 'static) {
        self.imp().look.replace(Some(Box::new(look)));
    }

    /// Something has changed: follow the sound from now on, until there is nothing more to follow.
    pub(super) fn follow(&self) {
        let imp = self.imp();
        if !self.is_mapped() || imp.ticks.borrow().is_some() {
            return;
        }
        let ticks = self.add_tick_callback(|bars, _| {
            if bars.look() {
                glib::ControlFlow::Continue
            } else {
                bars.imp().ticks.take();
                glib::ControlFlow::Break
            }
        });
        imp.ticks.replace(Some(ticks));
    }

    #[cfg(test)]
    pub(in crate::ui::library) fn moment(&self) -> Option<Moment> {
        self.imp().moment.get()
    }

    #[cfg(test)]
    pub(in crate::ui::library) fn is_followed(&self) -> bool {
        self.imp().ticks.borrow().is_some()
    }

    /// Show what there is now, and return whether that is going to change by itself.
    fn look(&self) -> bool {
        let imp = self.imp();
        let Some(Shown { sight, paused }) = imp.look.borrow().as_ref().map(|look| look()) else {
            return false;
        };
        let (moment, goes_on) = match sight {
            Sight::Moment(moment) => (Some(moment), !paused),
            // The bars go down meanwhile, as they do in silence.
            Sight::Soon | Sight::Nothing => {
                let fallen = imp.moment.get().map(Moment::fallen);
                let moment = fallen.filter(|moment| !moment.is_silent());
                (moment, moment.is_some() || sight == Sight::Soon)
            }
        };
        if (imp.moment.replace(moment), imp.paused.replace(paused)) != (moment, paused) {
            self.queue_draw();
        }
        goes_on
    }
}
