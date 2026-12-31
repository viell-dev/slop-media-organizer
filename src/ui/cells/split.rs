//! Editing the names or values in a cell and setting the text between them apart.

mod dialog;

pub(in crate::ui) use self::dialog::{song, songs};

use gtk::{pango, prelude::*};
use media_organizer::{
    folder::splitting::{self, Splitter, can_split},
    grid::CellId,
    tags::Split,
    tr, tr_count,
};

use super::Cells;

/// How opaque the text between names is.
const JOINER_ALPHA: u16 = u16::MAX / 10 * 7;

/// Open the dialog for the cell `at` over `parent`, or say why it cannot be split. The `others` get the
/// same text.
pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window, at: CellId, others: Vec<CellId>) {
    let grid = cells.grid();
    let refusal = if can_split(&grid, at) {
        None
    } else if grid.has_splits(at.field) {
        Some(tr!("This cell is read-only"))
    } else {
        Some(tr!(
            "Choose a cell of artists, or of a tag with several values such as Genre or Label"
        ))
    };
    drop(grid);
    let refusal = refusal.or_else(|| dialog::open(cells, parent, at, others).err());
    if refusal.is_some() {
        parent.error_bell();
    }
    cells.report(refusal.unwrap_or_default());
}

/// Split the selected cells by the best guess for each.
pub(in crate::ui) fn split_selected(cells: &Cells) {
    let outcome = {
        let rules = cells.split_rules();
        let splitter = Splitter::new(&rules);
        splitting::split_selected(&mut cells.grid_mut(), &splitter)
    };
    let split = match (outcome.artists, outcome.artists + outcome.others) {
        (_, 0) => tr!("No cells split").to_owned(),
        // The guess for artists is the one to look at before the save.
        (artists, cells) if artists > 0 && artists < cells => tr_count!(
            // Translators: {cells} is always more than one. {artists} is a part of these.
            "{cells} cells split, {artists} of them with artists",
            "{cells} cells split, {artists} of them with artists",
            artists,
            cells
        ),
        (_, cells) => tr_count!("{cells} cell split", "{cells} cells split", cells),
    };
    let message = if outcome.several > 0 {
        tr_count!(
            // Translators: {split} is a text such as “2 cells split”.
            "{split}. {cells} cell with separate values skipped, as these need the dialog",
            "{split}. {cells} cells with separate values skipped, as these need the dialog",
            cells = outcome.several,
            split
        )
    } else {
        split
    };
    cells.report(message);
}

/// How the text of a split looks, in which the text between the names is set apart.
pub(in crate::ui) fn joiners(split: Split<'_>) -> pango::AttrList {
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
