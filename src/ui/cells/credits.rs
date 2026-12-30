//! One list of everyone who worked on a song, for the tags of all roles.

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
};

use gtk::{accessible::Property, glib, prelude::*};
use media_organizer::{
    folder::{
        Column, Records,
        credits::{Credits, Person, Role, Row},
    },
    grid::{CellId, FieldId, RecordId},
    tags::Field,
    tr, tr_count, tr_in,
};

use super::{Cells, entry_limit, rows::Rows, split::songs};
use crate::ui::{dialog, icons::Icon};

/// Edit the people that all files and subtracks with a selected cell have.
pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window) {
    let grid = cells.grid();
    let files = grid.touched_records();
    let column = grid.cursor().map(|cursor| grid.field(cursor.column));
    drop(grid);
    match (&files[..], column) {
        (_, None) => {}
        (&[record], Some(field)) => open_for(cells, parent, CellId { record, field }, Vec::new()),
        (_, Some(field)) => show(cells, parent, &files, field, Vec::new()),
    }
}

/// Edit the people of one file. Afterwards, each of the `targets` gets what the file has in the same
/// column, as for a locked field. If the column of `cell` is a role, a new person has that at first.
pub(in crate::ui) fn open_for(
    cells: &Cells,
    parent: &gtk::Window,
    cell: CellId,
    targets: Vec<CellId>,
) {
    show(cells, parent, &[cell.record], cell.field, targets);
}

fn show(
    cells: &Cells,
    parent: &gtk::Window,
    files: &[RecordId],
    field: FieldId,
    targets: Vec<CellId>,
) {
    let Some(&record) = files.first() else {
        return;
    };
    let grid = cells.grid();
    let title = songs(&grid, CellId { record, field }, files.len());
    let credits = Credits::new(&grid, files);
    let records = grid.source::<Records>();
    let role = records.and_then(|records| match records.columns().get(field) {
        Column::Tag(tag) => Some(tag),
        _ => None,
    });
    drop(grid);
    let fits = |credits: &Credits| {
        let mut people = credits.people().iter();
        people
            .all(|person| entry_limit::fits(&person.name) && entry_limit::fits(&person.instrument))
    };
    let credits = match credits {
        Ok(credits) if fits(&credits) => credits,
        refused => {
            parent.error_bell();
            let reason = refused.err();
            cells.report(reason.unwrap_or_else(|| tr!("A name is too long to edit here")));
            return;
        }
    };
    cells.report("");
    let title = tr!(
        // Translators: {songs} is “Song title” in quotes, or a number such as “3 Files”.
        "Edit Credits of {songs}",
        songs = title
    );
    let (window, content) = dialog::titled(parent, Icon::Artist, &title, 620);
    let is_locked = targets.iter().any(|target| target.record != record);
    let list = List::new(&content, credits, files.len(), is_locked);
    list.fill(role);
    dialog::buttons(&window, &content, &list.apply);
    let generation = cells.generation();
    list.apply.connect_clicked(glib::clone!(
        #[weak]
        list,
        #[weak]
        window,
        #[weak]
        cells,
        move |_| {
            if generation == cells.generation() {
                let rows = list.people();
                cells.run_bulk(|grid| list.credits.apply(grid, &rows, &targets));
            }
            window.close();
        }
    ));
    window.present();
    list.rows.fit();
    let keep = RefCell::new(Some(list));
    window.connect_close_request(move |_| {
        keep.take();
        glib::Propagation::Proceed
    });
}

struct List {
    credits: Credits,
    /// The number of files that the user has chosen.
    chosen: usize,
    /// Whether some tags are the same in other files.
    is_locked: bool,
    rows: Rc<Rows>,
    /// The widgets of each row, by the box that has them.
    fields: RefCell<HashMap<gtk::Widget, Fields>>,
    /// Keeps the columns below their titles.
    columns: [gtk::SizeGroup; 2],
    /// The title above the instruments.
    instrument: gtk::Label,
    message: gtk::Label,
    apply: gtk::Button,
}

/// The widgets of a person.
#[derive(Clone)]
struct Fields {
    was: Option<usize>,
    role: gtk::DropDown,
    name: gtk::Entry,
    instrument: gtk::Entry,
}

impl Fields {
    fn role<'a>(&self, credits: &'a Credits) -> &'a Role {
        let mut roles = credits.roles();
        let chosen = roles.nth(self.role.selected() as usize);
        chosen.expect("the choices are the roles")
    }

    fn person(&self, credits: &Credits) -> Person {
        Person {
            role: self.role(credits).tag,
            name: self.name.text().into(),
            instrument: self.instrument.text().into(),
        }
    }
}

impl List {
    fn new(content: &gtk::Box, credits: Credits, chosen: usize, is_locked: bool) -> Rc<Self> {
        let titles = columns();
        let [role, name, instrument] = [
            tr!("Role"),
            // Translators: The heading above the names of people.
            tr_in!("heading", "Name"),
            tr!("Instrument"),
        ]
        .map(|title| {
            let title = gtk::Label::builder().label(title).xalign(0.0).build();
            titles.append(&title);
            title
        });
        name.set_hexpand(true);
        let rows = Rows::new(content, tr!("People"), Some(&titles));
        let list = Rc::new(Self {
            credits,
            chosen,
            is_locked,
            rows,
            fields: RefCell::default(),
            columns: [&role, &instrument].map(|title| {
                let column = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
                column.add_widget(title);
                column
            }),
            instrument,
            // Its least width keeps it from needing more lines in a narrow window than in this one.
            message: gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .width_chars(50)
                .max_width_chars(60)
                .build(),
            apply: gtk::Button::with_mnemonic(tr!("_Apply")),
        });
        content.append(&list.message);
        list.rows.connect(
            glib::clone!(
                #[weak]
                list,
                move |index| {
                    // Often the next one has the same role.
                    let selected = list.rows.selected();
                    let role = selected.and_then(|row| {
                        let fields = list.fields.borrow();
                        Some(fields.get(&row)?.role(&list.credits).tag)
                    });
                    list.insert(index, None, &list.nobody(role));
                }
            ),
            glib::clone!(
                #[weak]
                list,
                move || list.update()
            ),
        );
        list
    }

    /// Show the people of the files, or a row for the first one. It starts at this role.
    fn fill(&self, role: Option<Field>) {
        let people = self.credits.people();
        for (was, person) in people.iter().enumerate() {
            self.insert(-1, Some(was), person);
        }
        if people.is_empty() {
            self.insert(-1, None, &self.nobody(role));
        }
        let first = (0..).zip(people);
        let mut first = first.filter(|(_, person)| Some(person.role) == role);
        self.rows.select(first.next().map_or(0, |(index, _)| index));
    }

    /// A person to enter, with this role if there is such.
    fn nobody(&self, role: Option<Field>) -> Person {
        let mut roles = self.credits.roles().map(|role| role.tag);
        let first = roles.next().expect("there is a role");
        Person {
            role: roles.find(|known| Some(*known) == role).unwrap_or(first),
            name: String::new(),
            instrument: String::new(),
        }
    }

    fn insert(&self, index: i32, was: Option<usize>, person: &Person) {
        let names: Vec<_> = self.credits.roles().map(|role| &*role.name).collect();
        let role = gtk::DropDown::from_strings(&names);
        let mut roles = (0..).zip(self.credits.roles());
        let place = roles.find(|(_, role)| role.tag == person.role);
        role.set_selected(place.expect("the role is one of them").0);
        let name = self.rows.entry(&person.name);
        name.set_hexpand(true);
        let instrument = self.rows.entry(&person.instrument);
        instrument.set_hexpand(true);
        // The column is as wide in rows that have none.
        let place = gtk::Box::builder()
            .width_request(200)
            .hexpand(false)
            .build();
        place.append(&instrument);
        let content = columns();
        content.append(&role);
        content.append(&name);
        content.append(&place);
        let [roles, instruments] = &self.columns;
        roles.add_widget(&role);
        instruments.add_widget(&place);
        role.connect_selected_notify(glib::clone!(
            #[weak(rename_to = rows)]
            self.rows,
            move |_| rows.update()
        ));
        let fields = Fields {
            was,
            role,
            name,
            instrument,
        };
        self.fields
            .borrow_mut()
            .insert(content.clone().upcast(), fields);
        self.rows.insert(index, &content);
    }

    /// The widgets of the rows in their order.
    fn in_order(&self) -> Vec<Fields> {
        let fields = self.fields.borrow();
        let rows = self.rows.contents();
        rows.filter_map(|row| fields.get(&row).cloned()).collect()
    }

    fn people(&self) -> Vec<Row> {
        let rows = self.in_order().into_iter();
        rows.map(|fields| Row {
            was: fields.was,
            person: fields.person(&self.credits),
        })
        .collect()
    }

    fn update(&self) {
        let rows = self.in_order();
        for (number, row) in (1..).zip(&rows) {
            let widgets: [(_, &gtk::Widget); 3] = [
                (tr!("Role {number}", number), row.role.upcast_ref()),
                // Translators: The field for the name of a person in a numbered row.
                (tr!("Name {number}", number), row.name.upcast_ref()),
                (
                    tr!("Instrument {number}", number),
                    row.instrument.upcast_ref(),
                ),
            ];
            for (label, widget) in widgets {
                widget.update_property(&[Property::Label(&label)]);
            }
            let role = row.role(&self.credits);
            row.instrument.set_visible(role.has_instrument);
        }
        let mut roles = rows.iter().map(|row| row.role(&self.credits));
        self.instrument
            .set_visible(roles.any(|role| role.has_instrument));
        let is_cut = |entry: &gtk::Entry| entry.has_css_class("error");
        let cut = rows
            .iter()
            .any(|row| is_cut(&row.name) || is_cut(&row.instrument));
        let is_nobody = |row: &Fields| row.name.text().trim().is_empty();
        let empty = rows.iter().any(is_nobody);
        // For files without people, the list opens like this, and nothing is wrong yet.
        let as_opened = self.credits.people().is_empty()
            && matches!(&rows[..], [row] if row.instrument.text().is_empty());
        self.apply.set_sensitive(!cut && !empty);
        self.message.set_text(&if cut {
            tr!("This text is too long. Clear it and enter a shorter one.").into()
        } else if empty && !as_opened {
            tr!("Enter a name in each row, or remove the row.").into()
        } else if rows.is_empty() {
            tr!("Apply removes everyone who was in this list.").into()
        } else {
            self.about(&rows)
        });
    }

    /// What happens in the files.
    fn about(&self, rows: &[Fields]) -> String {
        let files = self.credits.songs();
        let mut about = Vec::new();
        if files == 1 {
            about.push(tr!("The order counts among people with the same role.").into());
        } else {
            about.push(tr!("This list is for all files.").into());
            match self.credits.with_others() {
                0 => {}
                others if others == files => {
                    // Translators: “They” are all of the files.
                    about.push(tr!("They also have other people, who stay as they are.").into());
                }
                others => about.push(tr_count!(
                    // Translators: {others} and {files} are numbers of files.
                    "{others} of the {files} also has other people, who stay as they are.",
                    "{others} of the {files} also have other people, who stay as they are.",
                    others,
                    files
                )),
            }
        }
        if self.is_locked {
            about.push(tr!("Locked tags get the same people in all files.").into());
        }
        let unread = self.chosen - files;
        if unread > 0 {
            about.push(tr_count!(
                "{unread} more file has not been read, and stays as it is.",
                "{unread} more files have not been read, and stay as they are.",
                unread
            ));
        }
        let used: BTreeSet<_> = rows.iter().map(|row| row.role.selected()).collect();
        let roles = (0..).zip(self.credits.roles());
        let roles = roles.filter(|(place, _)| used.contains(place));
        for (_, role) in roles {
            let without = self.credits.without(role.tag);
            if without > 0 {
                about.push(tr_count!(
                    // Translators: {role} is one such as “Composer” or “Performer”.
                    "{files} file has no place for {role}.",
                    "{files} files have no place for {role}.",
                    files = without,
                    role = role.name
                ));
            }
        }
        about.join(" ")
    }
}

/// The box with the columns of a row or their titles.
fn columns() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, 6)
}
