//! The dialog that divides the text of a cell into names or values.

use std::{
    cell::{Cell, OnceCell, RefCell},
    rc::{Rc, Weak},
};

use gtk::{
    AccessibleInvalidState,
    accessible::{Property, Relation, State},
    glib, pango,
    prelude::*,
};
use media_organizer::{
    folder::{
        Column, Records,
        splitting::{self, Draft, Guess, Missing, Origin, Row, Sorted, Splitter},
        values,
    },
    grid::{CellId, Grid},
    tags::{Field, Split},
    tr, tr_count,
};

use super::{
    super::{Cells, changed, entry_limit},
    joiners,
};
use crate::ui::{TRAILING, announce, close_on_escape, dialog, icons::Icon, spaces};

/// The most that the list of names takes before it scrolls.
const LIST_HEIGHT: i32 = 320;

/// The space around and between the parts of the dialog.
const SPACE: i32 = 12;

/// What a button does.
type Click = fn(&Dialog);

/// An entry of a row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Part {
    Before,
    Name,
}

impl Part {
    /// The entry that lacks something, with its row.
    fn of(missing: Missing) -> (usize, Self) {
        match missing {
            Missing::Joiner(row) => (row, Self::Before),
            Missing::Name(row) | Missing::Mark(row) => (row, Self::Name),
        }
    }
}

struct Dialog {
    cells: Cells,
    /// The grid that was there when the dialog was opened.
    generation: u64,
    cell: CellId,
    /// Other cells that get the same text.
    others: Vec<CellId>,
    /// What the column of the cell is called.
    title: String,
    /// Whether the cell has a list of values, which have the same text between any two.
    of_values: bool,
    /// The text of the cell.
    text: String,
    /// The names that a sort order is for, or nothing for another cell.
    sorted: RefCell<Sorted>,
    guesses: RefCell<Vec<Guess>>,
    draft: RefCell<Draft>,
    /// Whether the widgets are being filled, which is no change of the user.
    filling: Cell<bool>,
    window: gtk::Window,
    widgets: Widgets,
    this: OnceCell<Weak<Self>>,
}

struct Widgets {
    list: gtk::ListBox,
    /// The entries with the text before the names, and the title above them.
    before: gtk::SizeGroup,
    /// The same for the names that a sort order is for.
    sorted: gtk::SizeGroup,
    message: gtk::Label,
    /// Says that a sort order does not have as many names as it is for.
    uneven: gtk::Label,
    add: gtk::Button,
    remove: gtk::Button,
    up: gtk::Button,
    down: gtk::Button,
    join: gtk::Button,
    never: gtk::Button,
    replace: gtk::CheckButton,
    origin: gtk::DropDown,
    afterwards: gtk::Label,
    unsplit: gtk::Button,
    cancel: gtk::Button,
    split: gtk::Button,
}

/// Open the dialog for a valid cell that can be split, or return why its text cannot be edited here.
pub(super) fn open(
    cells: &Cells,
    parent: &gtk::Window,
    cell: CellId,
    others: Vec<CellId>,
) -> Result<(), &'static str> {
    let grid = cells.grid();
    let guesses = {
        let rules = cells.split_rules();
        splitting::guesses(&grid, cell, &Splitter::new(&rules))
    };
    if guesses.is_empty() {
        return Err(tr!(
            "To split this text, turn on NUL characters under Settings → Splitting"
        ));
    }
    let parts = guesses.iter().flat_map(|guess| &guess.parts);
    if !parts.into_iter().all(|part| entry_limit::fits(part)) {
        return Err(tr!("The text is too long to edit here"));
    }
    let title = grid.title(cell.field).into_owned();
    let heading = tr!(
        // Translators: {tag} is the name of a tag. {songs} is “Song title” in quotes, or a number
        // such as “3 Files”.
        "Split {tag} of {songs}",
        tag = title,
        songs = songs(&grid, cell, others.len() + 1)
    );
    let window = dialog::headed(parent, Icon::Split, &heading, 620);
    let dialog = Rc::new(Dialog {
        cells: cells.clone(),
        generation: cells.generation(),
        cell,
        others,
        title,
        of_values: !grid.has_splits(cell.field),
        text: grid.value(cell).into_owned(),
        sorted: RefCell::default(),
        guesses: RefCell::default(),
        draft: RefCell::new(Draft::new(&[])),
        filling: Cell::new(false),
        window,
        widgets: Widgets::new(),
        this: OnceCell::new(),
    });
    drop(grid);
    dialog.this.set(Rc::downgrade(&dialog)).ok();
    let window = &dialog.window;
    window.set_child(Some(&dialog.layout()));
    window.set_default_widget(Some(&dialog.widgets.split));
    close_on_escape(window);
    dialog.connect();
    dialog.start();
    window.present();
    // The handlers of the widgets do not keep the dialog, which they are a part of.
    // As the dialog has the window, that only goes once this lets go of it.
    let kept = RefCell::new(Some(Rc::clone(&dialog)));
    window.connect_close_request(move |_| {
        kept.take();
        glib::Propagation::Proceed
    });
    Ok(())
}

/// What the title of a dialog calls the songs whose cells it changes, of which `cell` is one.
pub(in crate::ui) fn songs(grid: &Grid, cell: CellId, number: usize) -> String {
    match number {
        // Translators: The title of a song in quotes.
        1 => tr!("“{song}”", song = song(grid, cell)),
        // Translators: Part of titles such as “Edit Pictures of 3 Files”.
        _ => tr_count!("{files} File", "{files} Files", files = number),
    }
}

/// What the song of a cell is called.
pub(in crate::ui) fn song(grid: &Grid, cell: CellId) -> String {
    let records = grid.source::<Records>();
    let names = [Column::Tag(Field::Title), Column::FileName].into_iter();
    let fields = names
        .filter_map(|column| records?.columns().field(column))
        .filter(|&field| grid.available(field));
    let mut texts = fields.map(|field| grid.value(CellId { field, ..cell }));
    let name = texts.find(|text| !text.is_empty());
    name.unwrap_or_default().into_owned()
}

impl Widgets {
    fn new() -> Self {
        let button = |label, tip| {
            gtk::Button::builder()
                .label(label)
                .use_underline(true)
                .tooltip_text(tip)
                .build()
        };
        let group = || gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        Self {
            list: gtk::ListBox::builder()
                .selection_mode(gtk::SelectionMode::Browse)
                .build(),
            before: group(),
            sorted: group(),
            message: wrapping("").visible(false).css_classes(["error"]).build(),
            uneven: wrapping("")
                .visible(false)
                .css_classes(["dim-label"])
                .build(),
            add: button(tr!("_Add"), tr!("Add a row below the selected one")),
            remove: button(tr!("_Remove"), tr!("Take the selected row out of the tag")),
            up: button(tr!("Move _Up"), tr!("Change places with the one above")),
            down: button(tr!("Move _Down"), tr!("Change places with the one below")),
            join: button(
                tr!("_Join with Previous"),
                tr!("Make the selected row and the one above a single one"),
            ),
            never: button(
                tr!("_Never Split"),
                tr!("Have a name stay whole from now on"),
            ),
            // Translators: Joiners are the texts between names, such as “feat.” or “&”.
            replace: gtk::CheckButton::with_mnemonic(tr!("Re_place joiners")),
            origin: gtk::DropDown::from_strings(&[]),
            afterwards: wrapping("").build(),
            unsplit: button(
                tr!("Remove Spl_it"),
                tr!("Keep the text, but no longer split it"),
            ),
            cancel: gtk::Button::with_mnemonic(tr!("_Cancel")),
            split: gtk::Button::with_mnemonic(tr!("_Split")),
        }
    }
}

/// A text that can take several lines. Its least width keeps it from needing more of them in a
/// narrow window than in this one, about which GTK warns.
fn wrapping(text: &str) -> gtk::builders::LabelBuilder {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .width_chars(50)
        .max_width_chars(60)
        .xalign(0.0)
}

fn row_of(widgets: &[&gtk::Button]) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    for widget in widgets {
        row.append(*widget);
    }
    row
}

impl Dialog {
    /// Lay out the names with what changes them, what becomes of the tag, and the buttons.
    fn layout(&self) -> gtk::Box {
        let widgets = &self.widgets;
        let content = dialog::content(SPACE);
        let list = &widgets.list;
        list.update_property(&[Property::Label(&self.title)]);
        let scrolled = dialog::scrolled(list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(LIST_HEIGHT)
            .vexpand(true)
            .has_frame(true)
            .build();
        let table = gtk::Box::new(gtk::Orientation::Vertical, 3);
        table.append(&self.titles());
        table.append(&scrolled);
        content.append(&table);
        content.append(&widgets.message);
        content.append(&widgets.uneven);
        let buttons = gtk::Box::new(gtk::Orientation::Vertical, 6);
        buttons.append(&row_of(&[
            &widgets.add,
            &widgets.remove,
            &widgets.up,
            &widgets.down,
        ]));
        buttons.append(&row_of(&[&widgets.join, &widgets.never]));
        content.append(&buttons);
        content.append(&widgets.replace);
        widgets.replace.set_visible(!self.of_values);
        content.append(&self.outcome());

        let end = row_of(&[&widgets.cancel, &widgets.split]);
        end.set_hexpand(true);
        end.set_halign(gtk::Align::End);
        let buttons = row_of(&[&widgets.unsplit]);
        buttons.append(&end);
        content.append(&buttons);
        content
    }

    /// The titles of the columns.
    fn titles(&self) -> gtk::Box {
        let title = |text: &str| gtk::Label::builder().label(text).xalign(0.0).build();
        let before = title(tr!("Text before"));
        self.widgets.before.add_widget(&before);
        let name = title(&self.title);
        name.set_hexpand(true);
        let titles = columns();
        titles.add_css_class("heading");
        titles.set_margin_end(TRAILING);
        titles.append(&before);
        titles.append(&name);
        if let Some(of) = self.sort_order_of() {
            let of = title(&of);
            of.add_css_class("dim-label");
            self.widgets.sorted.add_widget(&of);
            titles.append(&of);
        }
        titles
    }

    /// What the column with the names of a sort order is called.
    fn sort_order_of(&self) -> Option<String> {
        let grid = self.cells.grid();
        let columns = grid.source::<Records>()?.columns();
        let Column::Tag(field) = columns.get(self.cell.field) else {
            return None;
        };
        let names = columns.field(Column::Tag(field.sort_order_of()?))?;
        grid.available(names)
            .then(|| grid.title(names).into_owned())
    }

    /// Where the names are from, and the text of the tag now and afterwards.
    fn outcome(&self) -> gtk::Grid {
        let outcome = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(SPACE)
            .build();
        let now = wrapping(&self.text).build();
        let origin = &self.widgets.origin;
        origin.set_halign(gtk::Align::Start);
        let rows: [(&str, &gtk::Widget); 3] = [
            (tr!("_Guessed from"), origin.upcast_ref()),
            (tr!("The tag now"), now.upcast_ref()),
            (tr!("Afterwards"), self.widgets.afterwards.upcast_ref()),
        ];
        for (row, (text, widget)) in (0..).zip(rows) {
            let label = gtk::Label::builder()
                .label(text)
                .use_underline(true)
                .mnemonic_widget(widget)
                .css_classes(["dim-label"])
                .xalign(0.0)
                .yalign(0.0)
                .build();
            label.set_valign(gtk::Align::Baseline);
            widget.set_valign(gtk::Align::Baseline);
            widget.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
            outcome.attach(&label, 0, row, 1, 1);
            outcome.attach(widget, 1, row, 1, 1);
        }
        outcome
    }

    fn connect(&self) {
        let widgets = &self.widgets;
        let clicks: [(&gtk::Button, Click); 9] = [
            (&widgets.add, |dialog| {
                let row = dialog.draft.borrow_mut().add(dialog.current());
                let has_joiner = dialog.draft.borrow().has_joiner(row);
                dialog.fill(
                    row,
                    Some(if has_joiner { Part::Before } else { Part::Name }),
                );
            }),
            (&widgets.remove, |dialog| {
                let row = dialog.current();
                dialog.draft.borrow_mut().remove(row);
                dialog.fill(row, None);
            }),
            (&widgets.up, |dialog| {
                let row = dialog.current();
                dialog.swap(row, row.saturating_sub(1));
            }),
            (&widgets.down, |dialog| {
                let row = dialog.current();
                dialog.swap(row, row + 1);
            }),
            (&widgets.join, |dialog| {
                let row = dialog.current();
                dialog.draft.borrow_mut().join(row);
                dialog.fill(row.saturating_sub(1), None);
            }),
            (&widgets.never, Self::ask_for_whole_name),
            (&widgets.cancel, |dialog| dialog.window.close()),
            (&widgets.unsplit, |dialog| {
                dialog.accept(&dialog.text, std::slice::from_ref(&dialog.text));
            }),
            (&widgets.split, |dialog| {
                let draft = dialog.draft.borrow();
                let finished = draft.finished().map(|text| (text, draft.names()));
                drop(draft);
                if let Some((text, names)) = finished {
                    dialog.accept(&text, &names);
                }
            }),
        ];
        for (button, click) in clicks {
            let this = self.this();
            button.connect_clicked(move |_| {
                if let Some(dialog) = this.upgrade() {
                    click(&dialog);
                }
            });
        }
        let this = self.this();
        widgets.list.connect_row_selected(move |_, _| {
            if let Some(dialog) = this.upgrade().filter(|dialog| !dialog.filling.get()) {
                dialog.update_buttons();
            }
        });
        let this = self.this();
        widgets.replace.connect_toggled(move |_| {
            if let Some(dialog) = this.upgrade().filter(|dialog| !dialog.filling.get()) {
                dialog.replace_joiners();
                dialog.fill(dialog.current(), None);
            }
        });
        let this = self.this();
        widgets.origin.connect_selected_notify(move |_| {
            if let Some(dialog) = this.upgrade().filter(|dialog| !dialog.filling.get()) {
                dialog.take_guess();
            }
        });
    }

    fn this(&self) -> Weak<Self> {
        self.this.get().expect("set on creation").clone()
    }

    /// Fill the dialog with the first guess.
    fn start(&self) {
        self.filling.set(true);
        self.guess();
        let is_split = splitting::split(&self.cells.grid(), self.cell).is_some();
        // What is split already has the joiners that the user wants.
        let replace = self.cells.split_rules().replace && !is_split;
        self.widgets.replace.set_active(replace);
        self.widgets.unsplit.set_visible(is_split);
        self.widgets.origin.set_selected(0);
        self.filling.set(false);
        self.take_guess();
        // The separate values of a tag lack what is between them, which is the first to enter.
        let missing = matches!(self.draft.borrow().missing(), Some(Missing::Joiner(_)));
        let (row, part) = if missing {
            (1, Part::Before)
        } else {
            (0, Part::Name)
        };
        if let Some(entry) = self.entry(row, part) {
            gtk::prelude::GtkWindowExt::set_focus(&self.window, Some(&entry));
        }
    }

    /// Find out what the names can be.
    fn guess(&self) {
        let grid = self.cells.grid();
        let rules = self.cells.split_rules();
        let splitter = Splitter::new(&rules);
        let guesses = splitting::guesses(&grid, self.cell, &splitter);
        let origins = guesses.iter().map(|guess| match guess.origin {
            // Translators: These say where a guess about the names in a text comes from.
            Origin::Split => tr!("The split of the tag"),
            Origin::Values => tr!("Separate values"),
            Origin::Names => tr!("Names in the file"),
            // Translators: The texts between names, such as “feat.” or “&”.
            Origin::Joiners => tr!("Joiners"),
            // Translators: The characters that separate values, such as “;” or “/”.
            Origin::Separators => tr!("Separators"),
        });
        let origins: Vec<_> = origins.collect();
        let drop_down = &self.widgets.origin;
        drop_down.set_model(Some(&gtk::StringList::new(&origins)));
        drop_down.set_sensitive(origins.len() > 1);
        self.guesses.replace(guesses);
        if self.sort_order_of().is_some() {
            self.sorted
                .replace(splitting::sorted_names(&grid, self.cell, &splitter));
        }
    }

    /// Show the selected guess.
    fn take_guess(&self) {
        let selected = self.widgets.origin.selected() as usize;
        let draft = self.guesses.borrow().get(selected).map(|guess| {
            if self.of_values {
                Draft::of_values(&guess.parts)
            } else {
                Draft::new(&guess.parts)
            }
        });
        if let Some(draft) = draft {
            self.draft.replace(draft);
            self.replace_joiners();
            self.fill(0, None);
        }
    }

    /// Write the replacements of joiners or not, as chosen.
    fn replace_joiners(&self) {
        let rules = self.cells.split_rules();
        let splitter = Splitter::new(&rules);
        let replace = self.widgets.replace.is_active();
        let mut draft = self.draft.borrow_mut();
        draft.replace_joiners(replace.then_some(&splitter));
    }

    fn current(&self) -> usize {
        let row = self.widgets.list.selected_row();
        let index = row.and_then(|row| usize::try_from(row.index()).ok());
        index.unwrap_or_default()
    }

    fn swap(&self, one: usize, other: usize) {
        let can_swap = self.draft.borrow().can_swap(one, other);
        if can_swap {
            self.draft.borrow_mut().swap(one, other);
            self.fill(other, None);
        }
    }

    /// List the names again, select one, and start to edit it if a part is given.
    fn fill(&self, select: usize, edit: Option<Part>) {
        self.filling.set(true);
        let list = &self.widgets.list;
        list.remove_all();
        {
            let draft = self.draft.borrow();
            let sorted = &self.sorted.borrow().names;
            let is_sort_order = !sorted.is_empty();
            for (index, row) in draft.rows().iter().enumerate() {
                let sorted = is_sort_order.then(|| sorted.get(index).map_or("", String::as_str));
                list.append(&self.row(index, row, sorted));
            }
            for name in sorted.iter().skip(draft.rows().len()) {
                list.append(&self.row_without_entries(name));
            }
        }
        let select = select.min(self.draft.borrow().rows().len() - 1);
        list.select_row(self.row_at(select).as_ref());
        self.filling.set(false);
        self.update();
        if let Some(entry) = edit.and_then(|part| self.entry(select, part)) {
            entry.grab_focus();
        }
    }

    fn row(&self, index: usize, row: &Row, sorted: Option<&str>) -> gtk::ListBoxRow {
        let number = index + 1;
        let columns = columns();
        let widget = gtk::ListBoxRow::builder()
            .activatable(false)
            // The entries have the focus.
            .focusable(false)
            .child(&columns)
            .build();
        let before = spaces::entry();
        before.set_hexpand(false);
        before.set_width_chars(12);
        before.set_text(row.before());
        before.update_property(&[Property::Label(&tr!("Text before name {number}", number))]);
        if !self.draft.borrow().has_joiner(index) {
            before.set_sensitive(false);
            before.set_tooltip_text(Some(if index == 0 {
                tr!(
                    "Nothing comes before the first name. To put another one first, add it and \
                     move it up"
                )
            } else {
                tr!("In this tag, there is always a semicolon and a space between two values")
            }));
        }
        self.widgets.before.add_widget(&before);
        let name = gtk::Entry::builder().hexpand(true).text(row.name()).build();
        // Translators: The name of an entry, for screen readers, such as “Artist 2”.
        let label = tr!("{tag} {number}", tag = self.title, number);
        name.update_property(&[Property::Label(&label)]);
        for (entry, part) in [(before, Part::Before), (name, Part::Name)] {
            entry.set_activates_default(true);
            let this = self.this();
            entry.connect_changed(move |entry| {
                if let Some(dialog) = this.upgrade() {
                    dialog.edited(index, part, &entry.text());
                }
            });
            columns.append(&entry);
        }
        if let Some(sorted) = sorted {
            columns.append(&self.sorted_name(sorted));
        }
        let focus = gtk::EventControllerFocus::new();
        focus.connect_enter(glib::clone!(
            #[weak(rename_to = list)]
            self.widgets.list,
            #[weak]
            widget,
            move |_| list.select_row(Some(&widget))
        ));
        widget.add_controller(focus);
        widget
    }

    /// A name that the sort order lacks one for.
    fn row_without_entries(&self, sorted: &str) -> gtk::ListBoxRow {
        let sorted = self.sorted_name(sorted);
        sorted.set_hexpand(true);
        sorted.set_halign(gtk::Align::End);
        sorted.set_margin_top(6);
        sorted.set_margin_bottom(6);
        let columns = columns();
        columns.append(&sorted);
        gtk::ListBoxRow::builder()
            .activatable(false)
            .selectable(false)
            .focusable(false)
            .child(&columns)
            .build()
    }

    /// A name that a sort order is for, in the last column.
    fn sorted_name(&self, name: &str) -> gtk::Label {
        let name = gtk::Label::builder()
            .label(name)
            .css_classes(["dim-label"])
            .ellipsize(pango::EllipsizeMode::End)
            .width_chars(16)
            .max_width_chars(24)
            .xalign(0.0)
            .build();
        self.widgets.sorted.add_widget(&name);
        name
    }

    fn row_at(&self, index: usize) -> Option<gtk::ListBoxRow> {
        self.widgets.list.row_at_index(i32::try_from(index).ok()?)
    }

    fn entry(&self, row: usize, part: Part) -> Option<gtk::Entry> {
        let before = self.row_at(row)?.child()?.first_child()?;
        let entry = match part {
            Part::Before => Some(before),
            Part::Name => before.next_sibling(),
        };
        entry.and_downcast()
    }

    /// Take what the user has typed.
    fn edited(&self, row: usize, part: Part, text: &str) {
        {
            let mut draft = self.draft.borrow_mut();
            match part {
                Part::Before => draft.set_before(row, text),
                Part::Name => draft.set_name(row, text),
            }
        }
        self.update();
    }

    /// Show what becomes of the tag, and what is missing.
    fn update(&self) {
        let draft = self.draft.borrow();
        let finished = draft.finished();
        let afterwards = &self.widgets.afterwards;
        let split = finished.as_deref().and_then(Split::new);
        afterwards.set_attributes(split.map(joiners).as_ref());
        // A text that lacks a joiner or a name would look like the result.
        let text = finished.as_ref().map(|_| draft.text());
        afterwards.set_text(&text.unwrap_or_default());
        // For a cell without text, the dialog opens like this, and nothing is wrong yet.
        let as_opened = self.text.is_empty()
            && matches!(draft.rows(), [row] if row.before().is_empty() && row.name().is_empty());
        let missing = draft.missing().filter(|_| !as_opened);
        let wrong = Self::too_long(&draft).or_else(|| {
            let missing = missing?;
            Some((Part::of(missing), Self::explain(&draft, missing)))
        });
        let is_ready = finished.is_some() && wrong.is_none();
        self.widgets.split.set_sensitive(is_ready);
        let names = draft.rows().iter().filter(|row| !row.name().is_empty());
        let names = names.count();
        drop(draft);
        self.compare(names);
        self.show_wrong(wrong);
        self.update_buttons();
    }

    /// The first text that may lack its end, and what to do about it.
    fn too_long(draft: &Draft) -> Option<((usize, Part), String)> {
        let rows = draft.rows().iter().enumerate();
        let mut texts = rows.flat_map(|(index, row)| {
            let texts = [(Part::Before, row.before()), (Part::Name, row.name())];
            texts.map(|(part, text)| ((index, part), text))
        });
        let (place, _) = texts.find(|(_, text)| !entry_limit::fits(text))?;
        let reason = tr!("This text is too long. Clear it and enter a shorter one.");
        Some((place, reason.to_owned()))
    }

    fn explain(draft: &Draft, missing: Missing) -> String {
        match missing {
            Missing::Joiner(row) => {
                let name = |row: usize| draft.rows()[row].name();
                match (name(row - 1), name(row)) {
                    ("", _) | (_, "") => {
                        tr!(
                            // Translators: A joiner is a text between names, such as “feat.” or “&”.
                            "Enter the text before name {number}, such as a joiner.",
                            number = row + 1
                        )
                    }
                    (one, other) => tr!(
                        "Enter the text between “{one}” and “{other}”, such as “ & ” with its \
                         spaces.",
                        one,
                        other
                    ),
                }
            }
            Missing::Name(row) if draft.rows().len() == 1 => {
                tr!("Fill in row {row}.", row = row + 1)
            }
            Missing::Name(row) => tr!("Fill in row {row}, or remove it.", row = row + 1),
            Missing::Mark(row) => tr!(
                "Files mark the parts of a split with ␟. Remove it from row {row}.",
                row = row + 1
            ),
        }
    }

    /// Say what it means if a sort order has other than as many names as it is for.
    fn compare(&self, names: usize) {
        let sorted = self.sorted.borrow();
        let uneven = &self.widgets.uneven;
        // A text that is not split is a single name for the library, whatever the guess is.
        let of_library = if sorted.guessed {
            1
        } else {
            sorted.names.len()
        };
        let differs = of_library > 0 && names > 0 && of_library != names;
        uneven.set_visible(differs);
        if let Some(of) = self.sort_order_of().filter(|_| differs) {
            uneven.set_text(&if sorted.guessed {
                tr!(
                    // Translators: {tag} is a tag with a sort order, such as “Artist”.
                    "{tag} is not split. The library only uses a sort order with as many names.",
                    tag = of
                )
            } else {
                tr_count!(
                    // Translators: {tag} is a tag with a sort order, such as “Artist”.
                    "{tag} has {names} name. The library only uses a sort order with as many \
                     names.",
                    "{tag} has {names} names. The library only uses a sort order with as many \
                     names.",
                    names = of_library,
                    tag = of
                )
            });
        }
    }

    /// Say what is wrong, and mark where.
    fn show_wrong(&self, wrong: Option<((usize, Part), String)>) {
        let message = &self.widgets.message;
        let (wrong, reason) = wrong.unzip();
        let rows = self.draft.borrow().rows().len();
        for row in 0..rows {
            for part in [Part::Before, Part::Name] {
                let Some(entry) = self.entry(row, part) else {
                    continue;
                };
                if wrong == Some((row, part)) {
                    entry.add_css_class("error");
                    entry.update_state(&[State::Invalid(AccessibleInvalidState::True)]);
                    entry.update_relation(&[Relation::DescribedBy(&[message.upcast_ref()])]);
                } else if entry.has_css_class("error") {
                    entry.remove_css_class("error");
                    entry.reset_state(gtk::AccessibleState::Invalid);
                    entry.reset_relation(gtk::AccessibleRelation::DescribedBy);
                }
            }
        }
        message.set_visible(reason.is_some());
        let reason = reason.unwrap_or_default();
        if message.text() != reason {
            message.set_text(&reason);
            announce(message, &reason);
        }
    }

    fn update_buttons(&self) {
        let row = self.current();
        let draft = self.draft.borrow();
        let widgets = &self.widgets;
        widgets.remove.set_sensitive(draft.rows().len() > 1);
        let above = row.checked_sub(1);
        let can_rise = above.is_some_and(|above| draft.can_swap(row, above));
        widgets.up.set_sensitive(can_rise);
        widgets.down.set_sensitive(draft.can_swap(row, row + 1));
        widgets.join.set_sensitive(row > 0);
    }

    /// Put a text or a split into the cell, or these values into one with a list of them, and close
    /// the dialog.
    fn accept(&self, text: &str, values: &[String]) {
        if self.cells.generation() == self.generation {
            let all = [self.cell].into_iter().chain(self.others.iter().copied());
            self.cells.report_bulk(|grid| {
                Ok(changed(if self.of_values {
                    values::apply(grid, &all.collect::<Vec<_>>(), values)
                } else {
                    grid.resplit(all.map(|cell| (cell, text.to_owned())))
                }))
            });
        }
        self.window.close();
    }

    /// Ask for a name that stays whole from now on.
    fn ask_for_whole_name(&self) {
        let name = {
            let rules = self.cells.split_rules();
            let draft = self.draft.borrow();
            let name = draft.rows()[self.current()].name();
            // A name without a joiner is never split anyway.
            let splitter = Splitter::new(&rules);
            let divides = if self.of_values {
                splitter.separates(name)
            } else {
                splitter.split(name).is_some()
            };
            if divides {
                name.to_owned()
            } else {
                self.text.clone()
            }
        };
        let this = self.this();
        never_split(&self.window, &name, move |name| {
            let Some(dialog) = this.upgrade() else {
                return Ok(());
            };
            dialog.keep_whole(name)
        });
    }

    /// Have a name stay whole from now on, and guess again.
    fn keep_whole(&self, name: &str) -> Result<(), String> {
        self.cells.keep_whole(name)?;
        self.filling.set(true);
        self.guess();
        // The guess by the rules is the only one that this changes. There is none if the values of
        // the tag are the same.
        let by_rules = |guess: &Guess| matches!(guess.origin, Origin::Joiners | Origin::Separators);
        let guess = self.guesses.borrow().iter().position(by_rules);
        self.widgets
            .origin
            .set_selected(u32::try_from(guess.unwrap_or_default()).unwrap_or_default());
        self.filling.set(false);
        self.take_guess();
        Ok(())
    }
}

/// The box with the columns of a row or their titles.
fn columns() -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, 6)
}

/// Ask which name is never split, starting with a suggestion. `keep` takes it, or says why it
/// cannot.
fn never_split(
    parent: &gtk::Window,
    name: &str,
    keep: impl Fn(&str) -> Result<(), String> + 'static,
) {
    let (window, content) = dialog::titled(parent, Icon::Link, tr!("Never Split"), 420);
    content.set_spacing(SPACE);
    let about = wrapping(tr!(
        "This name stays whole from now on, in every tag and also within a longer text. The \
         Splitting page of the settings lists such names."
    ))
    .build();
    let entry = gtk::Entry::builder()
        .text(name)
        .activates_default(true)
        .build();
    entry.update_property(&[Property::Label(tr!("Name that is never split"))]);
    entry.update_relation(&[Relation::DescribedBy(&[about.upcast_ref()])]);
    let message = wrapping("").visible(false).css_classes(["error"]).build();
    let cancel = gtk::Button::with_mnemonic(tr!("_Cancel"));
    let accept = gtk::Button::with_mnemonic(tr!("_Never Split"));
    let buttons = row_of(&[&cancel, &accept]);
    buttons.set_halign(gtk::Align::End);
    content.append(&about);
    content.append(&entry);
    content.append(&message);
    content.append(&buttons);
    window.set_default_widget(Some(&accept));
    let allow = glib::clone!(
        #[weak]
        accept,
        move |entry: &gtk::Entry| accept.set_sensitive(!entry.text().trim().is_empty())
    );
    allow(&entry);
    entry.connect_changed(allow);
    dialog::close_on_click(&cancel, &window);
    accept.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        entry,
        move |_| match keep(&entry.text()) {
            Ok(()) => window.close(),
            Err(reason) => {
                message.set_text(&reason);
                message.set_visible(true);
            }
        }
    ));
    window.present();
}
