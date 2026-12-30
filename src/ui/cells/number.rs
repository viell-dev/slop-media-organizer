//! The dialog that numbers the selected cells.

use gtk::prelude::*;

use media_organizer::tr;

use super::{Apply, Cells, changed, entry};
use crate::ui::icons::Icon;

/// Open it over `parent`. `scope` says which cells they are.
pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window, scope: &str) {
    let fields = |content: &gtk::Box| fields(content, scope);
    let (dialog, _) = cells.build_dialog(parent, Icon::Number, tr!("Auto-number"), fields);
    dialog.present();
}

fn fields(content: &gtk::Box, scope: &str) -> Apply {
    let start = entry(
        content,
        &tr!(
            // Translators: {scope} is a text such as “Track number · rows 1 through 12”.
            "Start value for {scope}",
            scope
        ),
    );
    start.set_text("1");
    let width = gtk::SpinButton::with_range(0.0, 20.0, 1.0);
    let label = gtk::Label::builder()
        .label(tr!("Minimum digits"))
        .xalign(0.0)
        .build();
    label.set_mnemonic_widget(Some(&width));
    width.update_property(&[gtk::accessible::Property::Label(tr!("Minimum digits"))]);
    content.append(&label);
    content.append(&width);
    Box::new(move |grid| {
        let start = start
            .text()
            .parse()
            .map_err(|_| tr!("Enter a nonnegative integer for the start value."))?;
        Ok(changed(grid.number(
            start,
            usize::try_from(width.value_as_int()).unwrap_or_default(),
        )))
    })
}
