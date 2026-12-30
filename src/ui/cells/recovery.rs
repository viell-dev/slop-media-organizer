//! Review just the files that could not be saved because they changed or became unavailable.
//! The editor owns both sets of values. Only the choice of which edits to drop lives here.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    rc::Rc,
};

use gtk::{accessible::Property, gio, glib, pango, prelude::*};
use media_organizer::{
    folder::{Blocked, Column, Records, Unavailable, printable_string},
    grid::{CellId, Grid, NO_VALUE, RecordId},
    library::Info,
    tags::{Field, SEPARATOR},
    tr, tr_count, tr_in,
};

use super::{Cells, Icon, dialog, song};

struct Review {
    window: glib::WeakRef<gtk::Window>,
    cells: Cells,
    files: Vec<File>,
    list: gtk::ListBox,
    page: gtk::ScrolledWindow,
    apply: gtk::Button,
    drop_edits: RefCell<HashSet<CellId>>,
}

struct File {
    record: RecordId,
    status: gtk::Label,
    row: gtk::Box,
}

fn label(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .build()
}

fn heading(text: &str, class: &str) -> gtk::Label {
    let title = label(text);
    title.add_css_class(class);
    title
}

fn status(blocked: &Blocked) -> (&'static str, &'static str) {
    match blocked.unavailable {
        None => (
            tr_in!("file", "Changed"),
            tr!("The file was read again. Your edits are still pending."),
        ),
        Some(Unavailable::Missing) => (
            tr_in!("file", "Missing"),
            tr!("Reconnect the drive or restore the file, then try again."),
        ),
        Some(Unavailable::Unreadable) => (
            tr!("Cannot read"),
            tr!("The file could not be read. Check the file and your access to it."),
        ),
        Some(Unavailable::Replaced) => (
            tr!("Different recording"),
            tr!(
                "Another recording has taken this file’s place. Restore the original to use your \
                 edits."
            ),
        ),
    }
}

/// One row per file, even if several songs in it have edits.
fn files(grid: &Grid, list: &gtk::ListBox) -> Vec<File> {
    let Some(records) = grid.source::<Records>() else {
        return Vec::new();
    };
    let mut files = BTreeMap::new();
    for (cell, _) in grid.changes() {
        let record = cell.record;
        let Some(block) = records.blocked(record) else {
            continue;
        };
        files.entry(records.place(record)).or_insert_with(|| {
            let path = records.path(record);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let title = label(&name);
            title.set_wrap(false);
            title.set_ellipsize(pango::EllipsizeMode::Middle);
            title.set_max_width_chars(28);
            let status = label(status(block).0);
            status.add_css_class("dim-label");
            let row = gtk::Box::new(gtk::Orientation::Vertical, 3);
            row.set_tooltip_text(Some(&path.to_string_lossy()));
            row.set_margin_start(8);
            row.set_margin_end(8);
            row.set_margin_top(6);
            row.set_margin_bottom(6);
            row.append(&title);
            row.append(&status);
            File {
                record,
                status,
                row,
            }
        });
    }
    files
        .into_values()
        .inspect(|file| list.append(&file.row))
        .collect()
}

pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window, saved: usize) {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Browse)
        .build();
    let files = files(&cells.grid(), &list);
    if files.is_empty() {
        return;
    }
    let (window, content) = dialog::titled(parent, Icon::EditTags, tr!("Review Edits"), 810);
    dialog::set_height(&window, 500);
    let saved = tr_count!("{files} file saved", "{files} files saved", files = saved);
    let listed = tr_count!(
        "{files} file to review",
        "{files} files to review",
        files = files.len()
    );
    content.append(&label(&format!("{saved} · {listed}")));
    let body = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    body.set_vexpand(true);
    body.append(
        &dialog::scrolled(&list)
            .width_request(220)
            .has_frame(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build(),
    );
    let page = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build();
    body.append(&page);
    content.append(&body);
    content.append(&label(tr!(
        "You can undo your choices in the editor. Only Save writes to files."
    )));
    let apply = gtk::Button::with_label(tr!("Apply"));
    dialog::buttons(&window, &content, &apply);
    let review = Rc::new(Review {
        window: window.downgrade(),
        cells: cells.clone(),
        files,
        list,
        page,
        apply,
        drop_edits: RefCell::default(),
    });
    review.list.connect_row_selected(glib::clone!(
        #[weak]
        review,
        move |_, row| {
            if let Some(index) = row.and_then(|row| usize::try_from(row.index()).ok()) {
                review.show(index);
            }
        }
    ));
    review.apply.connect_clicked(glib::clone!(
        #[weak]
        review,
        #[weak]
        window,
        move |_| {
            let selected = review.drop_edits.take();
            if !selected.is_empty() {
                review.cells.run_bulk(|grid| grid.discard_edits(selected));
            }
            window.close();
        }
    ));
    review.list.select_row(review.list.row_at_index(0).as_ref());
    window.connect_close_request(move |_| {
        let _ = &review;
        glib::Propagation::Proceed
    });
    window.present();
}

impl Review {
    fn show(self: &Rc<Self>, index: usize) {
        let grid = self.cells.grid();
        let Some(records) = grid.source::<Records>() else {
            return;
        };
        let file = &self.files[index];
        let record = file.record;
        let Some(block) = records.blocked(record) else {
            return;
        };
        let page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        dialog::clear_of_bars(&page);
        let path = records.path(record);
        page.append(&heading(
            &path.file_name().unwrap_or_default().to_string_lossy(),
            "dialog-title",
        ));
        let (state, reason) = status(block);
        file.status.set_text(state);
        page.append(&label(reason));
        if block.unavailable.is_some() {
            let retry = gtk::Button::with_label(tr!("Try Again"));
            retry.set_halign(gtk::Align::Start);
            retry.connect_clicked(glib::clone!(
                #[weak(rename_to = review)]
                self,
                move |_| review.retry(index)
            ));
            page.append(&retry);
        }
        let mut edits: Vec<_> = grid
            .changes()
            .filter(|(cell, _)| records.place(cell.record) == records.place(record))
            .collect();
        edits.sort_by_key(|(cell, _)| (cell.record, cell.field));
        let mut special = false;
        for &(cell, text) in &edits {
            let mut title = grid.title(cell.field).into_owned();
            if records.is_song(cell.record) {
                title = format!("{} · {title}", song(&grid, cell));
            }
            page.append(&heading(&title, "card-title"));
            let mine = if text.is_empty() || text == NO_VALUE {
                // Translators: The edit removes the value.
                tr!("(clear)").to_owned()
            } else {
                grid.value(cell).into_owned()
            };
            match comparison(&grid, records, block, cell, text) {
                Comparison::Conflict(other) => self.choice(&page, cell, &title, &mine, &other),
                choice => {
                    special |= matches!(choice, Comparison::InEditor);
                    page.append(&label(&mine));
                }
            }
        }
        if special {
            page.append(&label(tr!(
                "Use the editor for splits, pictures, subtracks and values kept only in the \
                 library."
            )));
        }
        if block.unavailable.is_some() {
            self.discard(&page, edits.into_iter().map(|(cell, _)| cell).collect());
        }
        self.page.set_child(Some(&page));
        self.page.vadjustment().set_value(0.0);
    }

    fn choice(self: &Rc<Self>, page: &gtk::Box, cell: CellId, tag: &str, mine: &str, other: &str) {
        let names = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        let option = |title: &str, value: &str| {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
            let name = gtk::Label::builder().label(title).xalign(0.0).build();
            names.add_widget(&name);
            row.append(&name);
            row.append(&label(value));
            let button = gtk::CheckButton::builder()
                .accessible_role(gtk::AccessibleRole::Radio)
                .child(&row)
                .build();
            button.update_property(&[Property::Label(&format!("{tag}, {title}, {value}"))]);
            page.append(&button);
            button
        };
        let keep = option(tr!("Your edit"), mine);
        // Translators: The value that is in the file now.
        let take = option(tr!("In file"), other);
        take.set_group(Some(&keep));
        let selected = self.drop_edits.borrow().contains(&cell);
        if selected {
            take.set_active(true);
        } else {
            keep.set_active(true);
        }
        self.choose(&take, vec![cell]);
    }

    fn discard(self: &Rc<Self>, page: &gtk::Box, cells: Vec<CellId>) {
        let discard = gtk::CheckButton::with_label(tr!("Discard edits for this file"));
        discard.set_active(
            cells
                .iter()
                .all(|cell| self.drop_edits.borrow().contains(cell)),
        );
        self.choose(&discard, cells);
        page.append(&discard);
    }

    fn choose(self: &Rc<Self>, button: &gtk::CheckButton, cells: Vec<CellId>) {
        let review = Rc::downgrade(self);
        button.connect_toggled(move |button| {
            let Some(review) = review.upgrade() else {
                return;
            };
            let mut drop_edits = review.drop_edits.borrow_mut();
            for cell in &cells {
                if button.is_active() {
                    drop_edits.insert(*cell);
                } else {
                    drop_edits.remove(cell);
                }
            }
        });
    }

    fn retry(self: &Rc<Self>, index: usize) {
        let record = self.files[index].record;
        let grid = self.cells.grid();
        let Some(records) = grid.source::<Records>() else {
            return;
        };
        let Some(before) = records.metadata(record) else {
            return;
        };
        let before = Info::from(before);
        let path = records.path(record);
        let custom = records.columns().custom().clone();
        let place = records.place(record);
        self.drop_edits
            .borrow_mut()
            .retain(|cell| records.place(cell.record) != place);
        self.files[index].status.set_text(tr!("Reading…"));
        self.list.set_sensitive(false);
        self.page.set_sensitive(false);
        self.apply.set_sensitive(false);
        let review = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || before.reread_for_edits(&path, &custom)).await;
            let Some(review) = review.upgrade() else {
                return;
            };
            if !review
                .window
                .upgrade()
                .is_some_and(|window| window.is_visible())
            {
                return;
            }
            let result = result.unwrap_or(Err(Unavailable::Unreadable));
            review
                .cells
                .update_source(|records: &mut Records| records.retried(record, result));
            review.show(index);
            review.list.set_sensitive(true);
            review.page.set_sensitive(true);
            review.apply.set_sensitive(true);
        });
    }
}

enum Comparison {
    InEditor,
    Pending,
    Conflict(String),
}

/// No choice is needed for tags that changed on only one side, or to the same values.
fn comparison(
    grid: &Grid,
    records: &Records,
    block: &Blocked,
    cell: CellId,
    text: &str,
) -> Comparison {
    let (Column::Tag(tag), Some(data)) = (
        records.columns().get(cell.field),
        records.metadata(cell.record),
    ) else {
        return Comparison::InEditor;
    };
    let disk = data.fields.get(&tag).map_or(&[][..], Vec::as_slice);
    if records.is_song(cell.record)
        || tag == Field::Pictures
        || grid.split(cell).is_some()
        || tag
            .split()
            .is_some_and(|field| data.fields.contains_key(&field))
        || !data.in_file().has_place(tag)
        || records
            .kept(cell.record)
            .is_some_and(|kept| kept.values(tag, disk).is_some())
    {
        return Comparison::InEditor;
    }
    if block.unavailable.is_some()
        || !block.changed.contains(&tag)
        || records.values(cell.record, tag, text) == disk
    {
        return Comparison::Pending;
    }
    let value = if disk.is_empty() {
        // Translators: There is no value.
        tr!("(empty)").to_owned()
    } else {
        printable_string(&disk.join(SEPARATOR))
    };
    Comparison::Conflict(value)
}
