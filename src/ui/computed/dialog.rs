//! The window that makes or changes a computed column, with what it shows for some files.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{
    folder::{Computed, ComputedId},
    library::Entry,
    rename::Level,
    tr,
};

use super::{ComputedColumns, Sample};
use crate::ui::{
    dialog,
    icons::Icon,
    library::printable,
    rename::{parts::Parts, picker::Offer},
    settings::{heading, note},
};

struct Window {
    columns: Rc<ComputedColumns>,
    /// The column that is changed, unless this is a new one.
    id: Option<ComputedId>,
    sample: Sample,
    name: gtk::Entry,
    level: RefCell<Level>,
    /// The files, each as the text of its cells.
    rows: gio::ListStore,
    preview: gtk::ColumnViewColumn,
    /// Why the column cannot be saved.
    message: gtk::Label,
    save: gtk::Button,
}

/// Change a column in a window over `parent`, or make one without a `column`. `done` gets its ID
/// once it is kept.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    columns: &Rc<ComputedColumns>,
    column: Option<Computed>,
    sample: Sample,
    done: impl Fn(ComputedId) + 'static,
) {
    let title = if column.is_some() {
        tr!("Edit Column")
    } else {
        tr!("New Column")
    };
    let (window, content) = dialog::titled(parent, Icon::Columns, title, 700);
    let (id, name, parts) = column.map_or_else(
        || (None, String::new(), Level::new()),
        |column| {
            let name = column.display_name().to_owned();
            (Some(column.id), name, column.parts)
        },
    );
    // Translators: The heading above the parts of a column that the user makes.
    let shows = heading(tr!("What it shows"));
    let offer = Offer {
        custom: sample.custom.clone(),
        names: false,
    };
    let editor = Parts::new(offer, &shows);
    let (list, rows, preview) = preview();
    let this = Rc::new(Window {
        columns: Rc::clone(columns),
        id,
        sample,
        name: gtk::Entry::builder()
            .text(&name)
            .hexpand(true)
            .activates_default(true)
            .build(),
        level: RefCell::new(parts.clone()),
        rows,
        preview,
        message: gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["error"])
            .visible(false)
            .build(),
        save: gtk::Button::with_label(tr!("Save")),
    });

    content.append(&named(&this.name));
    content.append(&shows);
    content.append(&editor.widget);
    content.append(&heading(tr!("Preview")));
    content.append(&note(tr!(
        "What the column shows for files in the list. The files do not change."
    )));
    let list = gtk::ScrolledWindow::builder()
        .child(&list)
        .has_frame(true)
        .min_content_height(170)
        .vexpand(true)
        .build();
    content.append(&list);
    content.append(&this.message);
    dialog::buttons(&window, &content, &this.save);

    editor.show(parts, tr!("(empty) Add a tag or a text."));
    this.fill();
    this.check();
    editor.connect_changed(glib::clone!(
        #[weak]
        this,
        move |parts| {
            this.level.borrow_mut().clone_from(parts);
            this.fill();
            this.check();
        }
    ));
    this.name.connect_changed(glib::clone!(
        #[weak]
        this,
        move |_| this.check()
    ));
    this.save.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        this,
        move |_| {
            let name = this.name.text();
            let parts = this.level.borrow().clone();
            match this.columns.keep(this.id, name.trim(), parts) {
                Ok(id) => {
                    window.close();
                    done(id);
                }
                Err(error) => this.say(&tr!("Could not save the column ({error})", error)),
            }
        }
    ));
    window.present();
    this.name.grab_focus();
    // The window holds what it edits.
    let held = Cell::new(Some((this, editor)));
    window.connect_destroy(move |_| drop(held.take()));
}

/// The entry for the name, with its label.
fn named(entry: &gtk::Entry) -> gtk::Box {
    let label = gtk::Label::builder()
        .label(tr!("_Name"))
        .use_underline(true)
        .mnemonic_widget(entry)
        .build();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.append(&label);
    row.append(entry);
    row
}

/// The table of files, its rows, and the column with the texts of the computed one.
fn preview() -> (gtk::ColumnView, gio::ListStore, gtk::ColumnViewColumn) {
    let rows = gio::ListStore::new::<glib::BoxedAnyObject>();
    let list = gtk::ColumnView::builder()
        .model(&gtk::NoSelection::new(Some(rows.clone())))
        .show_column_separators(true)
        .build();
    list.update_property(&[Property::Label(tr!("Preview"))]);
    let columns = [(tr!("File name"), 0), ("", 1)].map(|(title, cell)| {
        let factory = gtk::SignalListItemFactory::new();
        factory.connect_setup(|_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
                let label = gtk::Label::builder().xalign(0.0).build();
                dialog::shorten(&label);
                item.set_child(Some(&label));
            }
        });
        factory.connect_bind(move |_, item| {
            if let Some(item) = item.downcast_ref::<gtk::ListItem>()
                && let Some(label) = item.child().and_downcast::<gtk::Label>()
                && let Some(row) = item.item().and_downcast::<glib::BoxedAnyObject>()
            {
                label.set_text(&row.borrow::<[String; 2]>()[cell]);
            }
        });
        let column = gtk::ColumnViewColumn::new(Some(title), Some(factory));
        column.set_expand(true);
        column.set_resizable(true);
        list.append_column(&column);
        column
    });
    let [_, shown] = columns;
    (list, rows, shown)
}

/// What a file is called, or a song within one.
fn name(entry: &Entry) -> String {
    let name = entry.path.file_name().unwrap_or_default();
    let name = printable(&name.to_string_lossy());
    match entry.number() {
        // Translators: {name} is the name of a file with several songs in it.
        Some(number) => tr!("{name}, subtrack {number}", name, number),
        None => name,
    }
}

impl Window {
    /// Show what the parts make of the values of the files.
    fn fill(&self) {
        let column = Computed {
            id: ComputedId(0),
            name: String::new(),
            parts: self.level.borrow().clone(),
        };
        let files = self.sample.files.iter();
        let rows: Vec<_> = files
            .map(|entry| {
                let text = column.text(entry, &self.sample.custom);
                glib::BoxedAnyObject::new([name(entry), printable(&text)])
            })
            .collect();
        self.rows.splice(0, self.rows.n_items(), &rows);
    }

    /// Whether the column can be saved, and why not if that is not clear.
    fn check(&self) {
        let name = self.name.text();
        let name = name.trim();
        let title = if name.is_empty() {
            // Translators: The heading of a column that has no name yet.
            tr!("New column")
        } else {
            name
        };
        self.preview.set_title(Some(title));
        let taken = self.columns.is_taken(name, self.id);
        let ready = !name.is_empty() && !taken && !self.level.borrow().is_empty();
        self.save.set_sensitive(ready);
        self.say(if taken {
            tr!("There is another computed column with this name.")
        } else {
            ""
        });
        if taken {
            self.name.add_css_class("error");
        } else {
            self.name.remove_css_class("error");
        }
    }

    /// Say why the column cannot be saved, or nothing.
    fn say(&self, message: &str) {
        self.message.set_visible(!message.is_empty());
        self.message.set_text(message);
    }
}
