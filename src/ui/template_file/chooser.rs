//! The menu beside Edit and the file choosers of both template lists.

use std::{fs::File, io::Read, path::PathBuf};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{rename::Replacements, tr};

use super::{LIMIT, too_large};
use crate::ui::key_file;

/// The name of the command that writes a template to a file, or of that which reads one.
fn title(save: bool) -> &'static str {
    if save {
        tr!("Export Template")
    } else {
        tr!("Import Template")
    }
}

pub(in crate::ui) fn buttons(
    edit: &gtk::Button,
    export: impl Fn() + 'static,
    import: impl Fn() + 'static,
) -> gtk::Box {
    let group = gio::SimpleActionGroup::new();
    let menu = gio::Menu::new();
    let add = |name, save, run: Box<dyn Fn()>| {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(move |_, _| run());
        group.add_action(&action);
        menu.append(Some(title(save)), Some(&format!("template.{name}")));
    };
    add("export", true, Box::new(export));
    add("import", false, Box::new(import));
    let popup = gtk::PopoverMenu::from_model(Some(&menu));
    popup.set_halign(gtk::Align::End);
    let more = gtk::MenuButton::builder()
        .popover(&popup)
        .tooltip_text(tr!("Export or import a template"))
        .build();
    // Translators: The name of a menu for screen readers.
    more.update_property(&[Property::Label(tr!("Template actions"))]);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.add_css_class("linked");
    row.insert_action_group("template", Some(&group));
    row.append(edit);
    row.append(&more);
    row
}

fn say(window: &gtk::Window, title: &str, detail: &str) {
    gtk::AlertDialog::builder()
        .modal(true)
        .message(title)
        .detail(detail)
        .build()
        .show(Some(window));
}

fn dialog(save: bool) -> gtk::FileDialog {
    // Windows uses the filter to add the extension when the name has none.
    let json = gtk::FileFilter::new();
    json.set_name(Some(tr!("Templates (.json)")));
    json.add_suffix("json");
    let filters = gio::ListStore::from_iter([json.clone()]);
    if !save {
        let all = gtk::FileFilter::new();
        all.set_name(Some(tr!("All files")));
        all.add_pattern("*");
        filters.append(&all);
    }
    gtk::FileDialog::builder()
        .title(title(save))
        .modal(true)
        .filters(&filters)
        .default_filter(&json)
        .build()
}

#[cfg(test)]
thread_local! {
    static NEXT: std::cell::Cell<Option<PathBuf>> = const { std::cell::Cell::new(None) };
}

/// Only the native file chooser is left out of the window tests.
#[cfg(test)]
pub(in crate::ui) fn choose_next(path: &std::path::Path) {
    NEXT.set(Some(path.to_owned()));
}

async fn choose(window: &gtk::Window, name: Option<&str>) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(path) = NEXT.take() {
        return Some(path);
    }
    let chooser = dialog(name.is_some());
    let file = if let Some(name) = name {
        let stem = Replacements::default().clean(name, false);
        chooser.set_initial_name(Some(&format!("{stem}.json")));
        chooser.save_future(Some(window)).await
    } else {
        chooser.open_future(Some(window)).await
    };
    match file {
        Ok(file) => {
            if let Some(path) = file.path() {
                return Some(path);
            }
            say(
                window,
                tr!("Cannot use this file"),
                // Translators: Not one that only a program or a service can reach.
                tr!("Choose a file with a local path."),
            );
        }
        Err(error)
            if matches!(
                error.kind(),
                Some(gtk::DialogError::Cancelled | gtk::DialogError::Dismissed)
            ) => {}
        Err(error) => say(window, tr!("Could not choose a file"), &error.to_string()),
    }
    None
}

pub(in crate::ui) fn export(window: gtk::Window, name: String, data: Result<String, String>) {
    glib::spawn_future_local(async move {
        let save = async {
            let text = data?;
            let Some(path) = choose(&window, Some(&name)).await else {
                return Ok(());
            };
            gio::spawn_blocking(move || key_file::write(&path, text.as_bytes()))
                .await
                .expect("writing a template does not panic")
        };
        if let Err(error) = save.await {
            say(&window, tr!("Could not export the template"), &error);
        }
    });
}

fn read(path: PathBuf) -> Result<String, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(LIMIT as u64 + 1).read_to_end(&mut bytes))
        .map_err(|error| error.to_string())?;
    if bytes.len() > LIMIT {
        return Err(too_large().into());
    }
    String::from_utf8(bytes).map_err(|_| tr!("The file is not UTF-8 text.").into())
}

pub(in crate::ui) fn import(
    window: gtk::Window,
    add: impl FnOnce(&str) -> Result<Option<String>, String> + 'static,
) {
    glib::spawn_future_local(async move {
        let Some(path) = choose(&window, None).await else {
            return;
        };
        let text = gio::spawn_blocking(move || read(path))
            .await
            .expect("reading a template does not panic");
        if !window.is_visible() {
            return;
        }
        match text.and_then(|text| add(&text)) {
            Ok(None) => {}
            Ok(Some(note)) => say(&window, tr!("Template imported"), &note),
            Err(error) => say(&window, tr!("Could not import the template"), &error),
        }
    });
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn only_a_small_text_file_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Album.json");
        assert!(read(path.clone()).is_err());
        fs::write(&path, [0xff]).unwrap();
        assert!(read(path.clone()).unwrap_err().contains("UTF-8"));
        fs::write(&path, vec![b'x'; LIMIT + 1]).unwrap();
        assert_eq!(read(path).unwrap_err(), too_large());
    }
}
