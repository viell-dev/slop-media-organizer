use gtk::{gdk, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::folder::names;
use slop_media_organizer::grid::{Grid, LetterCase};

use super::Canvas;

pub(in crate::ui) const BULK_ACTIONS: [(&str, &str); 13] = [
    ("Undo", "undo"),
    ("Redo", "redo"),
    ("Copy", "copy"),
    ("Paste", "paste"),
    ("Fill with Value…", "fill"),
    ("Auto-number…", "number"),
    ("Find and Replace…", "replace"),
    ("Tags from File Name…", "from-name"),
    ("File Name from Tags…", "to-name"),
    ("Uppercase", "upper"),
    ("Lowercase", "lower"),
    ("Title Case", "title"),
    ("Sentence Case", "sentence"),
];

pub(super) fn install(class: &mut <Canvas as ObjectSubclass>::Class) {
    use gdk::{Key, ModifierType as Mod};

    for (label, name) in BULK_ACTIONS {
        class.install_action(&format!("grid.{name}"), None, move |canvas, _, _| {
            let imp = canvas.imp();
            imp.finish_edit(true);
            match name {
                "undo" => imp.run_bulk(Grid::undo),
                "redo" => imp.run_bulk(Grid::redo),
                "copy" => imp.copy(),
                "paste" => imp.paste(),
                "fill" | "number" | "replace" | "from-name" | "to-name" => {
                    imp.bulk_dialog(label, name);
                }
                "upper" => imp.run_bulk(|grid| grid.convert_case(LetterCase::Upper)),
                "lower" => imp.run_bulk(|grid| grid.convert_case(LetterCase::Lower)),
                "title" => imp.run_bulk(|grid| grid.convert_case(LetterCase::Title)),
                "sentence" => imp.run_bulk(|grid| grid.convert_case(LetterCase::Sentence)),
                _ => unreachable!(),
            }
        });
    }

    for (key, modifiers, action) in [
        (Key::z, Mod::CONTROL_MASK, "grid.undo"),
        (Key::Z, Mod::CONTROL_MASK | Mod::SHIFT_MASK, "grid.redo"),
        (Key::y, Mod::CONTROL_MASK, "grid.redo"),
        (Key::c, Mod::CONTROL_MASK, "grid.copy"),
        (Key::v, Mod::CONTROL_MASK, "grid.paste"),
        (Key::h, Mod::CONTROL_MASK, "grid.replace"),
    ] {
        class.add_binding(key, modifiers, move |canvas| {
            if canvas.has_focus() {
                canvas
                    .activate_action(action, None)
                    .expect("bulk action is installed");
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
}

impl Canvas {
    pub(super) fn report(&self, message: impl AsRef<str>) {
        if let Some(status) = self.edit_status.upgrade() {
            status.set_text(message.as_ref());
        }
    }

    pub(in crate::ui) fn run_bulk(&self, apply: impl FnOnce(&mut Grid) -> usize) {
        let message = with_skips(&mut self.grid_mut(), |grid| changed(apply(grid)));
        self.report(message);
    }

    fn copy(&self) {
        let grid = self.grid().borrow();
        if grid.cursor().is_some() {
            match grid.copy() {
                Ok(text) => {
                    self.obj().clipboard().set_text(&text);
                    self.report("Copied active range");
                }
                Err(error) => self.report(error.to_string()),
            }
        }
    }

    fn paste(&self) {
        let canvas = self.obj();
        let generation = self.grid_generation.get();
        let selection = self.grid().borrow().selection_for_paste();
        let clipboard = canvas.clipboard();
        glib::spawn_future_local(glib::clone!(
            #[weak]
            canvas,
            async move {
                let text = clipboard.read_text_future().await;
                let imp = canvas.imp();
                if generation != imp.grid_generation.get()
                    || imp.editor.borrow().is_some()
                    || selection != imp.grid().borrow().selection_for_paste()
                {
                    return;
                }
                match text {
                    Ok(Some(text)) => {
                        let message = with_skips(&mut imp.grid_mut(), |grid| {
                            grid.paste(&text).map_or_else(|e| e.to_string(), changed)
                        });
                        imp.report(message);
                    }
                    Ok(None) => imp.report("Clipboard has no text"),
                    Err(error) => imp.report(error.to_string()),
                }
            }
        ));
    }

    fn bulk_dialog(&self, label: &str, action: &str) {
        let canvas = self.obj();
        let Some(window) = canvas.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let dialog = gtk::Window::builder()
            .title(label.trim_end_matches('…'))
            .modal(true)
            .transient_for(&window)
            .destroy_with_parent(true)
            .default_width(420)
            .child(&content)
            .build();
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        let apply = fields(&content, action);
        let error = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .visible(false)
            .build();
        content.append(&error);
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        buttons.set_halign(gtk::Align::End);
        let cancel = gtk::Button::with_label("Cancel");
        let commit = gtk::Button::with_label("Apply");
        buttons.append(&cancel);
        buttons.append(&commit);
        content.append(&buttons);
        dialog.set_default_widget(Some(&commit));
        cancel.connect_clicked(glib::clone!(
            #[weak]
            dialog,
            move |_| dialog.close()
        ));

        let generation = self.grid_generation.get();
        commit.connect_clicked(glib::clone!(
            #[weak]
            canvas,
            #[weak]
            dialog,
            move |_| {
                let imp = canvas.imp();
                if generation == imp.grid_generation.get() {
                    let result = apply(&mut imp.grid_mut());
                    match result {
                        Ok(message) => {
                            imp.report(message);
                        }
                        Err(message) => {
                            error.set_text(&message);
                            error.set_visible(true);
                            return;
                        }
                    }
                }
                dialog.close();
            }
        ));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak]
            dialog,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    dialog.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        ));
        dialog.add_controller(keys);
        dialog.present();
    }
}

fn with_skips(grid: &mut Grid, apply: impl FnOnce(&mut Grid) -> String) -> String {
    let before = grid.rejected();
    let message = apply(grid);
    skips(message, grid.rejected().wrapping_sub(before))
}
fn skips(message: String, skipped: usize) -> String {
    match skipped {
        0 => message,
        1 => format!("{message} · 1 invalid file name skipped"),
        n => format!("{message} · {n} invalid file names skipped"),
    }
}

type Apply = Box<dyn Fn(&mut Grid) -> Result<String, String>>;

/// The status message after a command changed `count` cells.
pub(super) fn changed(count: usize) -> String {
    format!(
        "{count} {} changed",
        if count == 1 { "cell" } else { "cells" }
    )
}

fn fields(content: &gtk::Box, action: &str) -> Apply {
    match action {
        "from-name" | "to-name" => {
            let from_name = action == "from-name";
            let pattern = entry(content, "Pattern without extension");
            let example = if from_name {
                "%track% - %artist% - %title%"
            } else {
                "%track:2% - %artist% - %title%"
            };
            pattern.set_placeholder_text(Some(example));
            let legend = if from_name {
                "%track%, %artist%, %title%, %album%, %date% · %% for %"
            } else {
                "%track:2% pads to two digits · %artist%, %title%, %album%, %date% · %% for %"
            };
            content.append(
                &gtk::Label::builder()
                    .label(legend)
                    .wrap(true)
                    .xalign(0.0)
                    .build(),
            );
            Box::new(move |grid| {
                let convert = if from_name {
                    names::tags_from_file_name
                } else {
                    names::file_name_from_tags
                };
                let result = convert(grid, &pattern.text()).map_err(|error| error.to_string())?;
                let mut message = changed(result.changed);
                if result.skipped > 0 {
                    use std::fmt::Write;
                    let _ = write!(message, " · {} skipped · See Status", result.skipped);
                }
                Ok(message)
            })
        }
        "fill" => {
            let value = entry(content, "Value");
            Box::new(move |grid| Ok(with_skips(grid, |grid| changed(grid.fill(&value.text())))))
        }
        "number" => {
            let start = entry(content, "Start value for the current column");
            start.set_text("1");
            let width = gtk::SpinButton::with_range(0.0, 20.0, 1.0);
            let label = gtk::Label::builder()
                .label("Minimum digits")
                .xalign(0.0)
                .build();
            label.set_mnemonic_widget(Some(&width));
            width.update_property(&[gtk::accessible::Property::Label("Minimum digits")]);
            content.append(&label);
            content.append(&width);
            Box::new(move |grid| {
                let start = start
                    .text()
                    .parse()
                    .map_err(|_| "Enter a nonnegative integer for the start value.")?;
                Ok(with_skips(grid, |grid| {
                    changed(grid.number(
                        start,
                        usize::try_from(width.value_as_int()).unwrap_or_default(),
                    ))
                }))
            })
        }
        _ => {
            let pattern = entry(content, "Find");
            let replacement = entry(content, "Replace with");
            let regex = check(content, "Regular expression");
            let sensitive = check(content, "Match case");
            let all = check(content, "Entire grid");
            Box::new(move |grid| {
                let before = grid.rejected();
                grid.replace(
                    &pattern.text(),
                    &replacement.text(),
                    regex.is_active(),
                    sensitive.is_active(),
                    all.is_active(),
                )
                .map(|count| skips(changed(count), grid.rejected().wrapping_sub(before)))
                .map_err(|error| error.to_string())
            })
        }
    }
}

fn entry(content: &gtk::Box, label: &str) -> gtk::Entry {
    let entry = gtk::Entry::builder().activates_default(true).build();
    entry.update_property(&[gtk::accessible::Property::Label(label)]);
    content.append(&gtk::Label::builder().label(label).xalign(0.0).build());
    content.append(&entry);
    entry
}

fn check(content: &gtk::Box, label: &str) -> gtk::CheckButton {
    let button = gtk::CheckButton::with_label(label);
    content.append(&button);
    button
}
