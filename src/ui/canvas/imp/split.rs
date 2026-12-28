//! Editing the names in a split cell and setting the text between them apart.

mod dialog;

pub(super) use self::dialog::song;

use std::cell::RefCell;

use gtk::{pango, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::splitting::{self, Rules, Splitter},
    tags::Split,
};

use super::Canvas;
use crate::ui::editor::count;

/// How opaque the text between names is.
const JOINER_ALPHA: u16 = u16::MAX / 10 * 7;

/// Has a name stay whole from now on, or says why it cannot.
type KeepWhole = Box<dyn Fn(&str) -> Result<(), String>>;

/// How cells are split.
#[derive(Default)]
pub(in crate::ui) struct Splitting {
    pub(in crate::ui) rules: RefCell<Rules>,
    /// Keeps a name that the user no longer wants to be split, which is up to the canvas's owner.
    pub(in crate::ui) keep_whole: RefCell<Option<KeepWhole>>,
}

impl Canvas {
    /// Open the dialog for the cell at the cursor.
    pub(super) fn split_cell(&self) {
        let grid = self.grid().borrow();
        let Some(cell) = grid.cursor().map(|cursor| grid.cell(cursor)) else {
            return;
        };
        if grid.can_split(cell) {
            drop(grid);
            self.reveal_cursor();
            self.report("");
            return dialog::open(self, cell);
        }
        let reason = if grid.has_splits(cell.field) {
            "This cell is read-only"
        } else {
            "Only artists, album artists and their sort orders can be split"
        };
        self.obj().error_bell();
        self.report(reason);
    }

    /// Split the selected cells by the best guess for each.
    pub(super) fn split_selected(&self) {
        let outcome = {
            let rules = self.splitting.rules.borrow();
            let splitter = Splitter::new(&rules);
            splitting::split_selected(&mut self.grid_mut(), &splitter)
        };
        let split = match outcome.split {
            0 => "No cells split".to_owned(),
            split => format!("{} split", count(split, "cell", "cells")),
        };
        let message = if outcome.several > 0 {
            let several = count(outcome.several, "cell", "cells");
            format!("{split}. {several} with separate values skipped, as these need the dialog")
        } else {
            split
        };
        self.report(message);
    }
}

/// How the text of a split looks, in which the text between the names is set apart.
pub(super) fn joiners(split: Split<'_>) -> pango::AttrList {
    let attributes = pango::AttrList::new();
    let mut start = 0;
    for (index, part) in split.parts().enumerate() {
        let end = start + u32::try_from(part.len()).expect("a text fits in a layout");
        if index % 2 == 0 && start < end {
            let italic: pango::Attribute = pango::AttrInt::new_style(pango::Style::Italic).upcast();
            let lighter = pango::AttrInt::new_foreground_alpha(JOINER_ALPHA).upcast();
            for mut attribute in [italic, lighter] {
                attribute.set_start_index(start);
                attribute.set_end_index(end);
                attributes.insert(attribute);
            }
        }
        start = end;
    }
    attributes
}

#[cfg(test)]
pub(super) mod tests;
