//! The window with room for the lines of lyrics, of which a cell only shows the first one.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{accessible::Property, gdk, gio, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::Records,
    grid::{CellId, Grid, Position},
    lyrics::{self, Lyrics},
};

use super::{Canvas, Widget, split::song};
use crate::ui::{dialog, icons::Icon};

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
    /// Says what is wrong with a file that was chosen.
    message: gtk::Label,
    remove: gtk::Button,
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

    /// Open the window for the lyrics at the cursor, and for those that are selected with them.
    pub(super) fn edit_lyrics(&self) {
        let asked = {
            let grid = self.grid().borrow();
            grid.cursor().and_then(|cursor| Asked::at(&grid, cursor))
        };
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
        if !grid.editable(first) {
            return None;
        }
        let mut cells = vec![first];
        if grid.is_selected(at) {
            let others = (0..grid.rows()).filter(|row| *row != at.row);
            let others = others.map(|row| Position { row, ..at });
            let others = others.filter(|other| grid.is_selected(*other));
            let others = others.map(|other| grid.cell(other));
            cells.extend(others.filter(|other| grid.editable(*other)));
        }
        let texts = cells.iter().map(|cell| in_lines(&grid.value(*cell)));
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

/// A text whose lines all end in the same way, as those do that are typed.
pub(super) fn in_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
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
            buffer,
            message,
            remove,
            done: Cell::default(),
        });
        let view = dialog.view();
        content.append(
            &dialog::scrolled(&view)
                .has_frame(true)
                .vexpand(true)
                .build(),
        );
        content.append(&dialog.message);
        let from_file = button("Open _File…", "Take the text of an .lrc or .txt file");
        let ok = gtk::Button::with_mnemonic("_OK");
        ok.set_tooltip_text(Some("Ctrl+Enter"));
        let cancel = gtk::Button::with_mnemonic("_Cancel");
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        end.set_hexpand(true);
        end.set_halign(gtk::Align::End);
        end.append(&cancel);
        end.append(&ok);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        for widget in [
            from_file.upcast_ref::<gtk::Widget>(),
            dialog.remove.upcast_ref(),
        ] {
            buttons.append(widget);
        }
        buttons.append(&end);
        content.append(&buttons);
        window.set_child(Some(&content));
        dialog.connect([&from_file, &cancel, &ok]);
        dialog.update();
        window.present();
        view.grab_focus();
        Some(dialog)
    }

    /// The view of the text, with the cursor before the first line.
    fn view(&self) -> gtk::TextView {
        let buffer = &self.buffer;
        buffer.begin_irreversible_action();
        buffer.set_text(&self.asked.text);
        buffer.end_irreversible_action();
        buffer.place_cursor(&buffer.start_iter());
        let view = gtk::TextView::builder()
            .buffer(buffer)
            .wrap_mode(gtk::WrapMode::WordChar)
            // Tab goes on to the buttons.
            .accepts_tab(false)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(10)
            .right_margin(10)
            .build();
        view.update_property(&[Property::Label("Lyrics")]);
        view
    }

    /// Only the handler for closing the window keeps the dialog.
    fn connect(self: &Rc<Self>, [from_file, cancel, ok]: [&gtk::Button; 3]) {
        let click = |button: &gtk::Button, run: fn(&Rc<Self>)| {
            let dialog = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(dialog) = dialog.upgrade() {
                    run(&dialog);
                }
            });
        };
        click(from_file, |dialog| {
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
        click(ok, |dialog| dialog.accept());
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
        in_lines(&self.buffer.text(&start, &end, true))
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

    /// Put the text into the cells. Without a change, they keep what they have.
    fn accept(&self) {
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
        if let Some(song) = &self.asked.path {
            let beside = lyrics::beside(song);
            let folder = song.parent().map(gio::File::for_path);
            match beside {
                Some(file) => chooser.set_initial_file(Some(&gio::File::for_path(file))),
                None => chooser.set_initial_folder(folder.as_ref()),
            }
        }
        let file = chooser.open_future(Some(&self.window)).await;
        if let Some(path) = file.ok().and_then(|file| file.path()) {
            self.take(&path).await;
        }
    }

    async fn take(&self, path: &Path) {
        let file = path.to_owned();
        let read = gio::spawn_blocking(move || lyrics::read(&file)).await;
        match read.expect("reading a file does not panic") {
            Ok(text) => self.replace(&in_lines(&text)),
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
