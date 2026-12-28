//! Hearts and stars in place of the texts of cells.

use gtk::{gdk, graphene, prelude::*};
use media_organizer::{grid::Symbols, tags};

use super::{PADDING, rect, unit};
use crate::ui::icons::{Icon, SIZE};

/// The size of each symbol, which leaves some space to those in the other rows.
const SYMBOL: i32 = 16;
/// From the start of one star to that of the next one.
const STEP: i32 = 18;

/// The width that a column needs for its symbols.
pub(super) const fn width(symbols: Symbols) -> i32 {
    let last = match symbols {
        Symbols::Heart => 0,
        Symbols::Stars => 4 * STEP,
        Symbols::Picture => return super::DEFAULT_WIDTH,
    };
    last + SYMBOL + 2 * PADDING
}

/// Draw the symbols that stand for the text of a cell, or return `false` if there are none for it.
/// Such a text has to be shown itself.
pub(super) fn draw(
    snapshot: &gtk::Snapshot,
    symbols: Symbols,
    text: &str,
    (foreground, favorite): (&gdk::RGBA, &gdk::RGBA),
    (x, y, width, height): (i32, i32, i32, i32),
) -> bool {
    let (icons, color) = match symbols {
        Symbols::Heart if text == tags::FAVORITE => (vec![Icon::Heart(true)], favorite),
        Symbols::Stars if let Some(halves) = tags::half_stars(text) => {
            (Icon::stars(halves).to_vec(), foreground)
        }
        _ => return false,
    };
    snapshot.push_clip(&rect(x, y, width, height));
    snapshot.save();
    let top = y + (height - SYMBOL) / 2;
    snapshot.translate(&graphene::Point::new(unit(x + PADDING), unit(top)));
    let scale = unit(SYMBOL) / unit(SIZE);
    snapshot.scale(scale, scale);
    for icon in icons {
        icon.draw(snapshot.upcast_ref(), color);
        snapshot.translate(&graphene::Point::new(unit(STEP) / scale, 0.0));
    }
    snapshot.restore();
    snapshot.pop();
    true
}
