//! The rating of a song: five stars, which a click or the arrow keys set to whole and half ones.

use std::cell::{Cell, RefCell};

use gtk::{accessible::Property, gdk, glib, prelude::*, subclass::prelude::*};
use media_organizer::{tags, tr};

use super::icons;

/// From the start of one star to that of the next one.
const STEP: i32 = 28;
/// The width of the stars.
pub(super) const WIDTH: i32 = 4 * STEP + icons::SIZE;
/// The space before them, where a click takes the rating away.
pub(super) const BEFORE: i32 = 8;
/// How much of the first star does the same.
const EDGE: f64 = 4.0;
/// As high as the buttons beside it.
const HEIGHT: i32 = 26;

/// How visible the stars are that a click would take away.
const REMOVED: f64 = 0.3;

/// What a choice of half stars is told to.
type Rated = Box<dyn Fn(u8)>;

mod imp {
    use super::{BEFORE, Cell, HEIGHT, REMOVED, Rated, RefCell, STEP, WIDTH, glib, icons};
    use gtk::{graphene, prelude::*, subclass::prelude::*};
    use icons::Icon;

    #[derive(Default)]
    pub struct Stars {
        /// How many halves of the stars the song has.
        pub(super) halves: Cell<u8>,
        /// Whether its rating is a bit more than that.
        pub(super) above: Cell<bool>,
        /// How many it would have after a click where the pointer is.
        pub(super) pointed: Cell<Option<u8>>,
        pub(super) rated: RefCell<Option<Rated>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Stars {
        const NAME: &'static str = "MediaOrganizerStars";
        type Type = super::Stars;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("stars");
            class.set_accessible_role(gtk::AccessibleRole::Slider);
        }
    }

    impl ObjectImpl for Stars {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().connect_input();
        }
    }

    impl WidgetImpl for Stars {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let size = match orientation {
                gtk::Orientation::Horizontal => BEFORE + WIDTH,
                _ => HEIGHT,
            };
            (size, size, -1, -1)
        }

        #[expect(clippy::cast_precision_loss, reason = "sizes in pixels are small")]
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let color = widget.color();
            let now = self.halves.get();
            let shown = self.pointed.get().unwrap_or(now);
            let top = (widget.height() - icons::SIZE) / 2;
            snapshot.translate(&graphene::Point::new(BEFORE as f32, top as f32));
            for (star, before) in Icon::stars(shown).into_iter().zip(Icon::stars(now)) {
                if shown < now && star != before {
                    snapshot.push_opacity(REMOVED);
                    before.draw(snapshot.upcast_ref(), &color);
                    snapshot.pop();
                }
                star.draw(snapshot.upcast_ref(), &color);
                snapshot.translate(&graphene::Point::new(STEP as f32, 0.0));
            }
        }
    }
}

glib::wrapper! {
    /// The stars of the player and the tag wizard.
    pub struct Stars(ObjectSubclass<imp::Stars>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// A rating in words, which is empty if there is none.
pub(super) fn text(rating: &str) -> String {
    match rating {
        "" => tr!("Not rated").to_owned(),
        "1" => tr!("1 star").to_owned(),
        // Translators: {stars} can have a half, as in “0.5 stars” and “3.5 stars”.
        stars => tr!("{stars} stars", stars),
    }
}

impl Stars {
    pub(super) fn new() -> Self {
        let stars: Self = glib::Object::builder()
            .property("focusable", true)
            // Clicking it keeps keyboard focus in the list.
            .property("focus-on-click", false)
            .build();
        stars.set_cursor_from_name(Some("pointer"));
        stars.update_property(&[Property::ValueMin(0.0), Property::ValueMax(5.0)]);
        stars.show("", false);
        stars
    }

    /// Have `rated` run with the number of half stars that the user chooses. 0 is for no rating.
    pub(super) fn connect_rated(&self, rated: impl Fn(u8) + 'static) {
        self.imp().rated.replace(Some(Box::new(rated)));
    }

    /// Show this rating, which is empty if there is none.
    pub(super) fn show(&self, rating: &str, whole: bool) {
        let halves = tags::half_stars(rating);
        let shown = halves.unwrap_or(0);
        self.imp().halves.set(shown);
        self.imp()
            .above
            .set(halves.is_some() && tags::of_half_stars(shown) != rating);
        let text = text(rating);
        let (label, tip) = if whole {
            (
                tr!("Rating of the whole file"),
                // Translators: {rating} is “Not rated” or has a number, as in “3.5 stars”.
                tr!("Rating of the whole file · {rating}", rating = text),
            )
        } else {
            (tags::Field::Rating.display_name(), text.clone())
        };
        self.set_tooltip_text(Some(&tip));
        self.update_property(&[
            Property::Label(label),
            Property::ValueNow(rating.parse().unwrap_or(0.0)),
            Property::ValueText(&text),
        ]);
        self.queue_draw();
    }

    fn rate(&self, halves: u8) {
        if let Some(rated) = &*self.imp().rated.borrow() {
            rated(halves);
        }
    }

    fn point(&self, halves: Option<u8>) {
        if self.imp().pointed.replace(halves) != halves {
            self.queue_draw();
        }
    }

    fn connect_input(&self) {
        let motion = gtk::EventControllerMotion::new();
        let weak = self.downgrade();
        motion.connect_motion(move |_, x, _| {
            if let Some(stars) = weak.upgrade() {
                stars.point(Some(halves_at(x)));
            }
        });
        let weak = self.downgrade();
        motion.connect_leave(move |_| {
            if let Some(stars) = weak.upgrade() {
                stars.point(None);
            }
        });
        self.add_controller(motion);
        let click = gtk::GestureClick::new();
        let weak = self.downgrade();
        click.connect_pressed(move |_, _, x, _| {
            if let Some(stars) = weak.upgrade() {
                stars.rate(halves_at(x));
            }
        });
        self.add_controller(click);
        let keys = gtk::EventControllerKey::new();
        let weak = self.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| {
            let Some(stars) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let (halves, above) = (stars.imp().halves.get(), stars.imp().above.get());
            match after_key(key, halves, above) {
                Some(halves) => stars.rate(halves),
                None => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.add_controller(keys);
    }
}

/// How many half stars a click at this place gives.
fn halves_at(x: f64) -> u8 {
    let x = x - f64::from(BEFORE);
    if x < EDGE {
        return 0;
    }
    // Each half has the same share of the width, with that between two stars.
    let between = f64::from(STEP - icons::SIZE);
    let half = f64::from(STEP) / 2.0;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is from 1 to 10"
    )]
    let halves = ((x + between / 2.0) / half + 1.0).clamp(1.0, 10.0) as u8;
    halves
}

/// How many half stars there are after a key. `above` is for a rating between half stars, of which
/// the lower one comes first.
fn after_key(key: gdk::Key, halves: u8, above: bool) -> Option<u8> {
    Some(match key {
        gdk::Key::Left | gdk::Key::KP_Left | gdk::Key::Down | gdk::Key::KP_Down => {
            halves.saturating_sub(u8::from(!above))
        }
        gdk::Key::Right | gdk::Key::KP_Right | gdk::Key::Up | gdk::Key::KP_Up => {
            (halves + 1).min(10)
        }
        gdk::Key::Home | gdk::Key::KP_Home | gdk::Key::Delete | gdk::Key::KP_Delete => 0,
        gdk::Key::End | gdk::Key::KP_End => 10,
        _ => return None,
    })
}

#[test]
fn a_click_gives_the_half_star_it_is_on_and_none_before_the_first_one() {
    let start = f64::from(BEFORE);
    for (x, halves) in [
        (0.0, 0),
        (start + 3.0, 0),
        (start + 4.0, 1),
        (start + 8.0, 1),
        (start + 9.0, 2),
        (start + 22.0, 2),
        (start + 23.0, 3),
        (start + 121.0, 10),
        (start + 140.0, 10),
    ] {
        assert_eq!(halves_at(x), halves, "{x}");
    }
}

#[test]
fn keys_go_to_the_next_half_star() {
    use gdk::Key;
    for (key, before, above, after) in [
        (Key::Left, 7, false, Some(6)),
        (Key::Left, 7, true, Some(7)),
        (Key::Down, 0, false, Some(0)),
        (Key::Right, 7, true, Some(8)),
        (Key::Up, 10, false, Some(10)),
        (Key::Delete, 7, false, Some(0)),
        (Key::End, 7, false, Some(10)),
        (Key::space, 7, false, None),
    ] {
        assert_eq!(after_key(key, before, above), after, "{key:?}");
    }
}
