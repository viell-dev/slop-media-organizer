//! A link in the Pictures column, with the same target from a menu or the keyboard, and what edits the
//! pictures.

use gtk::{gdk, graphene, pango, prelude::*};
use media_organizer::{
    folder::pictures::Source,
    grid::{Position, Symbols},
    library::{Files, Playlist},
    tr,
};

use super::{Canvas, PADDING, label, rect, unit};
use crate::ui::{
    cells::pictures,
    icons::{Icon, SIZE},
    picture,
};

pub(super) const SPACE: i32 = SIZE + 5;

/// What to do instead of entering a text or clearing it.
pub(super) fn hint() -> &'static str {
    tr!("Press Enter to edit the pictures")
}

pub(super) fn draw(
    snapshot: &gtk::Snapshot,
    layout: &pango::Layout,
    color: &gdk::RGBA,
    text: &str,
    (x, y, width, height): (i32, i32, i32, i32),
) {
    if text.is_empty() {
        return;
    }
    snapshot.push_clip(&rect(x, y, width, height));
    snapshot.save();
    snapshot.translate(&graphene::Point::new(
        unit(x + PADDING),
        unit(y + (height - SIZE) / 2),
    ));
    Icon::Picture.draw(snapshot.upcast_ref(), color);
    snapshot.restore();
    if width > SPACE + 2 * PADDING {
        let link = pango::AttrList::new();
        link.insert(pango::AttrInt::new_underline(pango::Underline::Single));
        layout.set_attributes(Some(&link));
        label(
            snapshot,
            layout,
            color,
            text,
            (x + SPACE, y, width - SPACE, height),
        );
        layout.set_attributes(None);
    }
    snapshot.pop();
}

impl Canvas {
    /// The rest of the cell still takes part in selection.
    pub(super) fn picture_at(&self, x: i32, y: i32) -> Option<Position> {
        let row = self.hit_row(y)?;
        let (column, left, width) = self.hit_column(x)?;
        let grid = self.grid();
        if grid.symbols(grid.field(column)) != Some(Symbols::Picture) {
            return None;
        }
        let at = Position { row, column };
        let (left, width) = self.content_bounds(&grid, at, left, width);
        let text = grid.text(at);
        if text.is_empty() {
            return None;
        }
        let layout = self.text_layout();
        layout.set_text(&text);
        let (w, h) = layout.pixel_size();
        let height = self.row_height();
        let top = self.cell_bounds(at).1 + (height - h.max(SIZE)) / 2;
        let start = left + PADDING;
        let end = if width > SPACE + 2 * PADDING {
            start + SPACE + w.min(width - SPACE - 2 * PADDING)
        } else {
            start + SIZE
        };
        ((start..end).contains(&x) && (top..top + h.max(SIZE)).contains(&y)).then_some(at)
    }

    /// The menu and shortcut also work when another column of that row has focus.
    pub(super) fn picture_of(&self, at: Position) -> Option<Source> {
        let grid = self.grid();
        let column = (0..grid.columns())
            .find(|&col| grid.symbols(grid.field(col)) == Some(Symbols::Picture))?;
        if grid.text(Position { column, ..at }).is_empty() {
            return None;
        }
        let record = grid.record_at(at.row)?;
        if let Some(files) = grid.source::<Files>() {
            Some(Source::First(files.path(record)))
        } else if let Some(list) = grid.source::<Playlist>() {
            Some(Source::First(list.song(record).path()))
        } else {
            Source::of_cell(&grid, record)
        }
    }

    pub(super) fn open_picture(&self, source: Source) {
        if let Some(window) = self.window() {
            gtk::glib::spawn_future_local(picture::open(window, source));
        }
    }

    pub(super) fn has_pictures(&self, at: Position) -> bool {
        let grid = self.grid();
        grid.symbols(grid.field(at.column)) == Some(Symbols::Picture)
    }

    pub(super) fn cursor_has_pictures(&self) -> bool {
        let cursor = self.grid().cursor();
        cursor.is_some_and(|cursor| self.has_pictures(cursor))
    }

    /// Open the window for the pictures of all files with a selected cell.
    pub(super) fn edit_pictures(&self) {
        if let Some(window) = self.window() {
            pictures::open(&self.cells, &window);
        }
    }
}
