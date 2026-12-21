//! Controls for settings that are edited one row at a time.

use std::rc::Rc;

use gtk::prelude::*;

pub(super) fn frame(list: &impl IsA<gtk::Widget>, height: i32) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .height_request(height)
        .has_frame(true)
        .child(list)
        .build()
}

/// Keep the selection in range after adding or removing an item.
pub(super) fn select(list: &gtk::ListBox, selected: usize, len: usize) -> Option<gtk::ListBoxRow> {
    let selected = len
        .checked_sub(1)
        .and_then(|end| i32::try_from(selected.min(end)).ok());
    let row = selected.and_then(|index| list.row_at_index(index));
    list.select_row(row.as_ref());
    row
}

pub(super) fn field(
    fields: &gtk::Grid,
    row: i32,
    name: &str,
    field: &impl IsA<gtk::Widget>,
) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(name)
        .use_underline(true)
        .mnemonic_widget(field)
        .xalign(0.0)
        .build();
    fields.attach(&label, 0, row, 1, 1);
    fields.attach(field, 1, row, 1, 1);
    label
}

pub(super) fn buttons<T: 'static>(
    editor: &Rc<T>,
    item: &str,
    add: fn(&Rc<T>),
    remove: fn(&Rc<T>),
) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for (label, tooltip, run) in [
        ("Add", format!("Add a {item} to the end of the list"), add),
        ("Remove", format!("Remove the selected {item}"), remove),
    ] {
        let button = gtk::Button::builder()
            .label(label)
            .tooltip_text(tooltip)
            .build();
        let editor = Rc::downgrade(editor);
        button.connect_clicked(move |_| {
            if let Some(editor) = editor.upgrade() {
                run(&editor);
            }
        });
        row.append(&button);
    }
    row
}
