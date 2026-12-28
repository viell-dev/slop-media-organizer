//! The window with room for the lines of lyrics, of which a cell only shows the first one.

use std::{
    cell::{Cell, RefCell},
    iter,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gtk::{accessible::Property, gdk, gio, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::Records,
    grid::{CellId, Grid, Position},
    lyrics::{self, Lyrics, in_lines},
};

use super::{Canvas, Widget, split::song};
use crate::ui::{dialog, icons::Icon};

/// How long to look for the file beside a song before the user can choose one.
const PATIENCE: Duration = Duration::from_secs(1);

/// What the user asked for when the window was opened.
struct Asked {
    /// The cells that get the text.
    cells: Vec<CellId>,
    /// The lyrics of the cell at the cursor, or of the next one if that has none.
    text: String,
    /// Whether another one of the cells has other lyrics.
    differ: bool,
    /// What the song with the lyrics is called.
    song: String,
    /// The file of the song at the cursor.
    path: Option<PathBuf>,
}

struct Dialog {
    canvas: glib::WeakRef<Widget>,
    /// The grid that was there when the dialog was opened.
    generation: u64,
    asked: Asked,
    window: gtk::Window,
    buffer: gtk::TextBuffer,
    view: gtk::TextView,
    /// Says what is wrong with a file that was chosen.
    message: gtk::Label,
    from_file: gtk::Button,
    remove: gtk::Button,
    ok: gtk::Button,
    /// Whether the window can close without a question about changes.
    done: Cell<bool>,
}

impl Canvas {
    /// Whether the cell at the cursor has lyrics, which are edited in a window.
    pub(super) fn cursor_has_lines(&self) -> bool {
        let grid = self.grid().borrow();
        let field = grid.cursor().map(|cursor| grid.field(cursor.column));
        field.is_some_and(|field| grid.has_lines(field))
    }

    /// Open the window for the lyrics in this cell, and for those that are selected with it.
    pub(super) fn edit_lyrics(&self, at: Position) {
        // The text that is on its way would come to the cells behind the window.
        self.discard_pastes(None);
        let asked = Asked::at(&self.grid().borrow(), at);
        let Some(asked) = asked else {
            self.obj().error_bell();
            return self.report("This cell is read-only");
        };
        self.reveal_cursor();
        self.report("");
        Dialog::open(self, asked);
    }
}

impl Asked {
    fn at(grid: &Grid, at: Position) -> Option<Self> {
        let first = grid.cell(at);
        if !grid.has_lines(first.field) || !grid.editable(first) {
            return None;
        }
        let cells = together(grid, at);
        let texts = cells
            .iter()
            .map(|cell| in_lines(&grid.value(*cell)).into_owned());
        let texts: Vec<_> = texts.collect();
        // An empty cell gets the lyrics of another one, and not the other way round.
        let from = texts.iter().position(|text| !text.is_empty()).unwrap_or(0);
        let records = grid.source::<Records>();
        Some(Self {
            differ: texts.iter().any(|text| *text != texts[from]),
            song: song(grid, cells[from]),
            path: records.map(|records| records.path(first.record)),
            text: texts.into_iter().nth(from)?,
            cells,
        })
    }
}

/// A cell and, if it is selected, all others of its column that are, as far as they can be edited.
pub(super) fn together(grid: &Grid, at: Position) -> Vec<CellId> {
    let others = (0..grid.rows()).filter(|row| *row != at.row && grid.is_selected(at));
    let others = others.map(|row| Position { row, ..at });
    let others = others.filter(|other| grid.is_selected(*other));
    let cells = iter::once(at).chain(others).map(|at| grid.cell(at));
    cells.filter(|cell| grid.editable(*cell)).collect()
}

impl Dialog {
    fn open(canvas: &Canvas, asked: Asked) -> Option<Rc<Self>> {
        let obj = canvas.obj();
        let parent = obj.root().and_downcast::<gtk::Window>()?;
        let files = asked.cells.len();
        let title = match files {
            1 => format!("Lyrics of “{}”", asked.song),
            _ => format!("Lyrics of {files} Files"),
        };
        let window = dialog::headed(&parent, Icon::EditTags, &title, 560);
        window.set_default_height(620);
        let label = |text: &str, class| {
            gtk::Label::builder()
                .label(text)
                .wrap(true)
                .xalign(0.0)
                .css_classes([class])
                .build()
        };
        let content = dialog::content(12);
        if asked.differ {
            let about = format!(
                "These files have different lyrics now. With OK, all of them get this text, which \
                 is that of “{}”.",
                asked.song
            );
            content.append(&label(&about, "dim-label"));
        }
        let buffer = gtk::TextBuffer::new(None);
        let message = label("", "error");
        message.set_visible(false);
        let button = |text, tip| {
            gtk::Button::builder()
                .label(text)
                .use_underline(true)
                .tooltip_text(tip)
                .build()
        };
        let remove = button(
            "_Remove Times",
            "Take the times such as [01:23.45] out, for players that show them",
        );
        let dialog = Rc::new(Self {
            canvas: obj.downgrade(),
            generation: canvas.grid_generation.get(),
            asked,
            window: window.clone(),
            view: gtk::TextView::with_buffer(&buffer),
            buffer,
            message,
            from_file: button("Open _File…", "Take the text of an .lrc or .txt file"),
            remove,
            ok: button("_OK", "Ctrl+Enter"),
            done: Cell::default(),
        });
        dialog.fill();
        content.append(
            &dialog::scrolled(&dialog.view)
                .has_frame(true)
                .vexpand(true)
                .build(),
        );
        content.append(&dialog.message);
        let cancel = gtk::Button::with_mnemonic("_Cancel");
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        end.set_hexpand(true);
        end.set_halign(gtk::Align::End);
        end.append(&cancel);
        end.append(&dialog.ok);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.append(&dialog.from_file);
        buttons.append(&dialog.remove);
        buttons.append(&end);
        content.append(&buttons);
        window.set_child(Some(&content));
        dialog.connect(&cancel);
        dialog.update();
        window.present();
        dialog.view.grab_focus();
        Some(dialog)
    }

    /// Show the text, with the cursor before the first line.
    fn fill(&self) {
        let buffer = &self.buffer;
        buffer.begin_irreversible_action();
        buffer.set_text(&self.asked.text);
        buffer.end_irreversible_action();
        buffer.place_cursor(&buffer.start_iter());
        let view = &self.view;
        view.set_wrap_mode(gtk::WrapMode::WordChar);
        // Tab goes on to the buttons.
        view.set_accepts_tab(false);
        view.set_top_margin(8);
        view.set_bottom_margin(8);
        view.set_left_margin(10);
        view.set_right_margin(10);
        view.update_property(&[Property::Label("Lyrics")]);
    }

    /// Only the handler for closing the window keeps the dialog.
    fn connect(self: &Rc<Self>, cancel: &gtk::Button) {
        let click = |button: &gtk::Button, run: fn(&Rc<Self>)| {
            let dialog = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(dialog) = dialog.upgrade() {
                    run(&dialog);
                }
            });
        };
        click(&self.from_file, |dialog| {
            glib::spawn_future_local(Rc::clone(dialog).take_file());
        });
        click(&self.remove, |dialog| {
            let text = dialog.text();
            dialog.replace(Lyrics::new(&text).text());
        });
        click(cancel, |dialog| {
            dialog.done.set(true);
            dialog.window.close();
        });
        click(&self.ok, |dialog| dialog.accept());
        let keys = gtk::EventControllerKey::new();
        // The view takes Enter for itself.
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let dialog = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(dialog) = dialog.upgrade() else {
                return glib::Propagation::Proceed;
            };
            let modifiers = modifiers & gtk::accelerator_get_default_mod_mask();
            match key {
                gdk::Key::Escape if modifiers.is_empty() => dialog.window.close(),
                gdk::Key::Return | gdk::Key::KP_Enter
                    if modifiers == gdk::ModifierType::CONTROL_MASK =>
                {
                    dialog.accept();
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.window.add_controller(keys);
        let dialog = Rc::downgrade(self);
        self.buffer.connect_changed(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.update();
            }
        });
        // This keeps the dialog until its window closes for good.
        let kept = RefCell::new(Some(Rc::clone(self)));
        self.window.connect_close_request(move |_| {
            let dialog = kept.borrow().clone();
            if let Some(dialog) = dialog
                && !dialog.done.get()
                && dialog.text() != dialog.asked.text
            {
                glib::spawn_future_local(dialog.ask_to_discard());
                return glib::Propagation::Stop;
            }
            kept.take();
            glib::Propagation::Proceed
        });
    }

    fn text(&self) -> String {
        let (start, end) = self.buffer.bounds();
        in_lines(&self.buffer.text(&start, &end, true)).into_owned()
    }

    /// Put another text there. Ctrl+Z brings the one before back.
    fn replace(&self, text: &str) {
        let (mut start, mut end) = self.buffer.bounds();
        self.buffer.begin_user_action();
        self.buffer.delete(&mut start, &mut end);
        self.buffer.insert(&mut end, text);
        self.buffer.end_user_action();
        self.buffer.place_cursor(&self.buffer.start_iter());
    }

    fn update(&self) {
        self.message.set_visible(false);
        self.remove
            .set_sensitive(Lyrics::new(&self.text()).is_timed());
    }

    /// Keep the text as it is until another one is there, or let the user go on with it.
    fn wait(&self, waits: bool) {
        self.view.set_sensitive(!waits);
        self.from_file.set_sensitive(!waits);
        self.ok.set_sensitive(!waits);
        if waits {
            self.remove.set_sensitive(false);
        } else {
            self.update();
            self.view.grab_focus();
        }
    }

    /// Put the text into the cells. Without a change, they keep what they have.
    fn accept(&self) {
        if !self.ok.is_sensitive() {
            return;
        }
        let text = self.text();
        if let Some(canvas) = self.canvas.upgrade()
            && canvas.imp().grid_generation.get() == self.generation
        {
            canvas.imp().run_bulk(|grid| {
                grid.edit_cells(&self.asked.cells, |now| {
                    (in_lines(now) != text).then(|| text.clone())
                })
            });
        }
        self.done.set(true);
        self.window.close();
    }

    async fn ask_to_discard(self: Rc<Self>) {
        let question = gtk::AlertDialog::builder()
            .modal(true)
            .message("Discard the changes to the lyrics?")
            .buttons(["Cancel", "Discard Changes"])
            .cancel_button(0)
            .default_button(0)
            .build();
        if question.choose_future(Some(&self.window)).await == Ok(1) {
            self.done.set(true);
            self.window.close();
        }
    }

    /// Have the user choose a file with lyrics, and take its text.
    async fn take_file(self: Rc<Self>) {
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        for (name, extensions) in [
            ("Lyrics (.lrc, .txt)", &["lrc", "txt"][..]),
            ("All files", &[]),
        ] {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(name));
            for extension in extensions {
                filter.add_suffix(extension);
            }
            if extensions.is_empty() {
                filter.add_pattern("*");
            }
            filters.append(&filter);
        }
        let chooser = gtk::FileDialog::builder()
            .title("Open Lyrics")
            .modal(true)
            .filters(&filters)
            .build();
        if let Some(song) = self.asked.path.clone() {
            let folder = song.parent().map(gio::File::for_path);
            let beside = gio::spawn_blocking(move || lyrics::beside(&song));
            self.wait(true);
            // A share that does not answer is not waited for.
            let beside = glib::future_with_timeout(PATIENCE, beside).await;
            self.wait(false);
            match beside {
                Ok(Ok(Some(file))) => chooser.set_initial_file(Some(&gio::File::for_path(file))),
                _ => chooser.set_initial_folder(folder.as_ref()),
            }
        }
        let file = chooser.open_future(Some(&self.window)).await;
        if let Some(path) = file.ok().and_then(|file| file.path()) {
            self.take(&path).await;
        }
    }

    async fn take(&self, path: &Path) {
        let file = path.to_owned();
        self.wait(true);
        let read = gio::spawn_blocking(move || lyrics::read(&file)).await;
        self.wait(false);
        match read.expect("reading a file does not panic") {
            Ok(text) => self.replace(&text),
            Err(error) => {
                self.message
                    .set_text(&format!("Could not read the file: {error}"));
                self.message.set_visible(true);
            }
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
