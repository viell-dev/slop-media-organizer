//! The tag wizard: a form for one file at a time, with nearly all of its tags. A locked tag has the
//! same value in all files.

mod commands;
mod field;
mod files;
mod form;
mod locks;
mod pictures;
mod template;

use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::BTreeSet,
    path::PathBuf,
    rc::{Rc, Weak},
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    folder::{Column, Records, values},
    grid::{CellId, FieldId, Grid, Position, RecordId, Select, Source as _},
    tags, tr,
};

use self::{
    field::{Field, Input, State, Typed},
    files::Files,
    form::Tab,
    locks::Locks,
    template::Templates,
};
use super::{
    cells::{Cells, LyricsText},
    custom_tags::CustomTags,
    editor::{self, Editor, File, Front, Versions},
    frame::Frame,
    icons::Icon,
    library::{Paths, printable},
    settings::Settings,
    soon, template_file,
};

/// Why a text is not entered.
fn too_long() -> &'static str {
    tr!(
        // Translators: Edit Tags is the name of a window.
        "The text is too long to enter here, and its end may be missing. Paste it into the table \
         of Edit Tags instead"
    )
}

struct Wizard {
    cells: Cells,
    header: Header,
    files: Rc<Files>,
    notebook: gtk::Notebook,
    templates: RefCell<Templates>,
    template: gtk::DropDown,
    /// Whether the names of the templates are being listed, when a choice is not the user's.
    listing: Cell<bool>,
    tabs: RefCell<Rc<[Rc<Tab>]>>,
    locks: RefCell<Locks>,
    /// The tags that the last tab has, as they are in no other.
    others: RefCell<BTreeSet<FieldId>>,
    /// Whether all files have been read.
    loaded: Cell<bool>,
    /// The tag that the user was at last.
    focused: Cell<Option<FieldId>>,
    this: Weak<Self>,
}

/// What is above the tabs: which file they are for, and the way to the others.
struct Header {
    row: gtk::Box,
    previous: gtk::Button,
    next: gtk::Button,
    place: gtk::Label,
    name: gtk::Label,
    details: gtk::Label,
}

/// Open the wizard on `files`, in that order, in a modal window over `parent`. The arguments are those
/// of the [table](editor::open_dialog).
pub(super) fn open_dialog(
    parent: &gtk::Window,
    files: Vec<File>,
    paths: &Paths,
    custom_tags: &Rc<CustomTags>,
    settings: &Settings,
    connect: impl FnOnce(&Frame),
    closed: impl FnOnce(Versions) + 'static,
) -> gtk::Window {
    let cells = Cells::default();
    cells.replace(editor::empty_grid(&custom_tags.current()));
    let wizard = Wizard::new(&cells, paths.wizard.clone());
    let (buttons, more) = wizard.commands();
    let frame = Frame::new(&cells, &wizard.body(), &buttons, more);
    wizard.connect_keys(&frame.layout);
    let window = editor::window(parent, Icon::Wizard, tr!("Edit Tags (wizard)"), &frame);
    let front = Box::new(Rc::clone(&wizard));
    let own = paths.settings.clone();
    let editor = Editor::new(&window, &frame, front, custom_tags, settings, own);
    editor.start(&window, files, closed);
    connect(&frame);
    window.present();
    wizard.take_focus();
    window
}

impl Front for Rc<Wizard> {
    fn set_grid(&self, mut grid: Grid) {
        // Every tag has a column here, as commands work on those, and every song has a row.
        let fields = (0..grid.fields()).map(FieldId);
        let layout: Vec<_> = fields
            .map(|field| (field, !grid.read_only_field(field)))
            .collect();
        grid.start_with_layout(layout);
        let files = grid
            .source::<Records>()
            .map_or_else(Vec::new, Records::files);
        for file in files {
            grid.set_expanded(file, true);
        }
        self.loaded.set(false);
        self.others.take();
        self.locks.take();
        self.tabs.replace(Rc::new([]));
        self.cells.replace(grid);
        self.rebuild(true);
        self.show_form();
    }

    fn commit_edit(&self) -> bool {
        self.commit()
    }

    /// The message is left out, as the text can have arrived long ago.
    fn discard_pastes(&self, _message: Option<&str>) {
        self.forget_pastes();
    }

    fn show_files(&self, files: &[RecordId]) {
        if let Some(file) = files.first() {
            let row = self.cells.grid().row_of(*file);
            self.go_to(row);
        }
        self.take_focus();
    }

    /// All of them, as none is selected.
    fn chosen(&self) -> Vec<RecordId> {
        let grid = self.cells.grid();
        (0..grid.rows())
            .filter_map(|row| grid.record_at(row))
            .collect()
    }

    fn add_calculations(
        &self,
        editor: &Rc<Editor>,
        actions: &gio::SimpleActionGroup,
        menu: &gio::Menu,
    ) {
        editor.offer_tempos(actions, menu);
    }

    fn take_focus(&self) {
        self.go_on();
    }

    fn close(&self) {}
}

impl Wizard {
    fn new(cells: &Cells, settings: PathBuf) -> Rc<Self> {
        let template = gtk::DropDown::from_strings(&[]);
        template.set_tooltip_text(Some(tr!(
            "Which tabs there are, and which tags are in them"
        )));
        let edit = gtk::Button::builder()
            .label(tr!("E_dit"))
            .use_underline(true)
            .tooltip_text(tr!("Change the tabs, or have a template of your own"))
            .build();
        let wizard = Rc::new_cyclic(|this: &Weak<Self>| Self {
            cells: cells.clone(),
            header: Header::new(&template, &edit, this),
            files: Rc::new(Files::new(cells)),
            notebook: gtk::Notebook::builder()
                .scrollable(true)
                .show_border(false)
                .css_classes(["wizard-tabs"])
                .build(),
            templates: RefCell::new(Templates::load(settings)),
            template,
            listing: Cell::default(),
            tabs: RefCell::new(Rc::new([])),
            locks: RefCell::default(),
            others: RefCell::default(),
            loaded: Cell::default(),
            focused: Cell::default(),
            this: this.clone(),
        });
        wizard.list_templates();
        wizard.connect();
        let this = Rc::downgrade(&wizard);
        edit.connect_clicked(move |_| {
            if let Some(wizard) = this.upgrade() {
                wizard.edit_template();
            }
        });
        wizard
    }

    /// The list of files with the form beside it.
    fn body(&self) -> gtk::Box {
        let form = gtk::Box::new(gtk::Orientation::Vertical, 0);
        form.append(&self.header.row);
        form.append(&self.notebook);
        let panes = gtk::Paned::builder()
            .start_child(&self.files.widget)
            .end_child(&form)
            .resize_start_child(false)
            .shrink_start_child(false)
            .shrink_end_child(false)
            .position(230)
            .vexpand(true)
            .css_classes(["editor-table"])
            .build();
        let body = gtk::Box::new(gtk::Orientation::Vertical, 0);
        body.append(&panes);
        body
    }

    fn connect(&self) {
        let this = self.this.clone();
        self.cells.connect_changed(move || {
            if let Some(wizard) = this.upgrade() {
                wizard.show_form();
            }
        });
        for (button, step) in [(&self.header.previous, -1), (&self.header.next, 1)] {
            let this = self.this.clone();
            button.connect_clicked(move |_| {
                if let Some(wizard) = this.upgrade() {
                    wizard.step(step);
                }
            });
        }
        let this = self.this.clone();
        self.files.connect_chosen(move |row| {
            if let Some(wizard) = this.upgrade()
                && !wizard.go_to(row)
            {
                // The list is still about to select the other row.
                soon(move || wizard.files.show());
            }
        });
        // After a click on a file, the user goes on with the tag that they were at.
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let this = self.this.clone();
        click.connect_released(move |_, _, _, _| {
            let this = this.clone();
            soon(move || {
                if let Some(wizard) = this.upgrade() {
                    wizard.take_focus();
                }
            });
        });
        self.files.view.add_controller(click);
        // So it is with a click on a tab.
        let click = gtk::GestureClick::new();
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let this = self.this.clone();
        click.connect_pressed(move |_, _, _, y| {
            let this = this.clone();
            soon(move || {
                if let Some(wizard) = this.upgrade().filter(|wizard| wizard.is_on_tabs(y)) {
                    wizard.go_on();
                }
            });
        });
        self.notebook.add_controller(click);
        let this = self.this.clone();
        self.template.connect_selected_notify(move |_| {
            if let Some(wizard) = this.upgrade() {
                wizard.change_template();
            }
        });
    }

    /// Whether a place in the notebook is on the names of the tabs, which are above their contents.
    fn is_on_tabs(&self, y: f64) -> bool {
        let content = self.notebook.nth_page(self.notebook.current_page());
        let bounds = content.and_then(|content| content.compute_bounds(&self.notebook));
        bounds.is_some_and(|bounds| y < f64::from(bounds.y()))
    }

    fn window(&self) -> Option<gtk::Window> {
        self.notebook.root().and_downcast()
    }

    fn fields(&self) -> Vec<Rc<Field>> {
        let tabs = Rc::clone(&self.tabs.borrow());
        tabs.iter().flat_map(|tab| &tab.fields).cloned().collect()
    }

    /// The tab that is open.
    fn open_tab(&self) -> usize {
        self.notebook.current_page().unwrap_or_default() as usize
    }

    /// The tag that the user was at last, if it is in the open tab.
    fn last_field(&self) -> Option<Rc<Field>> {
        let tabs = Rc::clone(&self.tabs.borrow());
        let mut fields = tabs.get(self.open_tab())?.fields.iter();
        let last = self.focused.get()?;
        fields.find(|field| field.id == last).cloned()
    }

    fn first_field(&self) -> Option<Rc<Field>> {
        let tabs = Rc::clone(&self.tabs.borrow());
        tabs.get(self.open_tab())?.fields.first().cloned()
    }

    /// Go to the tag that the user was at last, or to the first one of the tab.
    fn go_on(&self) {
        if let Some(field) = self.last_field().or_else(|| self.first_field()) {
            field.focus();
        }
    }

    /// The tag with the keyboard focus.
    fn current_field(&self) -> Option<Rc<Field>> {
        let tabs = Rc::clone(&self.tabs.borrow());
        let mut fields = tabs.get(self.open_tab())?.fields.iter();
        fields.find(|field| field.has_focus()).cloned()
    }

    /// The cell that a field shows.
    fn cell(&self, field: FieldId) -> Option<CellId> {
        let grid = self.cells.grid();
        let record = grid.cell(grid.cursor()?).record;
        Some(CellId { record, field })
    }

    /// Whether a value can be shared.
    fn can_lock(&self) -> bool {
        self.loaded.get() && self.cells.grid().rows() > 1
    }

    /// Enter what is typed. It returns `false` if some of it is refused, which stays in its field then,
    /// and goes there. The status line has the reason.
    fn commit(&self) -> bool {
        let fields = self.fields();
        for field in &fields {
            field.finish_composing();
        }
        let refused = self.enter_typed(&fields);
        let Some(field) = refused else { return true };
        if let Some(window) = self.window() {
            window.error_bell();
        }
        self.open_at(&field);
        field.main().grab_focus();
        false
    }

    /// Enter what is typed in these fields, and return the first one with a text that is refused.
    fn enter_typed(&self, fields: &[Rc<Field>]) -> Option<Rc<Field>> {
        let mut refused = None;
        let mut has_typed = false;
        for field in fields {
            let Some(typed) = field.typed() else { continue };
            has_typed = true;
            let result = match typed {
                Typed::Text(text) => self.enter(field, &text),
                Typed::Cut => Err(too_long().to_owned()),
            };
            if let Err(reason) = result {
                self.cells.report(reason);
                refused.get_or_insert_with(|| Rc::clone(field));
            } else {
                field.set_entered();
            }
        }
        if has_typed {
            self.show_form();
        }
        refused
    }

    /// Enter a text for the current file, and for the others if the tag is locked.
    fn enter(&self, field: &Field, text: &str) -> Result<(), String> {
        let Some(cell) = field.cell() else {
            return Ok(());
        };
        let mut all = Vec::new();
        if self.locks.borrow().is_closed(field.id) {
            all = locks::targets(&self.cells.grid(), field.id);
        }
        let is_locked = !all.is_empty();
        let mut grid = self.cells.grid_mut();
        let (changed, refusal) = grid.refusals(|grid| {
            if is_locked && text.is_empty() {
                return Some(grid.empty(&all));
            }
            grid.in_one_step(|grid| {
                if !grid.edit(cell, text) {
                    return None;
                }
                all.retain(|other| *other != cell);
                Some(1 + values::share(grid, cell, &all))
            })
        });
        drop(grid);
        let Some(changed) = changed else {
            let reason = refusal.unwrap_or(tr!("This value can no longer be changed").into());
            return Err(reason.into_owned());
        };
        if is_locked {
            self.shared(cell, changed);
        } else {
            self.cells.report("");
        }
        Ok(())
    }

    fn step(&self, by: i32) {
        let row = self.cells.grid().cursor().map(|cursor| cursor.row);
        let row = row.and_then(|row| row.checked_add_signed(by));
        if let Some(row) = row.filter(|row| *row < self.cells.grid().rows()) {
            self.go_to(row);
        }
    }

    /// Show the file in this row, and return whether nothing keeps the user from leaving the one
    /// before.
    fn go_to(&self, row: u32) -> bool {
        if !self.commit() {
            return false;
        }
        let cursor = self.cells.grid().cursor();
        if let Some(cursor) = cursor.filter(|cursor| cursor.row != row) {
            self.forget_pastes();
            let at = Position { row, ..cursor };
            self.cells.grid_mut().select(at, Select::Replace);
            self.cells.report("");
            self.show_form();
        }
        true
    }

    /// Show the current file in the whole window.
    fn show_form(&self) {
        let grid = self.cells.grid();
        let done = grid
            .source::<Records>()
            .is_some_and(|records| records.progress().done());
        let was_loaded = self.loaded.replace(done);
        let found = self.find_others(&grid, done && !was_loaded);
        self.locks.borrow_mut().review(&grid);
        drop(grid);
        if found {
            let tabs = Rc::clone(&self.tabs.borrow());
            // Only this tab gets other fields.
            if let Some(rest) = tabs.last().filter(|tab| tab.page.tab.is_none()) {
                self.enter_typed(&rest.fields);
            }
            self.rebuild(true);
        }
        let grid = self.cells.grid();
        self.header.show(&grid);
        let can_lock = self.can_lock();
        let read = |field: &Field| {
            let record = grid.cell(grid.cursor()?).record;
            let is_closed = self.locks.borrow().is_closed(field.id);
            let cell = CellId {
                record,
                field: field.id,
            };
            Some(if field.has_pictures() {
                State::of_pictures(&grid, cell)
            } else {
                State::read(&grid, cell, can_lock.then_some(is_closed))
            })
        };
        let tabs = Rc::clone(&self.tabs.borrow());
        let states: Vec<Vec<_>> = tabs
            .iter()
            .map(|tab| tab.fields.iter().map(|field| read(field)).collect())
            .collect();
        // Widgets that change can call back, which may need to change the grid.
        drop(grid);
        for (tab, states) in tabs.iter().zip(states) {
            tab.set_changed(states.iter().flatten().any(State::is_changed));
            for (field, state) in tab.fields.iter().zip(states) {
                field.show(&state.unwrap_or_default());
            }
        }
        self.files.show();
    }

    /// Find tags for the last tab, all of them if the files were just `read`, and otherwise those
    /// that are new because of an edit. It returns whether there are any.
    fn find_others(&self, grid: &Grid, read: bool) -> bool {
        let mut others = self.others.borrow_mut();
        let before = others.len();
        if read {
            others.extend(self.templates.borrow().chosen().others(grid));
        }
        let tabs = self.tabs.borrow();
        let shown: BTreeSet<_> = tabs
            .iter()
            .flat_map(|tab| &tab.fields)
            .map(|field| field.id)
            .collect();
        let columns = grid.source::<Records>().map(Records::columns);
        let edited: BTreeSet<_> = grid.changes().map(|(cell, _)| cell.field).collect();
        let is_missing = |field: &FieldId| {
            let tag = columns.map(|columns| columns.get(*field));
            !shown.contains(field)
                && grid.available(*field)
                && matches!(tag, Some(Column::Tag(tag)) if tag.has_column())
        };
        others.extend(edited.into_iter().filter(is_missing));
        others.len() > before
    }

    /// Have text that the clipboard may still have to give go nowhere, as the fields are about to be
    /// for another file.
    fn forget_pastes(&self) {
        if self.fields().iter().any(|field| field.is_pasting()) {
            // GTK pastes it into the field that asked for it, whatever that shows by then.
            self.rebuild(false);
        }
    }

    /// Show the tabs of the chosen template, with the one open that has the same tag or name. To
    /// `keep` them is to leave the first ones as they are if they are the same, also what the user is
    /// typing in them.
    fn rebuild(&self, keep: bool) {
        let focused = self.current_field().map(|field| field.id);
        let before = Rc::clone(&self.tabs.borrow());
        let open = before.get(self.open_tab());
        let (tabs, kept): (Rc<[Rc<Tab>]>, _) = {
            let grid = self.cells.grid();
            let templates = self.templates.borrow();
            let pages = templates.chosen().pages(&grid, &self.others.borrow());
            let same = before.iter().zip(&pages);
            let same = same.take_while(|(tab, page)| keep && tab.page == **page);
            let mut tabs: Vec<_> = same.map(|(tab, _)| Rc::clone(tab)).collect();
            let kept = tabs.len();
            let new = pages.into_iter().skip(kept);
            tabs.extend(new.map(|page| Rc::new(Tab::new(page, &grid, grid.rows() > 1))));
            (tabs.into(), kept)
        };
        let with = |id: Option<FieldId>| {
            let has = |tab: &Rc<Tab>| tab.fields.iter().any(|field| Some(field.id) == id);
            tabs.iter().position(has)
        };
        let place = with(focused);
        let place = place.or_else(|| {
            let open = &open?.page.tab;
            tabs.iter().position(|tab| tab.page.tab == *open)
        });
        let place = place.or_else(|| with(self.focused.get()));
        for _ in kept..self.notebook.n_pages() as usize {
            self.notebook.remove_page(None);
        }
        for tab in &tabs[kept..] {
            for field in &tab.fields {
                self.connect_field(field);
            }
            if let Some(credits) = &tab.credits {
                let this = self.this.clone();
                credits.connect_clicked(move |_| {
                    if let Some(wizard) = this.upgrade() {
                        wizard.run(Self::credits);
                    }
                });
            }
            self.notebook.append_page(&tab.content, Some(&tab.label));
        }
        self.tabs.replace(tabs);
        let place = place.and_then(|place| u32::try_from(place).ok());
        self.notebook
            .set_current_page(Some(place.unwrap_or_default()));
        let single = self.cells.grid().rows() <= 1;
        self.files.widget.set_visible(!single);
        self.header.set_single(single);
        // Removing a page can have moved the focus to another one.
        if let Some(focused) = focused
            && self.current_field().map(|field| field.id) != Some(focused)
        {
            self.focused.set(Some(focused));
            self.go_on();
        }
    }

    fn list_templates(&self) {
        let templates = self.templates.borrow();
        self.listing.set(true);
        let names = gtk::StringList::new(&templates.names());
        self.template.set_model(Some(&names));
        let chosen = u32::try_from(templates.index()).unwrap_or_default();
        self.template.set_selected(chosen);
        self.listing.set(false);
    }

    fn change_template(&self) {
        let chosen = self.template.selected() as usize;
        let before = self.templates.borrow().index();
        // Going back below has GTK announce the choice a second time.
        if self.listing.get() || chosen == before {
            return;
        }
        if !self.commit() {
            let before = u32::try_from(before).unwrap_or_default();
            self.template.set_selected(before);
            return;
        }
        let kept = self.templates.borrow_mut().choose(chosen);
        self.use_template();
        if let Err(error) = kept {
            self.cells.report(tr!(
                "The choice of the template could not be saved: {error}",
                error
            ));
        }
    }

    /// Show the tabs of the chosen template with what the files have.
    fn use_template(&self) {
        if self.loaded.get() {
            let others = self.templates.borrow().chosen().others(&self.cells.grid());
            self.others.replace(others);
        }
        self.rebuild(true);
        self.show_form();
    }

    fn export_template(&self) {
        let Some(window) = self.window() else { return };
        let grid = self.cells.grid();
        let Some(records) = grid.source::<Records>() else {
            return;
        };
        let list = self.templates.borrow();
        template_file::export(
            window,
            list.name().into(),
            list.export(records.columns().custom()),
        );
    }

    fn import_template(&self) {
        let Some(window) = self.window() else { return };
        let this = self.this.clone();
        template_file::import(window, move |text| {
            let Some(wizard) = this.upgrade() else {
                return Ok(None);
            };
            if !wizard.commit() {
                return Ok(None);
            }
            let note = {
                let grid = wizard.cells.grid();
                let Some(records) = grid.source::<Records>() else {
                    return Ok(None);
                };
                wizard
                    .templates
                    .borrow_mut()
                    .import(text, records.columns().custom())?
            };
            wizard.list_templates();
            wizard.use_template();
            Ok(note)
        });
    }

    /// Change the chosen template, or a copy of one that comes with the app.
    fn edit_template(&self) {
        if !self.commit() {
            return;
        }
        let Some(window) = self.window() else { return };
        let asked = {
            let templates = self.templates.borrow();
            let is_own = templates.is_own();
            template::Asked {
                name: if is_own {
                    templates.name().to_owned()
                } else {
                    templates.free_name()
                },
                template: templates.chosen().clone(),
                is_own,
                others: templates.others(),
            }
        };
        let grid = self.cells.grid();
        let Some(columns) = grid.source::<Records>().map(Records::columns) else {
            return;
        };
        let this = self.this.clone();
        template::edit(&window, columns, asked, move |done| {
            let Some(wizard) = this.upgrade() else {
                return Ok(());
            };
            let mut templates = wizard.templates.borrow_mut();
            match done {
                template::Done::Replace(name, template) => templates.save(&name, template, true),
                template::Done::Add(name, template) => templates.save(&name, template, false),
                template::Done::Delete => templates.delete(),
            }?;
            drop(templates);
            wizard.list_templates();
            wizard.use_template();
            Ok(())
        });
    }

    /// Open the tab that has this field.
    fn open_at(&self, field: &Rc<Field>) {
        let tabs = Rc::clone(&self.tabs.borrow());
        let has = |tab: &Rc<Tab>| tab.fields.iter().any(|other| Rc::ptr_eq(other, field));
        let place = tabs.iter().position(has);
        if let Some(place) = place.and_then(|place| u32::try_from(place).ok()) {
            self.notebook.set_current_page(Some(place));
        }
    }

    fn connect_field(&self, field: &Rc<Field>) {
        let focus = gtk::EventControllerFocus::new();
        let (this, id) = (self.this.clone(), field.id);
        focus.connect_enter(move |_| {
            if let Some(wizard) = this.upgrade() {
                wizard.focused.set(Some(id));
            }
        });
        let this = self.this.clone();
        focus.connect_leave(move |_| {
            let this = this.clone();
            // GTK is still walking the focus chain during this signal.
            soon(move || {
                // Going to another window is no reason to enter what is typed.
                let wizard = this.upgrade();
                let wizard = wizard.filter(|wizard| wizard.window().is_some_and(|w| w.is_active()));
                if let Some(wizard) = wizard {
                    wizard.enter_typed(&wizard.fields());
                }
            });
        });
        field.main().add_controller(focus);
        self.connect_input(field);
        let on = |run| self.on(field, run);
        if let Some((button, _)) = &field.more {
            let open = on(Self::open_more);
            button.connect_clicked(move |_| open());
        }
        let keep = on(Self::keep_empty);
        field.empty.connect_activate(move |_, _| keep());
        if let Some(tempo) = &field.tempo {
            let calculate = on(Self::calculate_tempo);
            tempo.calculate.connect_clicked(move |_| calculate());
            let calculate = on(Self::calculate_tempo);
            let commands = &tempo.commands;
            commands[0].connect_activate(move |_, _| calculate());
            let halve = on(|wizard, field| wizard.scale_tempo(field, false));
            commands[1].connect_activate(move |_, _| halve());
            let double = on(|wizard, field| wizard.scale_tempo(field, true));
            commands[2].connect_activate(move |_, _| double());
        }
        let toggle = on(Self::toggle_lock);
        field.lock.connect_toggled(move |_| toggle());
        let (this, id) = (self.this.clone(), field.id);
        let of_lock = Rc::downgrade(field);
        field
            .lock
            .connect_query_tooltip(move |_, _, _, _, tooltip| {
                let Some(wizard) = this.upgrade() else {
                    return false;
                };
                let Some(cell) = wizard.cell(id) else {
                    return false;
                };
                let closed = wizard.locks.borrow().is_closed(id);
                let typed = of_lock.upgrade().and_then(|field| field.typed());
                let typed = match &typed {
                    Some(Typed::Text(text)) => Some(&**text),
                    Some(Typed::Cut) | None => None,
                };
                let grid = wizard.cells.grid();
                tooltip.set_text(Some(&locks::explain(&grid, cell, typed, closed)));
                true
            });
    }

    /// Something that the user does at a field, unless the form is being filled.
    fn on(&self, field: &Rc<Field>, run: fn(&Self, &Rc<Field>)) -> impl Fn() + 'static {
        let (this, field) = (self.this.clone(), Rc::downgrade(field));
        move || {
            if let (Some(wizard), Some(field)) = (this.upgrade(), field.upgrade())
                && !field.is_filling()
            {
                run(&wizard, &field);
            }
        }
    }

    fn connect_input(&self, field: &Rc<Field>) {
        let on = |run| self.on(field, run);
        let enter = on(|wizard, _| {
            wizard.commit();
        });
        match &field.input {
            Input::Line(entry) | Input::Stars(entry, _) => {
                let next = on(|wizard, field| {
                    if wizard.commit() {
                        wizard.go_on_from(field);
                    }
                });
                entry.connect_activate(move |_| next());
            }
            Input::Heart(button) => {
                button.connect_toggled(move |_| enter());
            }
            Input::Check(button) => {
                button.connect_toggled(move |_| enter());
            }
            Input::Lines(_) => {}
            Input::Lyrics(text) => self.connect_lyrics(field, text),
            Input::Pictures(line) => {
                let edit = on(Self::pictures);
                line.edit.connect_clicked(move |_| edit());
                let edit = on(|wizard, _| wizard.run(Self::all_pictures));
                line.all.connect_clicked(move |_| edit());
            }
        }
        if let Input::Stars(_, stars) = &field.input {
            let (this, field) = (self.this.clone(), Rc::downgrade(field));
            stars.connect_rated(move |halves| {
                if let (Some(wizard), Some(field)) = (this.upgrade(), field.upgrade()) {
                    field.set_text(&field::stars(halves));
                    wizard.commit();
                }
            });
        }
    }

    fn connect_lyrics(&self, field: &Rc<Field>, text: &LyricsText) {
        // What the buttons do with the text is entered right away.
        let on = |button: &gtk::Button, run: fn(Rc<Self>, Rc<Field>)| {
            let (this, field) = (self.this.clone(), Rc::downgrade(field));
            button.connect_clicked(move |_| {
                if let (Some(wizard), Some(field)) = (this.upgrade(), field.upgrade()) {
                    run(wizard, field);
                }
            });
        };
        on(&text.remove, |wizard, field| {
            if let Input::Lyrics(text) = &field.input {
                text.remove_times();
                wizard.commit();
            }
        });
        on(&text.from_file, |wizard, field| {
            glib::spawn_future_local(async move {
                let Input::Lyrics(text) = &field.input else {
                    return;
                };
                let (Some(window), Some(cell)) = (wizard.window(), field.cell()) else {
                    return;
                };
                let song = {
                    let grid = wizard.cells.grid();
                    let records = grid.source::<Records>();
                    records.map(|records| records.path(cell.record))
                };
                // The user can have gone to another file by then.
                if let Some(chosen) = text.choose(&window, song).await
                    && field.cell() == Some(cell)
                {
                    text.replace(&chosen);
                    wizard.commit();
                }
            });
        });
        let field = Rc::downgrade(field);
        text.view.buffer().connect_changed(move |_| {
            if let Some(field) = field.upgrade()
                && let Input::Lyrics(text) = &field.input
            {
                text.update();
            }
        });
    }

    /// Go to the field after this one in its tab.
    fn go_on_from(&self, field: &Rc<Field>) {
        let tabs = Rc::clone(&self.tabs.borrow());
        let Some(tab) = tabs.get(self.open_tab()) else {
            return;
        };
        let place = tab.fields.iter().position(|other| Rc::ptr_eq(other, field));
        if let Some(next) = place.and_then(|place| tab.fields.get(place + 1)) {
            next.focus();
        }
    }
}

impl Header {
    fn new(template: &gtk::DropDown, edit: &gtk::Button, this: &Weak<Wizard>) -> Self {
        let run = |action: fn(&Wizard)| {
            let this = this.clone();
            move || {
                if let Some(wizard) = this.upgrade() {
                    action(&wizard);
                }
            }
        };
        let edit = template_file::buttons(
            edit,
            run(Wizard::export_template),
            run(Wizard::import_template),
        );
        let button = |label, tip| {
            gtk::Button::builder()
                .label(label)
                .use_underline(true)
                .tooltip_text(tip)
                .focus_on_click(false)
                .build()
        };
        let previous = button(
            tr!("_Previous"),
            // Translators: Alt+P is the underlined letter of _Previous.
            tr!("Go to the file before (Alt+P or Page Up)"),
        );
        let next = button(
            tr!("_Next"),
            // Translators: Alt+N is the underlined letter of _Next.
            tr!("Go to the next file (Alt+N or Page Down)"),
        );
        let place = gtk::Label::builder().css_classes(["heading"]).build();
        let name = gtk::Label::builder().xalign(0.0).build();
        super::dialog::shorten(&name);
        name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        let details = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["dim-label"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        let label = gtk::Label::builder()
            .label(tr!("_Template"))
            .use_underline(true)
            .mnemonic_widget(template)
            .css_classes(["dim-label"])
            .build();
        let row = gtk::Box::builder()
            .spacing(8)
            .css_classes(["wizard-header"])
            .build();
        for widget in [
            previous.upcast_ref::<gtk::Widget>(),
            next.upcast_ref(),
            place.upcast_ref(),
            name.upcast_ref(),
            details.upcast_ref(),
            label.upcast_ref(),
            template.upcast_ref(),
            edit.upcast_ref(),
        ] {
            row.append(widget);
        }
        Self {
            row,
            previous,
            next,
            place,
            name,
            details,
        }
    }

    /// Hide what is only for several files.
    fn set_single(&self, single: bool) {
        for widget in [&self.previous, &self.next] {
            widget.set_visible(!single);
        }
        self.place.set_visible(!single);
    }

    fn show(&self, grid: &Grid) {
        let Some((cursor, records)) = grid.cursor().zip(grid.source::<Records>()) else {
            return;
        };
        let (row, rows) = (cursor.row, grid.rows());
        self.previous.set_sensitive(row > 0);
        self.next.set_sensitive(row + 1 < rows);
        self.place.set_text(&tr!(
            // Translators: The place of the current file among all files.
            "{place} of {count}",
            place = row + 1,
            count = rows
        ));
        let record = grid.cell(cursor).record;
        let text = |column| {
            let field = records.columns().field(column)?;
            let text = grid.value(CellId { record, field });
            (!text.is_empty()).then(|| text.into_owned())
        };
        self.name
            .set_text(&printable(&text(Column::FileName).unwrap_or_default()));
        let title = records.columns().field(Column::Tag(tags::Field::Title));
        // The number of a subtrack, also if it has a title.
        let song = title.and_then(|title| records.stand_in(record, title));
        let columns = [Column::Format, Column::Duration, Column::SampleRate];
        let details = if records.progress().done() && records.metadata(record).is_none() {
            tr!("This file could not be read").to_owned()
        } else {
            let song = song.map(Cow::into_owned).into_iter();
            let details: Vec<_> = song.chain(columns.into_iter().filter_map(text)).collect();
            details.join(" · ")
        };
        self.details.set_text(&details);
    }
}
