//! The dialog that asks what to refresh, and how.

use std::path::{Path, PathBuf};

use gtk::{accessible::Relation, glib, pango, prelude::*};
use slop_media_organizer::library::{Refresh, Root, RootId};

/// The folders a refresh can cover.
pub(super) enum Folders<'a> {
    /// Library folders to choose from.
    All(&'a [Root]),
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
        Folders::All(roots) => (
            "Refresh All",
            "Look for new, changed and missing files in these library folders:",
            Choice::checks(roots),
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
        (_, Choice::Checks(checks)) => content.append(&list(checks)),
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
    /// A check box for each library folder.
    Checks(Vec<(gtk::CheckButton, RootId)>),
}

impl Choice {
    /// Check boxes for library folders, all of them checked.
    fn checks(roots: &[Root]) -> Self {
        let checks = roots.iter().map(|root| {
            let path = path(&root.path);
            let check = gtk::CheckButton::builder()
                .child(&path)
                // Line up with the check boxes of the options, which have text of their own.
                .css_classes(["text-button"])
                .active(true)
                .build();
            check.update_relation(&[Relation::LabelledBy(&[path.upcast_ref()])]);
            (check, root.id)
        });
        Self::Checks(checks.collect())
    }

    fn folders(&self) -> Vec<(RootId, PathBuf)> {
        match self {
            Self::Folder(root, folder) => vec![(*root, folder.clone())],
            Self::Checks(checks) => checks
                .iter()
                .filter(|(check, _)| check.is_active())
                .map(|(_, root)| (*root, PathBuf::new()))
                .collect(),
        }
    }

    /// Keep `button` usable only while a folder is chosen.
    fn allow(&self, button: &gtk::Button) {
        let Self::Checks(checks) = self else {
            return;
        };
        let weak: Vec<_> = checks.iter().map(|(check, _)| check.downgrade()).collect();
        for (check, _) in checks {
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

/// The check boxes one below the other, scrolled when there are more than fit.
fn list(checks: &[(gtk::CheckButton, RootId)]) -> gtk::ScrolledWindow {
    let list = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for (check, _) in checks {
        list.append(check);
    }
    // A scroll bar that may appear would take its least height even for a single check box.
    let scroll = if checks.len() > 6 {
        gtk::PolicyType::Automatic
    } else {
        gtk::PolicyType::Never
    };
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(scroll)
        .propagate_natural_height(true)
        .max_content_height(180)
        .child(&list)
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
    use super::*;
    use crate::ui::wait_for;

    /// The parts of an open refresh dialog.
    pub(in super::super) struct Opened {
        pub(in super::super) dialog: gtk::Window,
        /// The check box of each library folder, then those of the two options.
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
