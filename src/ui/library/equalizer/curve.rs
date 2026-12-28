//! The curve of the equalizer, with the lines that its sliders are read by.

use gtk::{glib, subclass::prelude::*};

mod imp {
    use std::cell::{OnceCell, RefCell};

    use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
    use media_organizer::player::MOST;

    use super::super::decibels;

    /// How much of the text color the lines have, and the one in the middle.
    const LINES: (f32, f32) = (0.11, 0.3);
    /// How much of its color the curve has, and what is between it and the middle.
    const CURVE: (f32, f32) = (0.7, 0.09);
    /// How thick the curve is.
    const WIDTH: f32 = 2.0;

    #[derive(Default)]
    pub struct Curve {
        /// The sliders of the bands.
        pub(super) bands: RefCell<Vec<gtk::Scale>>,
        /// What stands above the numbers of the lines.
        pub(super) unit: OnceCell<gtk::Label>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Curve {
        const NAME: &'static str = "MediaOrganizerCurve";
        type Type = super::Curve;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Curve {}

    /// Where the handle of a slider is, and where the middle of it is for each value.
    struct Track {
        x: f32,
        top: f32,
        bottom: f32,
    }

    impl Track {
        fn of(scale: &gtk::Scale, curve: &super::Curve) -> Option<Self> {
            // These are all that such a scale consists of.
            let trough = scale.first_child()?;
            let handle = trough.last_child()?;
            let track = trough.compute_bounds(curve)?;
            // The handle can be larger than the space that it takes at the ends.
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let half = handle.measure(gtk::Orientation::Vertical, -1).0 as f32 / 2.0;
            Some(Self {
                x: track.x() + track.width() / 2.0,
                top: track.y() + half,
                bottom: track.y() + track.height() - half,
            })
        }

        /// How high these decibels are.
        fn y(&self, decibels: f32) -> f32 {
            let most = f32::from(MOST);
            self.top + (most - decibels) / (2.0 * most) * (self.bottom - self.top)
        }
    }

    /// A line through the points that is level at each of them.
    fn through(first: (f32, f32), points: &[(f32, f32)]) -> gsk::PathBuilder {
        let path = gsk::PathBuilder::new();
        path.move_to(first.0, first.1);
        for pair in points.windows(2) {
            let [(from, y), (to, end)] = [pair[0], pair[1]];
            let half = from.midpoint(to);
            path.cubic_to(half, y, half, end, to, end);
        }
        path
    }

    impl WidgetImpl for Curve {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let curve = self.obj();
            let bands = self.bands.borrow();
            let points = bands.iter().filter_map(|scale| {
                let track = Track::of(scale, &curve)?;
                #[expect(clippy::cast_possible_truncation, reason = "it is a small number")]
                let y = track.y(scale.value() as f32);
                Some((track.x, y))
            });
            let points: Vec<_> = points.collect();
            let track = bands.first().and_then(|scale| Track::of(scale, &curve));
            let (Some(track), Some(first)) = (track, points.first().copied()) else {
                return;
            };
            self.draw_lines(snapshot, &track);

            let line = through(first, &points);
            let area = through(first, &points);
            let last = points.last().map_or(first.0, |point| point.0);
            area.line_to(last, track.y(0.0));
            area.line_to(first.0, track.y(0.0));
            area.close();
            let color = |part| faded(curve.color(), part);
            snapshot.append_fill(&area.to_path(), gsk::FillRule::Winding, &color(CURVE.1));
            snapshot.append_stroke(&line.to_path(), &gsk::Stroke::new(WIDTH), &color(CURVE.0));
        }
    }

    impl Curve {
        /// A line for every six decibels, with its number.
        fn draw_lines(&self, snapshot: &gtk::Snapshot, track: &Track) {
            let curve = self.obj();
            let text = curve
                .parent()
                .map_or(gdk::RGBA::BLACK, |parent| parent.color());
            let Some(unit) = self.unit.get() else { return };
            let Some(numbers) = unit.compute_bounds(&*curve) else {
                return;
            };
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let width = curve.width() as f32;
            let start = numbers.x() + numbers.width();
            // Text can go from right to left.
            let (left, right) = if start < width / 2.0 {
                (start, width)
            } else {
                (0.0, numbers.x())
            };
            for gain in [MOST, MOST / 2, 0, -MOST / 2, -MOST] {
                let y = track.y(gain.into());
                let part = if gain == 0 { LINES.1 } else { LINES.0 };
                let line = graphene::Rect::new(left, (y - 0.5).round(), right - left, 1.0);
                snapshot.append_color(&faded(text, part), &line);
                let number = curve.create_pango_layout(Some(&decibels(gain)));
                #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
                let (width, height) = {
                    let (width, height) = number.pixel_size();
                    (width as f32, height as f32)
                };
                let place = graphene::Point::new(
                    (numbers.x() + (numbers.width() - width) / 2.0).round(),
                    (y - height / 2.0).round(),
                );
                snapshot.save();
                snapshot.translate(&place);
                snapshot.append_layout(&number, &text);
                snapshot.restore();
            }
        }
    }

    fn faded(color: gdk::RGBA, part: f32) -> gdk::RGBA {
        color.with_alpha(color.alpha() * part)
    }
}

glib::wrapper! {
    pub struct Curve(ObjectSubclass<imp::Curve>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Curve {
    /// The curve through the handles of these sliders, which lie above it. The numbers of the lines
    /// are in one column with `unit`.
    pub(super) fn new(bands: &[gtk::Scale], unit: &gtk::Label) -> Self {
        let curve: Self = glib::Object::builder()
            .property("css-name", "curve")
            .property("accessible-role", gtk::AccessibleRole::Presentation)
            .build();
        curve.imp().bands.replace(bands.to_vec());
        curve.imp().unit.set(unit.clone()).expect("it is new");
        curve
    }
}
