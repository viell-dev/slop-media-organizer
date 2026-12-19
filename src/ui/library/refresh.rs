//! The dialog that asks what to refresh, and how.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

use gtk::{accessible::Relation, glib, pango, prelude::*};
use slop_media_organizer::library::{Library, Refresh, Root, RootId, folders};

/// The folders a refresh can cover.
pub(super) enum Folders<'a> {
    /// Library folders to choose from, in their libraries.
    All(&'a [Library], &'a [Root]),
    /// A folder in a library folder, with its subfolders.
    Within(&'a Root, &'a Path),
}

/// Ask how to refresh folders in a window over `parent`, then pass the answer to `start`. Enter
/// starts the refresh with what is chosen at first: every folder, without the missing files.
pub(super) fn open(parent: &gtk::Window, folders: &Folders<'_>, start: impl Fn(Refresh) + 'static) {
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(12)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .build();
    let (title, what, choice) = match folders {
        Folders::All(libraries, roots) => (
            "Refresh All",
            "Look for new, changed and missing files in these folders:",
            Choice::Checks(Branch::all(libraries, roots)),
        ),
        Folders::Within(root, folder) => (
            "Refresh Folder",
            "Look for new, changed and missing files in this folder and its subfolders:",
            Choice::Folder(root.id, folder.to_path_buf()),
        ),
    };
    let dialog = gtk::Window::builder()
        .title(title)
        .modal(true)
        .transient_for(parent)
        .destroy_with_parent(true)
        .default_width(480)
        .child(&content)
        .build();
    content.append(&text(what));
    match (folders, &choice) {
        (Folders::Within(root, folder), _) => content.append(&path(&root.folder(folder))),
        (_, Choice::Checks(branches)) => content.append(&tree(branches)),
        _ => {}
    }
    let remove = option(
        &content,
        "Remove _missing files",
        "The library forgets files that are no longer in their folder. It keeps files whose \
         folder cannot be read now, such as on a network share that is not connected.",
    );
    remove.set_active(true);
    let force = option(
        &content,
        "_Force refresh",
        "Reads the tags of every file again, also of files that look unchanged.",
    );

    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let refresh = gtk::Button::with_mnemonic("_Refresh");
    buttons.append(&cancel);
    buttons.append(&refresh);
    content.append(&buttons);
    choice.allow(&refresh);
    cancel.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| dialog.close()
    ));
    refresh.connect_clicked(glib::clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
            start(Refresh {
                folders: Some(choice.folders()),
                remove_missing: remove.is_active(),
                reread: force.is_active(),
            });
        }
    ));
    super::super::close_on_escape(&dialog);
    dialog.set_default_widget(Some(&refresh));
    // On a check box, Enter would switch that instead.
    GtkWindowExt::set_focus(&dialog, Some(&refresh));
    dialog.present();
}

/// The folders to refresh.
enum Choice {
    Folder(RootId, PathBuf),
    Checks(Vec<Branch>),
}

impl Choice {
    fn folders(&self) -> Vec<(RootId, PathBuf)> {
        match self {
            Self::Folder(root, folder) => vec![(*root, folder.clone())],
            Self::Checks(branches) => branches
                .iter()
                .flat_map(|branch| &branch.folders)
                .filter(|(check, _)| check.is_active())
                .map(|(_, root)| (*root, PathBuf::new()))
                .collect(),
        }
    }

    /// Keep `button` usable only while a folder is chosen.
    fn allow(&self, button: &gtk::Button) {
        let Self::Checks(branches) = self else {
            return;
        };
        let checks = || branches.iter().flat_map(|branch| &branch.folders);
        let weak: Rc<[_]> = checks().map(|(check, _)| check.downgrade()).collect();
        for (check, _) in checks() {
            check.connect_toggled(glib::clone!(
                #[strong]
                weak,
                #[weak]
                button,
                move |_| {
                    let mut checks = weak.iter().filter_map(glib::WeakRef::upgrade);
                    button.set_sensitive(checks.any(|check| check.is_active()));
                }
            ));
        }
    }
}

/// The check box of a library, which switches those of its library folders.
struct Branch {
    library: gtk::CheckButton,
    folders: Vec<(gtk::CheckButton, RootId)>,
}

impl Branch {
    /// The libraries that have folders, all of them checked.
    fn all(libraries: &[Library], roots: &[Root]) -> Vec<Self> {
        // The navigation pane takes the names from there too.
        let names = folders(roots, []);
        let branches = libraries.iter().filter_map(|library| {
            let roots = roots.iter().zip(&names);
            let folders = roots.filter(|(root, _)| root.library == library.id);
            let folders: Vec<_> = folders
                .map(|(root, folder)| (check(&folder.name, Some(&root.path)), root.id))
                .collect();
            let branch = Self {
                library: check(&library.name, None),
                folders,
            };
            branch.connect();
            (!branch.folders.is_empty()).then_some(branch)
        });
        branches.collect()
    }

    /// Switch the folders with the library, and let the library show whether all, some or none
    /// of its folders are checked.
    fn connect(&self) {
        let changing = Rc::new(Cell::new(false));
        let folders: Vec<_> = self
            .folders
            .iter()
            .map(|(check, _)| check.clone())
            .collect();
        let weak: Rc<[_]> = folders.iter().map(ObjectExt::downgrade).collect();
        for folder in &folders {
            let (library, changing) = (self.library.downgrade(), Rc::clone(&changing));
            let folders = Rc::clone(&weak);
            folder.connect_toggled(move |_| {
                let Some(library) = library.upgrade().filter(|_| !changing.get()) else {
                    return;
                };
                let mut checks = folders.iter().filter_map(glib::WeakRef::upgrade);
                let first = checks.next().is_some_and(|check| check.is_active());
                let mixed = checks.any(|check| check.is_active() != first);
                changing.set(true);
                library.set_inconsistent(mixed);
                // A click then checks them all.
                library.set_active(first && !mixed);
                changing.set(false);
            });
        }
        self.library.connect_toggled(move |library| {
            if !changing.replace(true) {
                library.set_inconsistent(false);
                for folder in &folders {
                    folder.set_active(library.is_active());
                }
                changing.set(false);
            }
        });
    }
}

/// A checked check box with a name, and a path to show in its tooltip.
fn check(name: &str, path: Option<&Path>) -> gtk::CheckButton {
    let label = gtk::Label::builder()
        .label(super::navigation::printable(name))
        .ellipsize(pango::EllipsizeMode::Middle)
        .xalign(0.0)
        .build();
    let check = gtk::CheckButton::builder()
        .child(&label)
        .active(true)
        .build();
    let path = path.map(|path| super::navigation::printable(&path.to_string_lossy()));
    check.set_tooltip_text(path.as_deref());
    check.update_relation(&[Relation::LabelledBy(&[label.upcast_ref()])]);
    check
}

/// The libraries with their folders below them, scrolled when there are more than fit.
fn tree(branches: &[Branch]) -> gtk::ScrolledWindow {
    let tree = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(8)
        .margin_end(8)
        .build();
    let mut rows = 0;
    for Branch { library, folders } in branches {
        tree.append(library);
        for (folder, _) in folders {
            folder.set_margin_start(24);
            tree.append(folder);
        }
        rows += 1 + folders.len();
    }
    // A scroll bar that may appear would take its least height even for a few check boxes.
    let scroll = if rows > 8 {
        gtk::PolicyType::Automatic
    } else {
        gtk::PolicyType::Never
    };
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(scroll)
        .propagate_natural_height(true)
        .max_content_height(260)
        .has_frame(true)
        .css_classes(["view"])
        .child(&tree)
        .build()
}

/// Add a check box to `content` with an explanation below it.
fn option(content: &gtk::Box, label: &str, explanation: &str) -> gtk::CheckButton {
    let check = gtk::CheckButton::with_mnemonic(label);
    let explanation = text(explanation);
    explanation.add_css_class("dim-label");
    explanation.set_margin_start(24);
    check.update_relation(&[Relation::DescribedBy(&[explanation.upcast_ref()])]);
    let option = gtk::Box::new(gtk::Orientation::Vertical, 2);
    option.append(&check);
    option.append(&explanation);
    content.append(&option);
    check
}

fn text(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .max_width_chars(60)
        .xalign(0.0)
        .build()
}

/// The path of a folder, shortened in the middle if need be.
fn path(path: &Path) -> gtk::Label {
    let path = super::navigation::printable(&path.to_string_lossy());
    gtk::Label::builder()
        .label(&path)
        .tooltip_text(&path)
        .ellipsize(pango::EllipsizeMode::Middle)
        .xalign(0.0)
        .build()
}

#[cfg(test)]
pub(super) mod tests {
    use std::cell::RefCell;

    use slop_media_organizer::library::LibraryId;

    use super::*;
    use crate::ui::wait_for;

    /// Each library has a check box above those of its folders. It switches them all, and
    /// follows when they are switched one by one.
    pub(in super::super) fn libraries_switch_their_folders(parent: &gtk::Window) {
        let library = |id, name: &str| Library {
            id: LibraryId(id),
            name: name.to_owned(),
        };
        let libraries = [library(1, "Mine"), library(2, "Empty"), library(3, "Yours")];
        let root = |id, library, path: &str| Root {
            id: RootId(id),
            library: LibraryId(library),
            path: path.into(),
        };
        let roots = [root(1, 1, "/a"), root(2, 3, "/b/c"), root(3, 1, "/d")];
        let refreshed = Rc::new(RefCell::new(None));
        open(parent, &Folders::All(&libraries, &roots), {
            let refreshed = Rc::clone(&refreshed);
            move |what| {
                refreshed.replace(what.folders);
            }
        });
        let opened = opened("Refresh All");
        let names = ["Mine", "a", "d", "Yours", "c"];
        assert_eq!(
            opened.labels[1..6],
            names,
            "one without folders is left out"
        );
        // The check boxes of the folders, and x for a library with only some of them checked.
        let shown = || -> String {
            let checks = opened.checks[..5].iter();
            let symbol =
                |check: &gtk::CheckButton| match (check.is_inconsistent(), check.is_active()) {
                    (true, false) => 'x',
                    (false, true) => '1',
                    (false, false) => '0',
                    (true, true) => '?',
                };
            checks.map(symbol).collect()
        };
        let [mine, a, d, yours, _] = &opened.checks[..5] else {
            unreachable!();
        };
        assert_eq!(shown(), "11111");
        yours.emit_activate();
        assert_eq!(shown(), "11100");
        a.emit_activate();
        assert_eq!(shown(), "x0100");
        d.emit_activate();
        assert_eq!(shown(), "00000");
        assert!(!opened.refresh.is_sensitive(), "nothing to refresh");
        d.emit_activate();
        assert_eq!(shown(), "x0100");
        assert!(opened.refresh.is_sensitive());
        mine.emit_activate();
        assert_eq!(shown(), "11100");
        a.emit_activate();
        opened.refresh.emit_clicked();
        wait_for(|| !opened.dialog.is_visible());
        assert_eq!(refreshed.take(), Some(vec![(RootId(3), PathBuf::new())]));
    }

    /// The parts of an open refresh dialog.
    pub(in super::super) struct Opened {
        pub(in super::super) dialog: gtk::Window,
        /// The check box of each library, followed by those of its folders, then those of the two
        /// options.
        pub(in super::super) checks: Vec<gtk::CheckButton>,
        pub(in super::super) labels: Vec<String>,
        pub(in super::super) refresh: gtk::Button,
    }

    /// Wait for the refresh dialog with this title.
    pub(in super::super) fn opened(title: &str) -> Opened {
        let find = || {
            gtk::Window::list_toplevels()
                .into_iter()
                .filter_map(|window| window.downcast::<gtk::Window>().ok())
                .find(|window| window.is_visible() && window.title().as_deref() == Some(title))
        };
        wait_for(|| find().is_some());
        let dialog = find().unwrap();
        let mut checks = Vec::new();
        let mut labels = Vec::new();
        let mut pending = vec![dialog.child().unwrap()];
        while let Some(widget) = pending.pop() {
            if let Some(check) = widget.downcast_ref::<gtk::CheckButton>() {
                checks.push(check.clone());
            } else if let Some(label) = widget.downcast_ref::<gtk::Label>() {
                labels.push(label.text().into());
            }
            let mut child = widget.last_child();
            while let Some(widget) = child {
                child = widget.prev_sibling();
                pending.push(widget);
            }
        }
        let refresh = dialog.default_widget().and_downcast().unwrap();
        Opened {
            dialog,
            checks,
            labels,
            refresh,
        }
    }
}
