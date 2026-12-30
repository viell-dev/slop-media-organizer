//! The visualizer: a picture that moves with the sound.

mod bars;

use std::time::Duration;

use gtk::{accessible::Property, gdk, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    player::{Moment, Sight},
    tr,
    visualizer::{Picture, REST, STEPS, Style},
};

/// What the visualizer is to follow, where in the song that is, and whether it is paused.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui::library) struct Shown {
    pub sight: Sight,
    pub position: Duration,
    pub paused: bool,
}

/// How far the position moves at once if it has not just gone on.
const JUMP: Duration = Duration::from_millis(200);

/// How many steps a picture goes on at most for one frame, after which it is slower than the sound.
const AT_ONCE: u32 = 6;

mod imp {
    use std::{
        cell::{Cell, RefCell},
        time::Duration,
    };

    use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
    use media_organizer::{
        player::Moment,
        visualizer::{Picture, Style},
    };

    use super::{Shown, bars};

    /// The square in the middle while the song is paused, the size of its symbol, and how black it is.
    const SQUARE: f32 = 46.0;
    const SYMBOL: f32 = 18.0;
    const BLACK: f32 = 0.65;

    type Look = Box<dyn Fn() -> Shown>;

    #[derive(Default)]
    pub struct Visualizer {
        pub(super) moment: Cell<Option<Moment>>,
        pub(super) position: Cell<Duration>,
        pub(super) paused: Cell<bool>,
        pub(super) look: RefCell<Option<Look>>,
        pub(super) ticks: RefCell<Option<gtk::TickCallbackId>>,
        pub(super) style: Cell<Style>,
        /// The picture, for the styles that have one, and what it looks like now.
        pub(super) picture: RefCell<Option<Picture>>,
        pub(super) texture: RefCell<Option<gdk::MemoryTexture>>,
        /// When the picture went on last, by the clock of the frames, in microseconds.
        pub(super) last: Cell<Option<i64>>,
        /// How many steps it has still to go on while the song is paused.
        pub(super) settling: Cell<u32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Visualizer {
        const NAME: &'static str = "MediaOrganizerVisualizer";
        type Type = super::Visualizer;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Visualizer {}

    impl WidgetImpl for Visualizer {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            self.obj().fit();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            if let Some(texture) = &*self.texture.borrow() {
                #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
                let whole =
                    graphene::Rect::new(0.0, 0.0, widget.width() as f32, widget.height() as f32);
                snapshot.append_scaled_texture(texture, gsk::ScalingFilter::Linear, &whole);
            } else if self.style.get() == Style::Bars {
                bars::draw(&*widget, self.moment.get().as_ref(), snapshot);
            }
            if self.paused.get() {
                self.draw_pause(snapshot);
            }
        }
    }

    impl Visualizer {
        fn draw_pause(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let [x, y] = [widget.width(), widget.height()]
                .map(|size| ((size as f32 - SQUARE) / 2.0).round());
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
}

glib::wrapper! {
    pub struct Visualizer(ObjectSubclass<imp::Visualizer>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Visualizer {
    pub(super) fn new() -> Self {
        let visualizer: Self = glib::Object::builder()
            .property("css-name", "visualizer")
            .property("accessible-role", gtk::AccessibleRole::Img)
            .property("focusable", true)
            .property("visible", false)
            .build();
        visualizer.update_property(&[Property::Label(tr!("Visualizer"))]);
        visualizer.connect_map(Self::follow);
        visualizer.connect_unmap(|visualizer| {
            if let Some(ticks) = visualizer.imp().ticks.take() {
                ticks.remove();
            }
        });
        visualizer
    }

    /// Have `look` tell what to show.
    pub(in crate::ui::library) fn connect_look(&self, look: impl Fn() -> Shown + 'static) {
        self.imp().look.replace(Some(Box::new(look)));
    }

    pub(in crate::ui::library) fn style(&self) -> Style {
        self.imp().style.get()
    }

    /// Show the sound in this style from now on.
    pub(in crate::ui::library) fn set_style(&self, style: Style) {
        let imp = self.imp();
        if imp.style.replace(style) == style {
            return;
        }
        imp.texture.take();
        imp.picture.replace(style.picture());
        self.fit();
        self.queue_draw();
        self.follow();
    }

    /// Something has changed: follow the sound from now on, until there is nothing more to follow.
    pub(super) fn follow(&self) {
        let imp = self.imp();
        if !self.is_mapped() || imp.ticks.borrow().is_some() {
            return;
        }
        imp.last.take();
        let ticks = self.add_tick_callback(|visualizer, clock| {
            if visualizer.look(clock.frame_time()) {
                glib::ControlFlow::Continue
            } else {
                visualizer.imp().ticks.take();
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

    /// What the picture looks like, for the styles that have one.
    #[cfg(test)]
    pub(in crate::ui::library) fn pixels(&self) -> Option<Vec<u8>> {
        self.imp().picture.borrow().as_ref().map(Picture::pixels)
    }

    /// Show what there is at this time, and return whether that is going to change by itself.
    fn look(&self, time: i64) -> bool {
        let imp = self.imp();
        let shown = imp.look.borrow().as_ref().map(|look| look());
        let Some(Shown {
            sight,
            position,
            paused,
        }) = shown
        else {
            return false;
        };
        if imp.position.replace(position).abs_diff(position) > JUMP {
            imp.settling.set(REST);
        }
        let (moment, goes_on) = match sight {
            Sight::Moment(moment) => (Some(moment), !paused),
            // The levels go down meanwhile, as they do in silence.
            Sight::Soon | Sight::Nothing => {
                let fallen = imp.moment.get().map(Moment::fallen);
                let moment = fallen.filter(|moment| !moment.is_silent());
                (moment, moment.is_some() || sight == Sight::Soon)
            }
        };
        let changed = (imp.moment.replace(moment), imp.paused.replace(paused)) != (moment, paused);
        if changed {
            self.queue_draw();
        }
        let moves = if !paused {
            imp.settling.take();
            // The picture is behind the sound, and goes on for a while after its end.
            self.go_on(moment.as_ref(), time)
        } else if let Sight::Moment(moment) = sight {
            self.settle(&moment)
        } else {
            false
        };
        goes_on || moves
    }

    /// Have the picture of a paused song go on until it looks like this moment, and return whether
    /// it does not do so yet.
    fn settle(&self, moment: &Moment) -> bool {
        let imp = self.imp();
        let mut picture = imp.picture.borrow_mut();
        let Some(picture) = &mut *picture else {
            return false;
        };
        let steps = imp.settling.get().min(AT_ONCE);
        let steps = (0..steps).filter(|_| picture.go_on(Some(moment), false));
        let Ok(steps @ 1..) = u32::try_from(steps.count()) else {
            // It has settled, or it has no size.
            return false;
        };
        let left = imp.settling.get() - steps;
        imp.settling.set(left);
        // To be calm, it does not show how it gets there.
        if left == 0 || self.settings().is_gtk_enable_animations() {
            imp.texture.replace(Some(texture(picture)));
            self.queue_draw();
        }
        left > 0
    }

    /// Have the picture go on until this time, and return whether there is more to come of it.
    fn go_on(&self, moment: Option<&Moment>, time: i64) -> bool {
        const STEP: i64 = 1_000_000 / STEPS as i64;
        let imp = self.imp();
        let mut picture = imp.picture.borrow_mut();
        let Some(picture) = &mut *picture else {
            return false;
        };
        if moment.is_none() && picture.is_at_rest() {
            return false;
        }
        let last = imp.last.get().unwrap_or(time - STEP);
        // The nearest number, so that each frame of a usual screen is one step.
        let steps = (time - last + STEP / 2) / STEP;
        imp.last.set(Some(last + steps * STEP));
        let calm = !self.settings().is_gtk_enable_animations();
        let steps = (0..steps.min(AT_ONCE.into())).filter(|_| picture.go_on(moment, calm));
        if steps.count() > 0 {
            imp.texture.replace(Some(texture(picture)));
            self.queue_draw();
        }
        true
    }

    /// Have the picture fit the widget.
    fn fit(&self) {
        let imp = self.imp();
        let Some(picture) = &mut *imp.picture.borrow_mut() else {
            return;
        };
        let scale = self.scale_factor();
        let [width, height] = [self.width(), self.height()]
            .map(|size| usize::try_from(size * scale).unwrap_or_default());
        if width == 0 || height == 0 {
            return;
        }
        let before = picture.size();
        picture.resize(width, height);
        if picture.size() == before {
            return;
        }
        imp.texture.replace(Some(texture(picture)));
        if before == (0, 0) {
            // It is a new one. Nothing else moves it while the song is paused.
            imp.settling.set(REST);
            self.follow();
        }
    }
}

fn texture(picture: &Picture) -> gdk::MemoryTexture {
    let (width, height) = picture.size();
    let [columns, rows] = [width, height].map(|size| i32::try_from(size).unwrap_or(i32::MAX));
    let pixels = glib::Bytes::from_owned(picture.pixels());
    let format = gdk::MemoryFormat::R8g8b8a8;
    gdk::MemoryTexture::new(columns, rows, format, &pixels, width * 4)
}
