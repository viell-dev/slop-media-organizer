//! The pictures of one or more files: adding and removing them, what they show, and saving them as files
//! of their own.

mod adding;
mod reading;
mod row;
#[cfg(test)]
pub(in crate::ui) mod tests;

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
};

use gtk::{accessible::Property, gdk, gio, glib, prelude::*};
use media_organizer::{
    folder::pictures::{Chosen, Fate, Found, Outcome, Pictures, Shown, Source},
    grid::{CellId, FieldId, RecordId},
    tags::{
        Field,
        pictures::{DESCRIPTION, Digest, Encoding, Kind, Picture},
    },
    tr, tr_in,
};

use super::{Cells, split::songs};
use crate::ui::{dialog, icons::Icon, key_file, picture, picture::Preview};
use adding::New;
use reading::Reading;
use row::Row;

/// Edit the pictures of all files with a selected cell.
pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window) {
    let files = cells.grid().touched_records();
    show(cells, parent, &files);
}

/// Edit the pictures of these files.
pub(in crate::ui) fn open_for(cells: &Cells, parent: &gtk::Window, files: &[RecordId]) {
    show(cells, parent, files);
}

fn show(cells: &Cells, parent: &gtk::Window, files: &[RecordId]) -> Option<Rc<Dialog>> {
    let grid = cells.grid();
    let chosen = Chosen::new(&grid, files);
    let chosen = match chosen {
        Ok(chosen) => chosen,
        Err(reason) => {
            drop(grid);
            parent.error_bell();
            cells.report(reason);
            return None;
        }
    };
    let title = songs(&grid, named(chosen.files[0]), chosen.files.len());
    let reading = Reading::start(&grid, &chosen);
    drop(grid);
    cells.report("");
    let title = tr!(
        // Translators: {songs} is “Song title” in quotes, or a number such as “3 Files”.
        "Edit Pictures of {songs}",
        songs = title
    );
    let (window, content) = dialog::titled(parent, Icon::Picture, &title, 620);
    dialog::set_height(&window, 560);
    let dialog = Dialog::new(cells, &window, &content);
    window.present();
    glib::spawn_future_local(glib::clone!(
        #[weak]
        dialog,
        async move {
            let show = |text: &str| dialog.message.set_text(text);
            let is_open = || {
                dialog
                    .window
                    .upgrade()
                    .is_some_and(|window| window.is_visible())
            };
            if let Some((found, previews)) = reading.finish(show, is_open).await {
                dialog.previews.replace(previews);
                dialog.fill(chosen, found).await;
            }
        }
    ));
    let keep = RefCell::new(Some(Rc::clone(&dialog)));
    window.connect_close_request(move |_| {
        keep.take();
        glib::Propagation::Proceed
    });
    Some(dialog)
}

/// A cell that gives the name of its song.
fn named(record: RecordId) -> CellId {
    CellId {
        record,
        field: FieldId(0),
    }
}

struct Dialog {
    cells: glib::WeakRef<Cells>,
    /// Which grid this is about.
    generation: u64,
    window: glib::WeakRef<gtk::Window>,
    /// Once the files are read.
    pictures: RefCell<Option<Pictures>>,
    /// What they do to the files now.
    outcome: RefCell<Outcome>,
    previews: RefCell<HashMap<Digest, Preview>>,
    /// Everything that changes the pictures. While some are being read, the user can only cancel.
    editing: gtk::Box,
    damage: Damage,
    list: gtk::ListBox,
    /// Takes picture files on the list, once there are files that can have them.
    drops: gtk::DropTarget,
    /// What the list has now, in its order.
    rows: RefCell<Vec<Row>>,
    /// The row that the fields below the list are about.
    described: Cell<Option<usize>>,
    buttons: Buttons,
    replaces: gtk::CheckButton,
    kind: gtk::DropDown,
    description: gtk::Entry,
    message: gtk::Label,
    apply: gtk::Button,
    /// Whether the widgets change without the user.
    is_updating: Cell<bool>,
}

/// The line about pictures that Windows has damaged, which is only there for files with some.
struct Damage {
    line: gtk::Box,
    text: gtk::Label,
    repair: gtk::Button,
}

impl Damage {
    fn new(content: &gtk::Box) -> Self {
        let text = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .build();
        let repair = gtk::Button::builder()
            .label(tr!("Repa_ir All"))
            .use_underline(true)
            .tooltip_text(tr!(
                "Store the pictures and their descriptions as they were before"
            ))
            .valign(gtk::Align::Center)
            .build();
        let line = gtk::Box::builder().spacing(12).visible(false).build();
        line.append(&text);
        line.append(&repair);
        content.append(&line);
        Self { line, text, repair }
    }

    fn show(&self, text: Option<&str>, can_repair: bool) {
        self.line.set_visible(text.is_some());
        self.text.set_text(text.unwrap_or_default());
        self.repair.set_sensitive(can_repair);
    }
}

struct Buttons {
    add: gtk::Button,
    paste: gtk::Button,
    replace: gtk::Button,
    remove: gtk::Button,
    open: gtk::Button,
    save: gtk::Button,
}

impl Buttons {
    fn new(content: &gtk::Box) -> Self {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let button = |label, tip| {
            let button = gtk::Button::builder()
                .label(label)
                .use_underline(true)
                .tooltip_text(tip)
                .sensitive(false)
                .build();
            row.append(&button);
            button
        };
        let add = button(tr!("_Add"), tr!("Give all of these files another picture"));
        let paste = button(
            tr!("Past_e"),
            tr!("Add the picture or the picture files on the clipboard (Ctrl+V)"),
        );
        let replace = button(
            tr!("Re_place"),
            tr!("Take another picture in place of this one"),
        );
        let remove = button(
            tr!("_Remove"),
            tr!("Take the selected pictures out of the files"),
        );
        row.append(&gtk::Box::builder().hexpand(true).build());
        let open = button(tr!("_Open"), tr!("Show the picture in the image viewer"));
        let save = button(
            tr!("_Save As"),
            tr!("Write the picture to a file of its own"),
        );
        content.append(&row);
        Self {
            add,
            paste,
            replace,
            remove,
            open,
            save,
        }
    }
}

impl Dialog {
    fn new(cells: &Cells, window: &gtk::Window, content: &gtk::Box) -> Rc<Self> {
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Multiple)
            // A click would keep the other rows selected.
            .activate_on_single_click(false)
            .show_separators(true)
            .build();
        list.update_property(&[Property::Label(Field::Pictures.display_name())]);
        let editing = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(content.spacing())
            .build();
        let damage = Damage::new(&editing);
        let scrolled = dialog::scrolled(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(190)
            .vexpand(true)
            .has_frame(true)
            .build();
        editing.append(&scrolled);
        let buttons = Buttons::new(&editing);
        let replaces =
            gtk::CheckButton::with_mnemonic(tr!("Replace the _front covers that the files have"));
        replaces.set_active(true);
        replaces.set_sensitive(false);
        editing.append(&replaces);
        let kinds: Vec<_> = Kind::all().map(Kind::title).collect();
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        let kind = gtk::DropDown::from_strings(&kinds);
        let description = gtk::Entry::builder()
            .hexpand(true)
            .activates_default(true)
            .build();
        let fields = gtk::Grid::builder()
            .column_spacing(12)
            .row_spacing(6)
            .build();
        let widgets: [(_, &gtk::Widget); 2] = [
            // Translators: What a picture shows, such as the front cover.
            (tr_in!("picture", "_Type"), kind.upcast_ref()),
            (tr!("_Description"), description.upcast_ref()),
        ];
        for (row, (name, widget)) in (0..).zip(widgets) {
            let name = gtk::Label::builder()
                .label(name)
                .use_underline(true)
                .mnemonic_widget(widget)
                .xalign(0.0)
                .build();
            fields.attach(&name, 0, row, 1, 1);
            fields.attach(widget, 1, row, 1, 1);
        }
        editing.append(&fields);
        content.append(&editing);
        let dialog = Rc::new(Self {
            cells: cells.downgrade(),
            generation: cells.generation(),
            window: window.downgrade(),
            pictures: RefCell::default(),
            outcome: RefCell::default(),
            previews: RefCell::default(),
            editing,
            damage,
            list,
            drops: gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY),
            rows: RefCell::default(),
            described: Cell::default(),
            buttons,
            replaces,
            kind,
            description,
            message: gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .width_chars(50)
                .max_width_chars(60)
                .build(),
            apply: gtk::Button::with_mnemonic(tr!("_Apply")),
            is_updating: Cell::default(),
        });
        content.append(&dialog.message);
        dialog::buttons(window, content, &dialog.apply);
        dialog.connect();
        dialog.show_selected(&[]);
        dialog.set_busy(true);
        dialog
    }

    fn set_busy(&self, is_busy: bool) {
        self.editing.set_sensitive(!is_busy);
        if is_busy {
            self.apply.set_sensitive(false);
        }
    }

    fn connect(self: &Rc<Self>) {
        self.list.connect_selected_rows_changed(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |_| {
                if !dialog.is_updating.replace(true) {
                    let (pictures, outcome) = (dialog.pictures.borrow(), dialog.outcome.borrow());
                    let shown = pictures.iter().flat_map(|pictures| pictures.rows(&outcome));
                    dialog.show_selected(&shown.collect::<Vec<_>>());
                    dialog.is_updating.set(false);
                }
            }
        ));
        self.replaces.connect_toggled(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |check| dialog.changed(|pictures| pictures.set_replaces(check.is_active()))
        ));
        let describe = glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move || {
                let chosen = Kind::all().nth(dialog.kind.selected() as usize);
                let text = dialog.description.text();
                if let (Some(kind), Some(row)) = (chosen, dialog.described.get()) {
                    dialog.changed(|pictures| pictures.describe(row, kind, &text));
                }
            }
        );
        self.kind.connect_selected_notify({
            let describe = describe.clone();
            move |_| describe()
        });
        self.description.connect_changed(move |_| describe());
        self.buttons.remove.connect_clicked(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |_| dialog.remove()
        ));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                let deletes = matches!(key, gdk::Key::Delete | gdk::Key::KP_Delete);
                if deletes && dialog.buttons.remove.is_sensitive() {
                    dialog.remove();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        self.list.add_controller(keys);
        self.damage.repair.connect_clicked(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |_| {
                dialog.changed(Pictures::repair);
                dialog.apply.grab_focus();
            }
        ));
        self.connect_new();
        let run = |button: &gtk::Button, command: Command| {
            button.connect_clicked(glib::clone!(
                #[weak(rename_to = dialog)]
                self,
                move |_| {
                    glib::spawn_future_local(Rc::clone(&dialog).run(command));
                }
            ));
        };
        run(&self.buttons.add, Command::Add);
        run(&self.buttons.replace, Command::Replace);
        run(&self.buttons.open, Command::Open);
        run(&self.buttons.save, Command::Save);
        self.apply.connect_clicked(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |_| dialog.apply()
        ));
    }

    fn apply(&self) {
        if let Some(cells) = self.current()
            && let Some(pictures) = &*self.pictures.borrow()
        {
            cells.run_bulk(|grid| pictures.apply(grid));
        }
        if let Some(window) = self.window.upgrade() {
            window.close();
        }
    }

    /// The cells, unless they have other files by now.
    fn current(&self) -> Option<Cells> {
        let cells = self.cells.upgrade()?;
        (cells.generation() == self.generation).then_some(cells)
    }

    /// Show the pictures of the files.
    async fn fill(&self, chosen: Chosen, found: Vec<Result<Found, &'static str>>) {
        let Some(cells) = self.current() else {
            return;
        };
        let pictures = Pictures::new(&cells.grid(), chosen, found);
        let any = pictures.can_add();
        self.pictures.replace(Some(pictures));
        let empty = if any {
            tr!("There are no pictures. Drop picture files here, or press Ctrl+V.")
        } else {
            tr!("There are no pictures")
        };
        let empty = gtk::Label::builder()
            .label(empty)
            .css_classes(["dim-label"])
            .margin_top(24)
            .margin_bottom(24)
            .build();
        self.list.set_placeholder(Some(&empty));
        self.update(None);
        // Those of an earlier edit are not in the files yet.
        let new: Vec<_> = {
            let (pictures, outcome) = (self.pictures.borrow(), self.outcome.borrow());
            let shown = pictures.iter().flat_map(|pictures| pictures.rows(&outcome));
            let new = shown.filter(|shown| shown.picture.is_new());
            new.map(|shown| shown.picture.clone()).collect()
        };
        if !new.is_empty() {
            let look = move |picture: &Picture| {
                let preview = Preview::of(picture.bytes()?)?;
                Some((picture.digest(), preview))
            };
            let looked = gio::spawn_blocking(move || new.iter().filter_map(look).collect());
            let looked: Vec<_> = looked.await.expect("looking at pictures does not panic");
            self.previews.borrow_mut().extend(looked);
        }
        self.set_busy(false);
        self.update(None);
        self.buttons.add.set_sensitive(any);
        self.buttons.paste.set_sensitive(any);
        if any {
            self.list.add_controller(self.drops.clone());
        }
        let has_focus = self.list.row_at_index(0).inspect(|row| {
            self.list.select_row(Some(row));
        });
        match has_focus {
            Some(row) => row.grab_focus(),
            None => self.buttons.add.grab_focus(),
        };
    }

    /// Change the pictures as the user wants, and show what that does.
    fn changed(&self, change: impl FnOnce(&mut Pictures)) {
        if self.is_updating.get() {
            return;
        }
        if let Some(pictures) = &mut *self.pictures.borrow_mut() {
            change(pictures);
        }
        self.update(None);
    }

    /// The numbers of the selected rows.
    fn selected(&self) -> Vec<usize> {
        let rows = self.rows.borrow();
        let selected = self.list.selected_rows().into_iter();
        let places = selected.filter_map(|row| usize::try_from(row.index()).ok());
        places
            .filter_map(|place| Some(rows.get(place)?.number))
            .collect()
    }

    /// Select one picture.
    fn select(&self, number: usize) {
        let rows = self.rows.borrow();
        let row = rows.iter().find(|row| row.number == number);
        let row = row.map(|row| row.widget.clone());
        drop(rows);
        if let Some(row) = row {
            self.list.unselect_all();
            self.list.select_row(Some(&row));
            row.grab_focus();
            // The list can only scroll to a new row once that has its size.
            let view = self.list.parent().and_downcast::<gtk::Viewport>();
            row.add_tick_callback(move |row, _| {
                if row.height() == 0 {
                    return glib::ControlFlow::Continue;
                }
                if let Some(view) = &view {
                    view.scroll_to(row, None);
                }
                glib::ControlFlow::Break
            });
        }
    }

    fn remove(&self) {
        let selected = self.selected();
        let rows = self.rows.borrow();
        let last = rows.iter().rposition(|row| selected.contains(&row.number));
        let is_left = |row: &&Row| !selected.contains(&row.number);
        let after = rows.iter().skip(last.unwrap_or_default()).find(is_left);
        let next = after.or_else(|| rows.iter().rev().find(is_left));
        let next = next.map(|row| row.number);
        drop(rows);
        self.changed(|pictures| {
            for row in &selected {
                pictures.remove(*row);
            }
        });
        if self.selected().is_empty()
            && let Some(next) = next
        {
            self.select(next);
        }
    }

    /// Show the pictures as they are to be, and what the user should know, such as this problem.
    fn update(&self, problem: Option<&str>) {
        let pictures = self.pictures.borrow();
        let (Some(pictures), Some(cells)) = (&*pictures, self.current()) else {
            return;
        };
        let grid = cells.grid();
        self.outcome.replace(pictures.outcome(&grid));
        let outcome = self.outcome.borrow();
        let shown: Vec<_> = pictures.rows(&outcome).collect();
        self.is_updating.set(true);
        self.fit_rows(&shown, &cells);
        let previews = self.previews.borrow();
        let total = pictures.files().len();
        for (row, shown) in self.rows.borrow().iter().zip(&shown) {
            row.show(shown, total, previews.get(&shown.picture.digest()));
        }
        self.show_selected(&shown);
        let damage = pictures.damage(&outcome);
        self.damage.show(damage.as_deref(), outcome.can_repair());
        self.replaces.set_sensitive(pictures.replaces().is_some());
        let refusal = outcome.refusal();
        let is_ready = self.editing.get_sensitive() && refusal.is_none() && outcome.changes();
        self.apply.set_sensitive(is_ready);
        let mut texts: Vec<_> = problem.map(ToOwned::to_owned).into_iter().collect();
        texts.extend(refusal);
        if texts.is_empty() {
            texts = pictures.notes(&outcome);
            texts.push(tr!("You can undo the edit before saving.").to_owned());
        }
        self.message.set_text(&texts.join(" "));
        self.is_updating.set(false);
    }

    /// Have a row for each picture. Those that stay are always in the same order.
    fn fit_rows(&self, shown: &[Shown<'_>], cells: &Cells) {
        let mut rows = self.rows.borrow_mut();
        let numbers: HashSet<_> = shown.iter().map(|shown| shown.row).collect();
        rows.retain(|row| {
            let stays = numbers.contains(&row.number);
            if !stays {
                self.list.remove(&row.widget);
            }
            stays
        });
        for (place, shown) in shown.iter().enumerate() {
            if rows.get(place).is_some_and(|row| row.number == shown.row) {
                continue;
            }
            let row = Row::new(shown.row, cells);
            let index = i32::try_from(place).expect("a list is not that long");
            self.list.insert(&row.widget, index);
            rows.insert(place, row);
        }
    }

    /// Show what can be done with the selected pictures.
    fn show_selected(&self, shown: &[Shown<'_>]) {
        let selected = self.selected();
        let all = shown.iter().filter(|shown| selected.contains(&shown.row));
        let all: Vec<_> = all.collect();
        let one = match &all[..] {
            [one] => Some(*one),
            _ => None,
        };
        let stays = |shown: &&Shown<'_>| shown.fate == Fate::Stays;
        let changes = one.filter(stays).filter(|one| !one.remove_only);
        self.buttons.remove.set_sensitive(all.iter().any(stays));
        self.buttons.replace.set_sensitive(changes.is_some());
        let has_bytes = one.is_some_and(|one| !one.picture.is_link());
        self.buttons.open.set_sensitive(has_bytes);
        self.buttons.save.set_sensitive(has_bytes);
        let has_type = changes.is_some_and(|one| one.has_type);
        self.kind.set_sensitive(has_type);
        self.description.set_sensitive(has_type);
        let number = one.map(|one| one.row);
        // The user can be typing there.
        if self.described.replace(number) == number && number.is_some() {
            return;
        }
        let kind = one.and_then(|one| {
            let place = Kind::all().position(|kind| kind == one.picture.kind)?;
            u32::try_from(place).ok()
        });
        self.kind
            .set_selected(kind.unwrap_or(gtk::INVALID_LIST_POSITION));
        let text = one.map_or("", |one| &one.picture.description);
        let limit = text.chars().count().max(DESCRIPTION);
        self.description
            .set_max_length(i32::try_from(limit).unwrap_or_default());
        self.description.set_text(text);
    }
}

/// What a button does that takes a moment.
#[derive(Clone, Copy)]
enum Command {
    Add,
    Replace,
    Open,
    Save,
}

impl Dialog {
    async fn run(self: Rc<Self>, command: Command) {
        let (Some(window), Some(cells)) = (self.window.upgrade(), self.current()) else {
            return;
        };
        let row = match &self.selected()[..] {
            [row] => Some(*row),
            _ => None,
        };
        let asked = {
            let pictures = self.pictures.borrow();
            let Some(pictures) = &*pictures else {
                return;
            };
            let grid = cells.grid();
            let own = row.filter(|_| !matches!(command, Command::Add));
            let folder = pictures.folder(&grid, own);
            let source = row.and_then(|row| pictures.source(&grid, row));
            let outcome = self.outcome.borrow();
            let mut shown = pictures.rows(&outcome);
            let shown = shown.find(|shown| Some(shown.row) == row);
            let file = shown.map(|shown| (shown.picture.kind, shown.picture.encoding()));
            (folder, source, file)
        };
        let (folder, source, file) = asked;
        match (command, source) {
            (Command::Add, _) => {
                if let Some(path) = choose(&window, tr!("Add Picture"), folder).await {
                    self.take(Ok(New::Files(vec![path])), None).await;
                }
            }
            (Command::Replace, _) => {
                if let Some(path) = choose(&window, tr!("Replace Picture"), folder).await {
                    self.take(Ok(New::Files(vec![path])), row).await;
                }
            }
            (Command::Open, Some(source)) => picture::open(window, source).await,
            (Command::Save, Some(source)) => {
                let Some((kind, encoding)) = file else {
                    return;
                };
                let chooser = saving(kind, encoding);
                chooser.set_initial_folder(folder.map(gio::File::for_path).as_ref());
                let file = chooser.save_future(Some(&window)).await;
                let Some(path) = file.ok().and_then(|file| file.path()) else {
                    return;
                };
                self.save(source, path).await;
            }
            _ => {}
        }
    }

    async fn save(&self, source: Source, path: PathBuf) {
        let name = path.file_name().unwrap_or_default().display().to_string();
        let write = gio::spawn_blocking(move || key_file::write(&path, &source.read()?));
        let text = match write.await.expect("writing a picture does not panic") {
            Ok(()) => tr!("Saved the picture as {name}.", name),
            Err(reason) => tr!("Could not save the picture: {reason}", reason),
        };
        self.message.set_text(&text);
    }
}

/// The dialog that asks where to save a picture.
fn saving(kind: Kind, encoding: Encoding) -> gtk::FileDialog {
    let extension = encoding.extension();
    let chooser = gtk::FileDialog::builder()
        .title(tr!("Save Picture As"))
        .modal(true)
        .initial_name(format!("{}.{extension}", kind.file_name()))
        .build();
    // Windows gives a name without an extension the one of the filter.
    if encoding != Encoding::Unknown {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&format!("{} (.{extension})", encoding.title())));
        filter.add_suffix(extension);
        chooser.set_filters(Some(&gio::ListStore::from_iter([filter])));
    }
    chooser
}

/// Have the user choose a file with a picture.
async fn choose(window: &gtk::Window, title: &str, folder: Option<PathBuf>) -> Option<PathBuf> {
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    let pictures = gtk::FileFilter::new();
    pictures.set_name(Some(tr!("Pictures (.jpg, .png)")));
    for ending in ["jpg", "jpeg", "png"] {
        pictures.add_suffix(ending);
    }
    let all = gtk::FileFilter::new();
    all.set_name(Some(tr!("All files")));
    all.add_pattern("*");
    filters.append(&pictures);
    filters.append(&all);
    let chooser = gtk::FileDialog::builder()
        .title(title)
        .modal(true)
        .filters(&filters)
        .build();
    chooser.set_initial_folder(folder.map(gio::File::for_path).as_ref());
    let file = chooser.open_future(Some(window)).await;
    file.ok()?.path()
}
