//! **Remove Subtracks**, which makes one song of each selected recording again.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gtk::{gio, glib, prelude::*};
use media_organizer::{
    delete::Away,
    folder::Opened,
    library::{Edited, Entry, Files, Saver, save_new_list},
    subtracks::{Known, NewList, Places, SongEdits},
    tags::{Custom, Version},
    tr, tr_count,
};

use super::{Library, read, sheet_goes};
use crate::ui::{
    appearance::Panel, dialog, editor::Versions, icons::Icon, library::printable, session::Hold,
    soon,
};

/// How long files are read before the window shows that.
const PATIENCE: Duration = Duration::from_millis(300);
/// The most reasons that the window lists.
const LISTED: usize = 8;

type File = (Rc<Entry>, PathBuf);

/// What is known of a file that is to be one song again.
struct Divided {
    known: Known,
    version: Version,
    places: Places,
    sheet: String,
    away: Away,
}

struct Removal {
    window: glib::WeakRef<gtk::Window>,
    /// How high it was made for its text.
    height: Cell<i32>,
    files: Vec<File>,
    custom: Custom,
    database: PathBuf,
    text: gtk::Label,
    note: gtk::Label,
    bar: gtk::ProgressBar,
    remove: gtk::Button,
    /// The files that can be changed, by their place among all of them.
    divided: RefCell<Vec<(usize, Divided)>>,
    /// Whether files are being saved.
    works: Cell<bool>,
    /// Whether the user has closed the window. A file that is being copied then stays as it was.
    leaves: Arc<AtomicBool>,
    /// The versions that the files have had.
    versions: RefCell<Versions>,
}

impl Library {
    /// Ask whether to remove the subtracks of the selected files.
    pub(in crate::ui::library) fn remove_subtracks(self: &Rc<Self>) {
        let files = self.canvas.read_grid(|grid| {
            let files = grid.source::<Files>()?;
            let selected = grid.selected_records().into_iter();
            let selected = selected.map(|record| files.song(record));
            let divided = selected.filter(|song| !song.entry.songs().is_empty());
            let divided = divided.map(|song| ((song.entry.file(), song.path()), Opened::default()));
            Some(divided.collect())
        });
        let selection = files.and_then(|files| self.opening_on(files));
        let Some((parent, selection)) = self.window.upgrade().zip(selection) else {
            return;
        };
        let files = selection.files.clone();
        let closed = self.when_closed(selection);
        let window = Removal::open(self, parent.upcast_ref(), files, closed);
        self.opened(&window);
    }
}

impl Removal {
    fn open(
        library: &Library,
        parent: &gtk::Window,
        files: Vec<File>,
        closed: impl FnOnce(Versions) + 'static,
    ) -> gtk::Window {
        let (window, content) = dialog::titled(parent, Icon::Split, tr!("Remove Subtracks"), 480);
        dialog::set_panel(&window, Panel::Files);
        let label = |text, classes: &[&str]| {
            gtk::Label::builder()
                .label(text)
                .css_classes(classes)
                .wrap(true)
                .xalign(0.0)
                .selectable(false)
                .build()
        };
        let text = label(tr!("Reading the files…"), &[]);
        let note = label("", &["dim-label"]);
        let bar = gtk::ProgressBar::new();
        bar.set_visible(false);
        for part in [
            text.upcast_ref::<gtk::Widget>(),
            note.upcast_ref(),
            bar.upcast_ref(),
        ] {
            content.append(part);
        }
        let remove = gtk::Button::with_mnemonic(tr!("_Remove"));
        remove.add_css_class("destructive-action");
        remove.set_sensitive(false);
        dialog::buttons(&window, &content, &remove);
        let removal = Rc::new(Self {
            window: window.downgrade(),
            height: Cell::default(),
            versions: RefCell::new(vec![Vec::new(); files.len()]),
            files,
            custom: library.custom_tags.current(),
            database: library.custom_tags.database().to_owned(),
            text,
            note,
            bar,
            remove,
            divided: RefCell::default(),
            works: Cell::default(),
            leaves: Arc::default(),
        });
        let weak = Rc::downgrade(&removal);
        removal.remove.connect_clicked(move |_| {
            if let Some(removal) = weak.upgrade() {
                glib::spawn_future_local(removal.work());
            }
        });
        // The window keeps this for as long as it is open.
        let closed = Cell::new(Some(closed));
        let kept = Rc::clone(&removal);
        window.connect_close_request(move |_| {
            let removal = &kept;
            removal.leaves.store(true, Ordering::Relaxed);
            if removal.works.get() {
                return glib::Propagation::Stop;
            }
            if let Some(closed) = closed.take() {
                let versions = removal.versions.take();
                soon(move || closed(versions));
            }
            glib::Propagation::Proceed
        });
        // Most files are read at once. The window then opens with what it has to say, as X11 can give
        // one that changes as it opens the height that it had before.
        let slow = Rc::downgrade(&removal);
        glib::timeout_add_local_once(PATIENCE, move || {
            if let Some(removal) = slow.upgrade()
                && !removal.leaves()
                && let Some(window) = removal.window.upgrade()
                && !window.is_visible()
            {
                window.present();
            }
        });
        glib::spawn_future_local(removal.ask());
        window
    }

    /// Read the files, and say what would happen to them.
    async fn ask(self: Rc<Self>) {
        let mut unread = 0;
        for (place, (_, path)) in self.files.iter().enumerate() {
            let (path, custom) = (path.clone(), self.custom.clone());
            let found = gio::spawn_blocking(move || {
                let (data, beside, sheet, away) = read(&path, &custom)?;
                Ok::<_, String>(Divided {
                    known: Known::new(&data, beside.as_ref()),
                    version: data.version,
                    places: Places::of(&data, beside.as_ref()),
                    sheet,
                    away,
                })
            });
            let found = found.await.expect("reading a file does not panic");
            if self.leaves() {
                return;
            }
            match found {
                Ok(found) => {
                    self.versions.borrow_mut()[place].push(found.version);
                    // Another program can have taken them away meanwhile.
                    if !found.known.songs.is_empty() {
                        self.divided.borrow_mut().push((place, found));
                    }
                }
                Err(_) => unread += 1,
            }
        }
        let divided = self.divided.borrow();
        let text = match (&self.files[..], divided.len()) {
            (_, 0) => tr!("There are no subtracks to remove.").to_owned(),
            ([(_, path)], _) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                tr!("Remove the subtracks of “{name}”?", name = printable(&name))
            }
            (_, files) => tr_count!(
                "Remove the subtracks of {files} file?",
                "Remove the subtracks of {files} files?",
                files
            ),
        };
        let mut notes = consequences(divided.iter().map(|(_, found)| found));
        if unread > 0 {
            notes.push(tr_count!(
                "{files} file cannot be read.",
                "{files} files cannot be read.",
                files = unread
            ));
        }
        self.say(&text, &notes);
        self.remove.set_sensitive(!divided.is_empty());
    }

    fn leaves(&self) -> bool {
        self.leaves.load(Ordering::Relaxed)
    }

    fn say(&self, text: &str, notes: &[String]) {
        self.text.set_text(text);
        self.note.set_text(&notes.join("\n"));
        if let Some(window) = self.window.upgrade() {
            self.height
                .set(dialog::fit_height(&window, self.height.get()));
            window.present();
        }
    }

    async fn work(self: Rc<Self>) {
        let divided = self.divided.take();
        self.works.set(true);
        self.remove.set_sensitive(false);
        self.bar.set_visible(divided.len() > 1);
        let held = Hold::new(
            self.window.upgrade().as_ref(),
            tr!("Subtracks are being removed"),
        );
        let mut failed = Vec::new();
        let steps = divided.len();
        for (done, (place, found)) in divided.into_iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "it is on the screen")]
            self.bar.set_fraction(done as f64 / steps as f64);
            let (entry, path) = &self.files[place];
            let edited = Edited {
                file: entry.id,
                path: path.clone(),
                versions: self.versions.borrow()[place].clone(),
            };
            let nothing = NewList {
                songs: Vec::new(),
                edits: SongEdits::new(),
                places: Places::default(),
                away: found.away,
            };
            let entry = Entry::clone(entry);
            let writer = Saver::new(self.database.clone());
            let (custom, stop) = (self.custom.clone(), Arc::clone(&self.leaves));
            let saved = gio::spawn_blocking(move || {
                let lists = (&found.known, &nothing);
                save_new_list(writer, &entry, edited, lists, &custom, &stop)
            });
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            match saved.await.expect("saving a file does not panic") {
                Ok(saved) => {
                    self.versions.borrow_mut()[place] = saved.file.versions;
                    failed.extend(saved.left.map(|left| (name, left.reason)));
                }
                Err(reason) => failed.push((name, reason)),
            }
            if self.leaves() {
                break;
            }
        }
        drop(held);
        self.works.set(false);
        self.bar.set_visible(false);
        if !failed.is_empty() && !self.leaves() {
            let text = tr_count!(
                "The subtracks of {files} file could not be removed.",
                "The subtracks of {files} files could not be removed.",
                files = failed.len()
            );
            let more = failed.len().saturating_sub(LISTED);
            let reasons = failed.iter().take(LISTED);
            let reasons = reasons.map(|(name, reason)| format!("{}: {reason}", printable(name)));
            let more = (more > 0).then(|| {
                tr_count!(
                    // Translators: This ends a list of files.
                    "… and {files} other",
                    "… and {files} others",
                    files = more
                )
            });
            let reasons: Vec<_> = reasons.chain(more).collect();
            self.say(&text, &reasons);
            return;
        }
        if let Some(window) = self.window.upgrade() {
            window.close();
        }
    }
}

/// What happens to the lists of these files.
fn consequences<'a>(files: impl Iterator<Item = &'a Divided> + Clone) -> Vec<String> {
    let mut notes = Vec::new();
    for away in [Away::Trash, Away::Rename] {
        let sheets = files
            .clone()
            .filter(|file| file.places.beside && file.away == away);
        let sheets: Vec<_> = sheets.map(|file| printable(&file.sheet)).collect();
        notes.extend(match (&sheets[..], away) {
            ([], _) => None,
            ([sheet], away) => Some(sheet_goes(sheet, away)),
            (sheets, Away::Trash) if cfg!(windows) => Some(tr_count!(
                "{files} CUE file is moved to the Recycle Bin.",
                "{files} CUE files are moved to the Recycle Bin.",
                files = sheets.len()
            )),
            (sheets, Away::Trash) => Some(tr_count!(
                "{files} CUE file is moved to the trash.",
                "{files} CUE files are moved to the trash.",
                files = sheets.len()
            )),
            (sheets, Away::Rename) => Some(tr_count!(
                "{files} CUE file gets “.bak” at the end.",
                "{files} CUE files get “.bak” at the end.",
                files = sheets.len()
            )),
        });
    }
    let in_tags = |file: &&Divided| file.places.tags || file.places.helium;
    notes.extend(match files.filter(in_tags).count() {
        0 => None,
        files => Some(tr_count!(
            "The list in the tags of {files} file is removed.",
            "The lists in the tags of {files} files are removed.",
            files
        )),
    });
    if !notes.is_empty() {
        notes.push(tr!("The sound stays as it is.").to_owned());
    }
    notes
}
