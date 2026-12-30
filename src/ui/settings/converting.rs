//! The page about the program that converts files.

use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{
    convert::{Origin, Search, Target},
    tr,
};

use super::dialog::{Category, Draft, Page, heading, note};
use crate::ui::{dialog::shorten, file_manager, library::printable};

pub(in crate::ui) const KEY: &str = "converting";

const PROGRAM: (&str, &str) = ("Converting Files", "ffmpeg");

pub(super) fn load(file: &glib::KeyFile) -> Option<PathBuf> {
    let path = file.string(PROGRAM.0, PROGRAM.1).ok()?;
    (!path.is_empty()).then(|| PathBuf::from(path))
}

pub(super) fn store(program: Option<&Path>, file: &glib::KeyFile) {
    let path = program.map_or_default(Path::to_string_lossy);
    file.set_string(PROGRAM.0, PROGRAM.1, &path);
}

pub(super) fn page(draft: &Rc<Draft>, programs: &Path) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let chooser = Chooser::new(draft, programs);
    content.append(&heading("FFmpeg"));
    content.append(&note(tr!(
        // Translators: The program is FFmpeg.
        "This program converts files. The app takes the first one that it finds: in the folder \
         for programs below, then the one that came with the app, and then the one of your system."
    )));
    content.append(&chooser.found);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(&chooser.own);
    row.append(&chooser.path);
    let choose = gtk::Button::with_mnemonic(tr!("C_hoose"));
    row.append(&choose);
    content.append(&row);
    content.append(&chooser.about);
    choose.connect_clicked(glib::clone!(
        #[strong]
        chooser,
        move |_| {
            glib::spawn_future_local(Rc::clone(&chooser).choose());
        }
    ));

    content.append(&heading(tr!("Formats")));
    content.append(&chooser.formats);

    content.append(&heading(tr!("Folder for Programs")));
    content.append(&note(tr!(
        "Put another FFmpeg into this folder, and the app uses that one. It can be in a folder of \
         its own there, as in the archives that you can download."
    )));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let path = gtk::Label::builder()
        .label(printable(&programs.to_string_lossy()))
        .xalign(0.0)
        .hexpand(true)
        .build();
    shorten(&path);
    row.append(&path);
    let open = gtk::Button::with_mnemonic(tr!("Open _Folder"));
    row.append(&open);
    content.append(&row);
    let folder = programs.to_owned();
    open.connect_clicked(move |button| {
        // It is only made once someone wants to put something there. If it cannot be, opening it says
        // why.
        let _ = fs::create_dir_all(&folder);
        if let Some(window) = button.root().and_downcast::<gtk::Window>() {
            file_manager::open(&window, folder.clone());
        }
    });

    // The programs only have to run if someone looks at the page. That can be after putting one into
    // the folder.
    content.connect_map(glib::clone!(
        #[strong]
        chooser,
        move |_| chooser.look()
    ));
    Page {
        category: Category::Tagging,
        key: KEY,
        name: tr!("Converting Files"),
        content,
        show: Box::new(move || chooser.show()),
        reset: Box::new(|settings| settings.converter = None),
    }
}

/// The widgets that show and choose the program.
struct Chooser {
    draft: Rc<Draft>,
    programs: PathBuf,
    /// Whether the app finds the program, or the user has chosen it.
    found: gtk::CheckButton,
    own: gtk::CheckButton,
    path: gtk::Label,
    /// Which one that is, and what is wrong with others.
    about: gtk::Label,
    formats: gtk::Grid,
    /// The file that was chosen last, for when the user changes their mind twice.
    last: RefCell<Option<PathBuf>>,
    /// Counts the searches, of which only the last one matters.
    serial: Cell<u64>,
}

impl Chooser {
    fn new(draft: &Rc<Draft>, programs: &Path) -> Rc<Self> {
        let found = gtk::CheckButton::with_mnemonic(tr!("The one that the app _finds"));
        let own = gtk::CheckButton::with_mnemonic(tr!("_This file:"));
        own.set_group(Some(&found));
        let path = gtk::Label::builder().xalign(0.0).hexpand(true).build();
        shorten(&path);
        let formats = gtk::Grid::builder()
            .row_spacing(6)
            .column_spacing(24)
            .build();
        formats.update_property(&[Property::Label(tr!("Formats"))]);
        let this = Rc::new(Self {
            draft: Rc::clone(draft),
            programs: programs.to_owned(),
            found,
            own,
            path,
            about: note(""),
            formats,
            last: RefCell::default(),
            serial: Cell::new(0),
        });
        this.about.set_selectable(true);
        this.own.connect_toggled(glib::clone!(
            #[weak]
            this,
            move |own| {
                let program = this.last.borrow().clone().filter(|_| own.is_active());
                this.set(program);
            }
        ));
        this
    }

    /// Have the draft use this program, or the one that the app finds.
    fn set(self: &Rc<Self>, program: Option<PathBuf>) {
        if self.draft.read(|settings| settings.converter != program) {
            self.draft.change(|settings| settings.converter = program);
            self.look();
        }
    }

    /// Show what the draft has.
    fn show(self: &Rc<Self>) {
        let program = self.draft.read(|settings| settings.converter.clone());
        if program.is_some() {
            self.last.replace(program.clone());
        }
        let last = self.last.borrow().clone();
        let last = last.map(|path| printable(&path.to_string_lossy()));
        self.path
            .set_text(last.as_deref().unwrap_or_else(|| tr!("No file chosen")));
        self.own.set_sensitive(last.is_some());
        let chosen = if program.is_some() {
            &self.own
        } else {
            &self.found
        };
        chosen.set_active(true);
        if self.formats.is_mapped() {
            self.look();
        }
    }

    async fn choose(self: Rc<Self>) {
        let dialog = gtk::FileDialog::builder()
            .title(tr!("Choose FFmpeg"))
            .modal(true)
            .build();
        if let Some(path) = &*self.last.borrow() {
            dialog.set_initial_file(Some(&gio::File::for_path(path)));
        }
        let window = self.own.root().and_downcast::<gtk::Window>();
        let file = dialog.open_future(window.as_ref()).await;
        if let Some(path) = file.ok().and_then(|file| file.path()) {
            self.draft
                .change(|settings| settings.converter = Some(path));
            self.show();
        }
    }

    /// Look for the program, and show which one it is and what it can make.
    fn look(self: &Rc<Self>) {
        let serial = self.serial.get() + 1;
        self.serial.set(serial);
        self.about.set_text(tr!("Looking for FFmpeg…"));
        let chosen = self.draft.read(|settings| settings.converter.clone());
        let programs = self.programs.clone();
        let this = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let search = gio::spawn_blocking(move || Search::new(chosen.as_deref(), &programs));
            let search = search.await.expect("looking for a program does not panic");
            if let Some(this) = this.upgrade()
                && this.serial.get() == serial
            {
                this.about.set_text(&about(&search));
                this.list(&search);
            }
        });
    }

    /// List the formats and what makes them.
    fn list(&self, search: &Search) {
        while let Some(child) = self.formats.first_child() {
            self.formats.remove(&child);
        }
        let targets = search.program.as_ref().map(|program| &program.targets);
        for (row, target) in (0..).zip(Target::ALL) {
            let is_there = targets.is_some_and(|targets| targets.contains(&target));
            let kind = if target.is_lossless() {
                // Translators: Converting to this format loses nothing of the sound.
                tr!("Lossless")
            } else {
                // Translators: Converting to this format loses some of the sound.
                tr!("Lossy")
            };
            let maker = match (target, is_there) {
                (_, false) => tr!("Not available"),
                (Target::Flac, true) => tr!("Made by FFmpeg"),
                // Translators: LAME is a program that makes MP3 files.
                (Target::Mp3, true) => tr!("Made by LAME, which is in this FFmpeg"),
            };
            for (column, text) in (0..).zip([target.title(), kind, maker]) {
                let label = gtk::Label::builder().label(text).xalign(0.0).build();
                if column > 0 {
                    label.add_css_class("dim-label");
                }
                self.formats.attach(&label, column, row, 1, 1);
            }
        }
    }
}

/// Which program the app uses, and which ones do not work.
fn about(search: &Search) -> String {
    let broken = search.broken.iter();
    let broken = broken.map(|one| {
        let (path, reason) = (one.path.display(), &one.reason);
        // Translators: {path} is the path of a program.
        tr!("{path} does not work: {reason}.", path, reason)
    });
    let used = match &search.program {
        Some(program) => {
            let (path, version) = (program.path.display(), &program.version);
            match program.origin {
                Origin::Chosen => tr!(
                    // Translators: Which FFmpeg the app uses. {path} is the path of the program.
                    "In use: {path}, version {version}, which you have chosen.",
                    path,
                    version
                ),
                Origin::Folder => tr!(
                    // Translators: Which FFmpeg the app uses. {path} is the path of the program.
                    "In use: {path}, version {version}, from the folder for programs.",
                    path,
                    version
                ),
                Origin::App => tr!(
                    // Translators: Which FFmpeg the app uses. {path} is the path of the program.
                    "In use: {path}, version {version}, which came with the app.",
                    path,
                    version
                ),
                Origin::System => tr!(
                    // Translators: Which FFmpeg the app uses. {path} is the path of the program.
                    "In use: {path}, version {version}, from your system.",
                    path,
                    version
                ),
            }
        }
        None => tr!(
            "There is no FFmpeg that works, so the app cannot convert files. Install it, or put \
             it into the folder below."
        )
        .to_owned(),
    };
    let lines: Vec<_> = broken.chain([used]).collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_kept() {
        let file = glib::KeyFile::new();
        assert_eq!(load(&file), None);
        let path = Path::new("/opt/ffmpeg 8/bin/ffmpeg");
        store(Some(path), &file);
        assert_eq!(load(&file).as_deref(), Some(path));
        store(None, &file);
        assert_eq!(load(&file), None);
    }
}
