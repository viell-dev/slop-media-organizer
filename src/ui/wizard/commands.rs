//! What the buttons, the menu and the keys of the wizard do.

use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::{
    folder::{Column, Records, bpm, credits, values},
    grid::{CellId, FieldId, Grid, LetterCase, RecordId, Select},
    tags::Field as Tag,
    tr, tr_mark, translation,
};

use super::{
    Wizard,
    field::{Field, More},
    locks,
};
use crate::ui::cells::{self, Choices, auto_number, lookup, split_cell, tags_from_name, tempo};

/// A command of the menu or a button: its action, its name in English, its key, and what it does
/// once the text that was typed is entered.
type Command = (
    &'static str,
    &'static str,
    Option<&'static str>,
    fn(&Wizard),
);

static BUTTONS: [Command; 2] = [
    ("undo", tr_mark!("Undo"), Some("<Control>z"), Wizard::undo),
    (
        "redo",
        tr_mark!("Redo"),
        Some("<Control><Shift>z"),
        Wizard::redo,
    ),
];

/// The menu **More**, with a separator between the groups. The calculations come before the last one.
static MENU: [&[Command]; 3] = [
    &[
        (
            "from-name",
            tr_mark!("Tags from File Name"),
            None,
            |wizard| {
                if let Some(window) = wizard.window().filter(|_| wizard.select_all_files()) {
                    tags_from_name(&wizard.cells, &window);
                }
            },
        ),
        ("look-up", tr_mark!("Look Up Tags"), None, |wizard| {
            if let Some(window) = wizard.window().filter(|_| wizard.select_all_files()) {
                lookup::open(&wizard.cells, &window, lookup::Rows::Files);
            }
        }),
        ("number", tr_mark!("Auto-number"), None, Wizard::number),
        ("credits", tr_mark!("Edit Credits"), None, Wizard::credits),
        (
            "pictures",
            tr_mark!("Edit Pictures"),
            None,
            Wizard::all_pictures,
        ),
    ],
    &[
        ("upper", tr_mark!("Uppercase"), None, |wizard| {
            wizard.convert(LetterCase::Upper);
        }),
        ("lower", tr_mark!("Lowercase"), None, |wizard| {
            wizard.convert(LetterCase::Lower);
        }),
        ("title", tr_mark!("Title Case"), None, |wizard| {
            wizard.convert(LetterCase::Title);
        }),
        ("sentence", tr_mark!("Sentence Case"), None, |wizard| {
            wizard.convert(LetterCase::Sentence);
        }),
    ],
    // Translators: Open the locks of all tags, so that each file has its own values.
    &[("unlock", tr_mark!("Unlock All"), None, |wizard| {
        wizard.locks.borrow_mut().open_all();
        wizard.show_form();
    })],
];

impl Wizard {
    /// The buttons at the left below the form, the last of which opens the menu that is returned too.
    pub(super) fn commands(&self) -> (gtk::Box, gio::Menu) {
        let actions = gio::SimpleActionGroup::new();
        for (name, _, _, run) in BUTTONS.iter().chain(MENU.into_iter().flatten()) {
            let action = gio::SimpleAction::new(name, None);
            let this = self.this.clone();
            action.connect_activate(move |_, _| {
                if let Some(wizard) = this.upgrade() {
                    wizard.run(*run);
                }
            });
            actions.add_action(&action);
        }
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for (name, label, ..) in &BUTTONS {
            let button = gtk::Button::builder()
                .label(translation::find(label))
                .action_name(format!("wizard.{name}"))
                // Clicking a button keeps the focus in the field.
                .focus_on_click(false)
                .build();
            buttons.append(&button);
        }
        let menu = gio::Menu::new();
        for group in MENU {
            let section = gio::Menu::new();
            for (name, label, key, _) in group {
                let label = translation::find(label);
                let item = gio::MenuItem::new(Some(label), Some(&format!("wizard.{name}")));
                if let Some(key) = key {
                    item.set_attribute_value("accel", Some(&key.to_variant()));
                }
                section.append_item(&item);
            }
            menu.append_section(None, &section);
        }
        let more = gtk::MenuButton::builder()
            .label(tr!("More"))
            .menu_model(&menu)
            .build();
        buttons.append(&more);
        buttons.insert_action_group("wizard", Some(&actions));
        (buttons, menu)
    }

    /// Run a command on the values, and go back to the field that the user was at.
    pub(super) fn run(&self, command: fn(&Self)) {
        if !self.commit() {
            return;
        }
        let field = self.last_field();
        if let Some(field) = field.filter(|field| !field.has_focus()) {
            field.main().grab_focus();
        }
        command(self);
    }

    fn undo(&self) {
        for field in self.fields() {
            field.set_undone(false);
        }
        self.cells.undo();
    }

    fn redo(&self) {
        // What was typed and undone in a field is not known here.
        if !self.last_field().is_some_and(|field| field.redo_typed()) {
            self.cells.redo();
        }
    }

    pub(super) fn connect_keys(&self, window: &gtk::Box) {
        let keys = gtk::EventControllerKey::new();
        // The text fields have a use of their own for some of the keys.
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let this = self.this.clone();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let wizard = this.upgrade();
            let is_used = wizard.is_some_and(|wizard| wizard.press(key, modifiers));
            if is_used {
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        window.add_controller(keys);
    }

    /// Do what a key is for, and return whether it is for anything here.
    fn press(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> bool {
        use gdk::{Key, ModifierType as Mod};
        // Nothing is, as long as a save or a calculation goes on.
        if !self.notebook.is_sensitive() {
            return false;
        }
        let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
        let field = self.current_field();
        if field.as_ref().is_some_and(|field| field.is_composing()) {
            return false;
        }
        let is_typed = field.as_ref().is_some_and(|field| field.typed().is_some());
        // These have their own pages.
        let has_pages = field.as_ref().is_some_and(|field| field.has_lines())
            || self.files.view.focus_child().is_some();
        match (key.to_lower(), modifiers) {
            (Key::Escape, Mod::NO_MODIFIER_MASK) => field.is_some_and(|field| field.restore()),
            (Key::Page_Up | Key::KP_Page_Up, Mod::NO_MODIFIER_MASK) if !has_pages => {
                self.step(-1);
                true
            }
            (Key::Page_Down | Key::KP_Page_Down, Mod::NO_MODIFIER_MASK) if !has_pages => {
                self.step(1);
                true
            }
            (Key::F4, Mod::NO_MODIFIER_MASK) => {
                match field {
                    Some(field) if field.has_pictures() => self.pictures(&field),
                    Some(field) if field.more.is_some() => self.open_more(&field),
                    _ => {}
                }
                true
            }
            (Key::l, Mod::CONTROL_MASK) => {
                if let Some(field) = field {
                    self.toggle_lock(&field);
                }
                true
            }
            // What is typed goes first, which its field undoes by itself.
            (Key::z, Mod::CONTROL_MASK) if is_typed => {
                if let Some(field) = field {
                    field.set_undone(true);
                }
                false
            }
            (Key::z, Mod::CONTROL_MASK) => {
                self.run(Self::undo);
                true
            }
            (Key::y, Mod::CONTROL_MASK) if !is_typed => {
                self.run(Self::redo);
                true
            }
            (Key::z, both) if both == Mod::CONTROL_MASK | Mod::SHIFT_MASK && !is_typed => {
                self.run(Self::redo);
                true
            }
            _ => false,
        }
    }

    /// Have the grid select what a command is for: the value of the current file, or those of all
    /// files if the tag is locked. It returns `false` if there is no column for the tag, and says
    /// why. The command would change another one then.
    fn select(&self, field: FieldId, all: bool) -> bool {
        let cell = self.cell(field);
        let at = cell.and_then(|cell| self.cells.grid().position(cell));
        let Some(at) = at else {
            let title = self.cells.grid().title(field).into_owned();
            self.cells
                // Translators: {title} is the name of a tag. Tag Mapping is a page of the settings.
                .report(tr!("{title} is hidden under Tag Mapping", title));
            return false;
        };
        let mut grid = self.cells.grid_mut();
        if all || self.locks.borrow().is_closed(field) {
            grid.select_column_at(at, Select::Replace);
        } else {
            grid.select(at, Select::Replace);
        }
        true
    }

    fn select_all_files(&self) -> bool {
        let fields = self.fields();
        fields
            .first()
            .is_some_and(|field| self.select(field.id, true))
    }

    /// Edit the people of this file. Locked tags get the same people in all files.
    pub(super) fn credits(&self) {
        let Some(window) = self.window() else { return };
        let is_role = |grid: &Grid, field| {
            let records = grid.source::<Records>();
            records.is_some_and(|records| match records.columns().get(field) {
                Column::Tag(tag) => credits::is_role(records.columns().custom(), tag),
                _ => false,
            })
        };
        let grid = self.cells.grid();
        let last = self.last_field();
        let field = last.clone().filter(|field| is_role(&grid, field.id));
        let field = field.or_else(|| {
            let tabs = self.tabs.borrow();
            let mut fields = tabs.get(self.open_tab())?.fields.iter();
            fields.find(|field| is_role(&grid, field.id)).cloned()
        });
        let field = field.or(last).or_else(|| self.first_field());
        let locks = self.locks.borrow();
        let locked = locks.closed().filter(|field| is_role(&grid, *field));
        let targets = locked.flat_map(|field| locks::targets(&grid, field));
        let targets: Vec<_> = targets.collect();
        drop((grid, locks));
        if let Some(cell) = field.and_then(|field| field.cell()) {
            cells::credits::open_for(&self.cells, &window, cell, targets);
        }
    }

    /// Edit the pictures of this file.
    pub(super) fn pictures(&self, field: &Rc<Field>) {
        if !self.commit() {
            return;
        }
        field.main().grab_focus();
        if let (Some(cell), Some(window)) = (field.cell(), self.window()) {
            cells::pictures::open_for(&self.cells, &window, &[cell.record]);
        }
    }

    /// Edit the pictures of all files together.
    pub(super) fn all_pictures(&self) {
        let files: Vec<_> = {
            let grid = self.cells.grid();
            let rows = 0..grid.rows();
            rows.filter_map(|row| grid.record_at(row)).collect()
        };
        if let Some(window) = self.window() {
            cells::pictures::open_for(&self.cells, &window, &files);
        }
    }

    /// Number the tag that the user is at, if it is one for a number, or else the tracks.
    fn number(&self) {
        let is_number = |field: &Rc<Field>| {
            matches!(
                field.tag,
                Tag::DiscNumber | Tag::MovementNumber | Tag::TrackNumber
            )
        };
        let field = self.last_field().filter(is_number).map(|field| field.id);
        let field = field.or_else(|| {
            let grid = self.cells.grid();
            let columns = grid.source::<Records>()?.columns();
            columns.field(Column::Tag(Tag::TrackNumber))
        });
        let (Some(field), Some(window)) = (field, self.window()) else {
            return;
        };
        if !self.select(field, true) {
            return;
        }
        let scope = {
            let grid = self.cells.grid();
            tr!(
                // Translators: {title} is the name of a tag, such as Track number. {files} is a
                // text such as “3 files” or “3 subtracks”.
                "{title} · all {files}",
                title = grid.title(field),
                files = locks::files(&grid, grid.rows())
            )
        };
        auto_number(&self.cells, &window, &scope);
    }

    fn convert(&self, case: LetterCase) {
        let Some(field) = self.last_field() else {
            self.cells.report(tr!("Go to a tag first"));
            return;
        };
        if self.select(field.id, false) {
            self.cells.run_bulk(|grid| grid.convert_case(case));
        }
    }

    /// Open what the button beside a value is for.
    pub(super) fn open_more(&self, field: &Rc<Field>) {
        if !self.commit() {
            return;
        }
        field.main().grab_focus();
        let (Some(cell), Some(window), Some((button, more))) =
            (field.cell(), self.window(), &field.more)
        else {
            return;
        };
        match more {
            More::Tap => {
                let songs = self.songs(cell);
                tempo::tap(&window, &self.cells, cell.record, &songs[1..]);
            }
            More::Split | More::Values => {
                let mut cells = self.targets(cell);
                if *more == More::Values {
                    cells::values::open_for(&self.cells, &window, cell, cells);
                } else {
                    split_cell(&self.cells, &window, cell, cells.split_off(1));
                }
            }
            More::Choices => {
                if !self.select(field.id, false) {
                    return;
                }
                let at = self.cells.grid().position(cell);
                let Some(at) = at else { return };
                let popup = gtk::Popover::new();
                popup.set_parent(button);
                popup.connect_closed(|popup| {
                    let popup = popup.clone();
                    // GTK still has to give the focus back.
                    crate::ui::soon(move || popup.unparent());
                });
                if !Choices::show(&self.cells, &popup, at, window.height()) {
                    popup.unparent();
                    window.error_bell();
                }
            }
        }
    }

    /// This cell, and after it those of the other files if its tag is locked.
    fn targets(&self, cell: CellId) -> Vec<CellId> {
        let mut cells = vec![cell];
        if self.locks.borrow().is_closed(cell.field) {
            let targets = locks::targets(&self.cells.grid(), cell.field);
            cells.extend(targets.into_iter().filter(|other| *other != cell));
        }
        cells
    }

    /// The same, but the songs.
    fn songs(&self, cell: CellId) -> Vec<RecordId> {
        let cells = self.targets(cell).into_iter();
        cells.map(|cell| cell.record).collect()
    }

    /// Calculate the tempo of the song, or of each one if the tag is locked. They have their own
    /// values then, which opens the lock.
    pub(super) fn calculate_tempo(&self, field: &Rc<Field>) {
        if !self.commit() {
            return;
        }
        field.main().grab_focus();
        if let (Some(cell), Some(window)) = (field.cell(), self.window()) {
            tempo::calculate(&window, &self.cells, self.songs(cell));
        }
    }

    pub(super) fn scale_tempo(&self, field: &Rc<Field>, double: bool) {
        if self.commit()
            && let Some(cell) = field.cell()
        {
            let songs = self.songs(cell);
            self.cells.run_bulk(|grid| bpm::scale(grid, &songs, double));
        }
    }

    /// Have a subtrack without the value that it would have from its recording.
    pub(super) fn keep_empty(&self, field: &Rc<Field>) {
        field.restore();
        if !self.commit() {
            return;
        }
        if self.locks.borrow().is_closed(field.id) {
            let targets = locks::targets(&self.cells.grid(), field.id);
            self.cells.run_bulk(|grid| grid.empty(&targets));
        } else if self.select(field.id, false) {
            self.cells.run_bulk(Grid::keep_empty_selected);
        }
    }

    /// Close or open the lock of a tag. Closing it gives all files the value of this one.
    pub(super) fn toggle_lock(&self, field: &Rc<Field>) {
        if self.commit()
            && let Some(cell) = field.cell()
        {
            let is_closed = self.locks.borrow().is_closed(field.id);
            if is_closed {
                self.locks.borrow_mut().open(field.id);
                self.cells.report("");
            } else if self.can_lock() && self.cells.grid().editable(cell) {
                self.share(cell);
            }
        }
        self.show_form();
    }

    fn share(&self, cell: CellId) {
        let mut others = locks::targets(&self.cells.grid(), cell.field);
        others.retain(|other| *other != cell);
        let changed = values::share(&mut self.cells.grid_mut(), cell, &others);
        self.shared(cell, changed);
    }

    /// Close the lock of a tag of which all files were given the value of this cell, and say what
    /// that did.
    pub(super) fn shared(&self, cell: CellId, changed: usize) {
        let grid = self.cells.grid();
        self.locks.borrow_mut().close(&grid, cell);
        let title = grid.title(cell.field);
        let changed = u32::try_from(changed).unwrap_or(u32::MAX);
        let files = locks::files(&grid, changed);
        let message = match (changed, locks::exceptions(&grid, cell)) {
            // Translators: {title} is the name of a tag.
            (0, None) => tr!("{title} is the same in all files", title),
            // Translators: {title} is the name of a tag, {files} a text such as “3 files”.
            (_, None) => tr!("{title} changed: {files}", title, files),
            // Translators: {title} is the name of a tag, {others} are the names of files.
            (0, Some(others)) => tr!("{title} not changed: {others}", title, others),
            (_, Some(others)) => tr!(
                // Translators: {title} is the name of a tag, {files} a text such as “3 files”, and
                // {others} are the names of other files.
                "{title} changed: {files} · Not changed: {others}",
                title,
                files,
                others
            ),
        };
        drop(grid);
        self.cells.report(message);
    }
}
