//! The window with room for the lines of lyrics, of which a cell only shows the first one.

mod text;

pub(in crate::ui) use text::Text;

use std::{
    cell::{Cell, RefCell},
    iter,
    path::PathBuf,
    rc::Rc,
};

use gtk::{gdk, glib, prelude::*};
use media_organizer::{
    folder::Records,
    grid::{CellId, Grid, Position},
    lyrics::in_lines,
    tr, tr_count,
};

use super::{Cells, split::song};
use crate::ui::{dialog, icons::Icon};

/// What the user asked for when the window was opened.
pub(in crate::ui) struct Asked {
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

pub(in crate::ui) struct Dialog {
    cells: Cells,
    /// The grid that was there when the dialog was opened.
    generation: u64,
    asked: Asked,
    window: gtk::Window,
    pub(in crate::ui) text: Text,
    ok: gtk::Button,
    /// Whether the window can close without a question about changes.
    done: Cell<bool>,
}

/// Open the window for the lyrics that were [asked for](Asked) over `parent`.
pub(in crate::ui) fn open(cells: &Cells, parent: &gtk::Window, asked: Asked) -> Rc<Dialog> {
    cells.report("");
    Dialog::open(cells, parent, asked)
}

impl Asked {
    /// The lyrics in this cell, and in those that are selected with it, if they can be edited.
    pub(in crate::ui) fn at(grid: &Grid, at: Position) -> Option<Self> {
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
pub(in crate::ui) fn together(grid: &Grid, at: Position) -> Vec<CellId> {
    let others = (0..grid.rows()).filter(|row| *row != at.row && grid.is_selected(at));
    let others = others.map(|row| Position { row, ..at });
    let others = others.filter(|other| grid.is_selected(*other));
    let cells = iter::once(at).chain(others).map(|at| grid.cell(at));
    cells.filter(|cell| grid.editable(*cell)).collect()
}

impl Dialog {
    fn open(cells: &Cells, parent: &gtk::Window, asked: Asked) -> Rc<Self> {
        let files = asked.cells.len();
        let title = match files {
            1 => tr!("Lyrics of “{song}”", song = asked.song),
            _ => tr_count!("Lyrics of {files} File", "Lyrics of {files} Files", files),
        };
        let window = dialog::headed(parent, Icon::EditTags, &title, 560);
        dialog::set_height(&window, 620);
        let content = dialog::content(12);
        if asked.differ {
            let about = tr!(
                "These files have different lyrics now. With OK, all of them get this text, which \
                 is that of “{song}”.",
                song = asked.song
            );
            let about = gtk::Label::builder()
                .label(about)
                .wrap(true)
                .xalign(0.0)
                .css_classes(["dim-label"])
                .build();
            content.append(&about);
        }
        let ok = gtk::Button::builder()
            .label(tr!("_OK"))
            .use_underline(true)
            .tooltip_text(tr!("Ctrl+Enter"))
            .build();
        let text = Text::default();
        text.show(&asked.text);
        // Until another text is there, nothing takes the one before.
        text.view
            .bind_property("sensitive", &ok, "sensitive")
            .build();
        let dialog = Rc::new(Self {
            cells: cells.clone(),
            generation: cells.generation(),
            asked,
            window: window.clone(),
            text,
            ok,
            done: Cell::default(),
        });
        let text = &dialog.text;
        content.append(
            &dialog::scrolled(&text.view)
                .has_frame(true)
                .vexpand(true)
                .build(),
        );
        content.append(&text.message);
        let cancel = gtk::Button::with_mnemonic(tr!("_Cancel"));
        let end = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        end.set_hexpand(true);
        end.set_halign(gtk::Align::End);
        end.append(&cancel);
        end.append(&dialog.ok);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.append(&text.from_file);
        buttons.append(&text.remove);
        buttons.append(&end);
        content.append(&buttons);
        window.set_child(Some(&content));
        dialog.connect(&cancel);
        dialog.text.update();
        window.present();
        dialog.text.view.grab_focus();
        dialog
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
        click(&self.text.from_file, |dialog| {
            let dialog = Rc::clone(dialog);
            glib::spawn_future_local(async move {
                let (text, song) = (&dialog.text, dialog.asked.path.clone());
                if let Some(chosen) = text.choose(&dialog.window, song).await {
                    text.replace(&chosen);
                }
            });
        });
        click(&self.text.remove, |dialog| dialog.text.remove_times());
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
        self.text.view.buffer().connect_changed(move |_| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.text.update();
            }
        });
        // This keeps the dialog until its window closes for good.
        let kept = RefCell::new(Some(Rc::clone(self)));
        self.window.connect_close_request(move |_| {
            let dialog = kept.borrow().clone();
            if let Some(dialog) = dialog
                && !dialog.done.get()
                && dialog.text.get() != dialog.asked.text
            {
                glib::spawn_future_local(dialog.ask_to_discard());
                return glib::Propagation::Stop;
            }
            kept.take();
            glib::Propagation::Proceed
        });
    }

    /// Put the text into the cells. Without a change, they keep what they have.
    fn accept(&self) {
        if !self.ok.is_sensitive() {
            return;
        }
        let text = self.text.get();
        if self.cells.generation() == self.generation {
            self.cells.run_bulk(|grid| {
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
            .message(tr!("Discard the changes to the lyrics?"))
            .buttons([tr!("Cancel"), tr!("Discard Changes")])
            .cancel_button(0)
            .default_button(0)
            .build();
        if question.choose_future(Some(&self.window)).await == Ok(1) {
            self.done.set(true);
            self.window.close();
        }
    }
}
