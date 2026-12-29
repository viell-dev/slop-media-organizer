//! A bar for each part of the sound, in the colors of the window.

use gtk::{gdk, graphene, prelude::*};
use media_organizer::player::{Moment, PARTS};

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

/// Draw the bars of this moment in the whole widget, in its color.
pub(super) fn draw(
    widget: &impl IsA<gtk::Widget>,
    moment: Option<&Moment>,
    snapshot: &gtk::Snapshot,
) {
    let (width, height) = (widget.width() - 2 * AROUND, widget.height() - 2 * AROUND);
    if width < DISTANCE || height < 2 * STEPS {
        return;
    }
    let count = ((width + BETWEEN) / DISTANCE).min(PARTS.try_into().unwrap_or(i32::MAX));
    // Whole pixels, so that all bars look the same.
    let left = |bar: i32| AROUND + bar * (width + BETWEEN) / count;
    let top = |step: i32| AROUND + height - step * (height + 1) / STEPS + 1;
    let text = widget
        .parent()
        .map_or(gdk::RGBA::BLACK, |parent| parent.color());
    for step in (0..STEPS).step_by(LINES) {
        let line = rect(AROUND, top(step) - 1, width, 1);
        snapshot.append_color(&text.with_alpha(text.alpha() * LINE), &line);
    }
    let Some(moment) = moment else {
        return;
    };
    let color = widget.color();
    for bar in 0..count {
        let (x, end) = (left(bar), left(bar + 1) - BETWEEN);
        let level = highest(&moment.levels, bar, count) * steps();
        let mut share = LOWEST;
        let mut step = 0;
        while step < STEPS && above(step) <= level {
            let place = rect(x, top(step + 1), end - x, top(step) - top(step + 1) - 1);
            snapshot.append_color(&color.with_alpha(color.alpha() * share.min(1.0)), &place);
            share += MORE;
            step += 1;
        }
        let mark = highest(&moment.marks, bar, count) * steps();
        if mark > 0.0 {
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let (bottom, height) = ((AROUND + height) as f32, height as f32);
            let y = bottom - (mark + ABOVE).min(steps()) / steps() * height;
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            let place = graphene::Rect::new(x as f32, y.round(), (end - x) as f32, MARK);
            snapshot.append_color(&color, &place);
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
    let index =
        |bar: i32| usize::try_from(bar).unwrap_or(0) * PARTS / usize::try_from(count).unwrap_or(1);
    levels[index(bar)..index(bar + 1)]
        .iter()
        .copied()
        .fold(0.0, f32::max)
}

#[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
fn rect(x: i32, y: i32, width: i32, height: i32) -> graphene::Rect {
    graphene::Rect::new(x as f32, y as f32, width as f32, height as f32)
}
