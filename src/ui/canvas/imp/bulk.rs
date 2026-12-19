use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use slop_media_organizer::folder::names;
use slop_media_organizer::grid::{FieldId, Grid, LetterCase};

use super::{super::super::editor::count, Canvas, column_menu::COLUMN_MENU};

type ClipboardText = Result<Option<glib::GString>, glib::Error>;

/// A command in a toolbar menu, installed on the canvas as the action `grid.<name>`.
pub(in crate::ui) struct MenuCommand {
    pub label: &'static str,
    pub name: &'static str,
    /// Key bindings in GTK accelerator syntax. The menu shows the first one.
    pub keys: &'static [&'static str],
    run: fn(&Canvas),
}

pub(super) const fn command(
    label: &'static str,
    name: &'static str,
    keys: &'static [&'static str],
    run: fn(&Canvas),
) -> MenuCommand {
    MenuCommand {
        label,
        name,
        keys,
        run,
    }
}

/// The toolbar menus with their labels.
pub(in crate::ui) static MENUS: [(&str, &[&[MenuCommand]]); 2] =
    [("Edit", &EDIT_MENU), ("Columns", &COLUMN_MENU)];

/// The **Edit** menu, with a separator between the groups.
static EDIT_MENU: [&[MenuCommand]; 5] = [
    &[
        command("Undo", "undo", &["<Control>z"], Canvas::undo),
        command(
            "Redo",
            "redo",
            &["<Control><Shift>z", "<Control>y"],
            |imp| {
                imp.run_bulk(Grid::redo);
            },
        ),
    ],
    &[
        command("Cut", "cut", &["<Control>x"], Canvas::cut),
        command("Copy", "copy", &["<Control>c"], Canvas::copy),
        command("Paste", "paste", &["<Control>v"], Canvas::paste),
        command("Select All", "select-all", &["<Control>a"], |imp| {
            imp.grid_mut().select_all();
        }),
        command("Clear Cells", "clear", &["Delete", "KP_Delete"], |imp| {
            imp.run_bulk(|grid| grid.fill(""));
        }),
        command(
            "Clear Visible Tags of Selected Files",
            "clear-visible-tags",
            &[],
            |imp| imp.run_bulk(Grid::clear_visible_tags),
        ),
    ],
    &[
        command("Fill Down", "fill-down", &["<Control>d"], |imp| {
            imp.run_bulk(Grid::fill_down);
            imp.reveal_cursor();
        }),
        command("Fill with Value…", "fill", &[], |imp| {
            imp.bulk_dialog("Fill with Value", fill_fields);
        }),
        command("Auto-number…", "number", &[], |imp| {
            let grid = imp.grid().borrow();
            let Some(cursor) = grid.cursor() else {
                imp.report("Select a column to number");
                return;
            };
            let title = grid.title(grid.field(cursor.column));
            let scope = match grid.number_from_row() {
                Some(row) => format!("{title} · rows {} through {}", row + 1, grid.rows()),
                None => format!("{title} · selected cells only"),
            };
            drop(grid);
            imp.bulk_dialog("Auto-number", |content| number_fields(content, &scope));
        }),
    ],
    &[
        command("Find and Replace…", "replace", &["<Control>h"], |imp| {
            imp.bulk_dialog("Find and Replace", replace_fields);
        }),
        command("Tags from File Name…", "from-name", &[], |imp| {
            imp.bulk_dialog("Tags from File Name", from_name_fields);
        }),
    ],
    &[
        command("Uppercase", "upper", &[], |imp| {
            imp.run_bulk(|grid| grid.convert_case(LetterCase::Upper));
        }),
        command("Lowercase", "lower", &[], |imp| {
            imp.run_bulk(|grid| grid.convert_case(LetterCase::Lower));
        }),
        command("Title Case", "title", &[], |imp| {
            imp.run_bulk(|grid| grid.convert_case(LetterCase::Title));
        }),
        command("Sentence Case", "sentence", &[], |imp| {
            imp.run_bulk(|grid| grid.convert_case(LetterCase::Sentence));
        }),
    ],
];

/// Commands that keep a meaning when the grid selects whole rows. The others work on cells.
const ROW_COMMANDS: [&str; 4] = [
    "select-all",
    "manage-columns",
    "sort-column",
    "reset-columns",
];

/// Every command name installed as `grid.<name>`.
pub(super) fn command_names() -> impl Iterator<Item = &'static str> {
    MENUS
        .into_iter()
        .flat_map(|(_, groups)| groups.iter().copied().flatten())
        .map(|command| command.name)
}

/// Whether a command works in a grid that does or does not select whole rows.
pub(super) fn available(name: &str, rows: bool) -> bool {
    !rows || ROW_COMMANDS.contains(&name)
}

pub(super) fn install(class: &mut <Canvas as ObjectSubclass>::Class) {
    let groups = MENUS.into_iter().flat_map(|(_, groups)| groups);
    for command in groups.copied().flatten() {
        let action = format!("grid.{}", command.name);
        class.install_action(&action, None, |canvas, _, _| {
            let imp = canvas.imp();
            // Row grids disable cell commands. Check again in case an activation slips through.
            if available(command.name, imp.selects_rows()) && imp.finish_edit(true) {
                (command.run)(imp);
            }
        });
        for accelerator in command.keys {
            let (key, modifiers) =
                gtk::accelerator_parse(*accelerator).expect("command keys are valid");
            let action = action.clone();
            class.add_binding(key, modifiers, move |canvas| {
                // The cell editor has its own meaning for keys such as Delete and Ctrl+A, and a
                // row grid leaves cell commands such as Delete to the window.
                if canvas.has_focus() && available(command.name, canvas.imp().selects_rows()) {
                    canvas
                        .activate_action(&action, None)
                        .expect("command is installed");
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
    }
}

impl Canvas {
    pub(super) fn report(&self, message: impl AsRef<str>) {
        if let Some(status) = self.edit_status.upgrade() {
            status.set_text(message.as_ref());
        }
    }

    pub(in crate::ui) fn run_bulk(&self, apply: impl FnOnce(&mut Grid) -> usize) {
        self.report_bulk(|grid| Ok(changed(apply(grid))));
    }

    /// Commit text of the tag form to the selected files.
    pub(in crate::ui) fn apply_form_field(&self, field: FieldId, text: &str) {
        let accepted = self.report_bulk(|grid| Ok(changed(grid.apply_form_field(field, text))));
        self.note_refusal(accepted);
    }

    /// Returns whether nothing was refused.
    fn report_bulk(&self, apply: impl FnOnce(&mut Grid) -> Result<String, String>) -> bool {
        let (result, refusal) = self.grid_mut().refusals(apply);
        let message = result.unwrap_or_else(|error| error);
        self.report(match refusal {
            Some(reason) => format!("{message}. {reason}"),
            None => message,
        });
        refusal.is_none()
    }

    fn undo(&self) {
        self.report_bulk(|grid| {
            Ok(match grid.undo() {
                // Saving settles edits, so after a save there may be nothing left here.
                0 => "No unsaved change to undo.".into(),
                count => changed(count),
            })
        });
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

    /// Copy the active range, then clear the same cells, so Cut never clears what it did not copy.
    fn cut(&self) {
        let copied = self.grid().borrow().copy();
        match copied {
            Ok(text) => {
                self.obj().clipboard().set_text(&text);
                self.report_bulk(|grid| {
                    Ok(format!(
                        "Cut active range · {}",
                        changed(grid.clear_active_range())
                    ))
                });
            }
            Err(error) => self.report(error.to_string()),
        }
    }

    pub(in crate::ui) fn discard_pastes(&self, message: Option<&str>) {
        // Each pending callback holds a clone until it receives its clipboard result.
        if Rc::strong_count(&self.paste_reads.borrow()) > 1 {
            self.paste_reads.take().cancel();
            if let Some(message) = message {
                self.report(message);
            }
        }
    }

    fn paste(&self) {
        let canvas = self.obj();
        if canvas.is_sensitive() && canvas.is_mapped() {
            let (request, apply) = self.paste_request();
            canvas
                .clipboard()
                .read_text_async(Some(request.as_ref()), apply);
        }
    }

    pub(in crate::ui) fn paste_request(
        &self,
    ) -> (Rc<gio::Cancellable>, impl FnOnce(ClipboardText) + use<>) {
        let canvas = self.obj().downgrade();
        let generation = self.grid_generation.get();
        let selection = self.grid().borrow().selection_for_paste();
        let request = Rc::clone(&self.paste_reads.borrow());
        let apply = {
            let request = Rc::clone(&request);
            move |text: ClipboardText| {
                let Some(canvas) = canvas.upgrade() else {
                    return;
                };
                let imp = canvas.imp();
                if request.is_cancelled()
                    || !canvas.is_mapped()
                    || !canvas.is_sensitive()
                    || generation != imp.grid_generation.get()
                    || imp.editor.borrow().is_some()
                    || selection != imp.grid().borrow().selection_for_paste()
                {
                    return;
                }
                match text {
                    Ok(Some(text)) => {
                        imp.report_bulk(|grid| {
                            grid.paste(&text).map(changed).map_err(|e| e.to_string())
                        });
                    }
                    Ok(None) => imp.report("Clipboard has no text"),
                    Err(error) => imp.report(error.to_string()),
                }
            }
        };
        (request, apply)
    }

    fn bulk_dialog(&self, title: &str, fields: impl FnOnce(&gtk::Box) -> Apply) {
        let canvas = self.obj();
        let Some(window) = canvas.root().and_downcast::<gtk::Window>() else {
            return;
        };
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let dialog = gtk::Window::builder()
            .title(title)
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
        let apply = fields(&content);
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

type Apply = Box<dyn Fn(&mut Grid) -> Result<String, String>>;

/// The status message after a command changed this number of `cells`.
fn changed(cells: usize) -> String {
    match cells {
        0 => "No cells changed".into(),
        _ => format!("{} changed", count(cells, "cell", "cells")),
    }
}

fn from_name_fields(content: &gtk::Box) -> Apply {
    let pattern = entry(content, "Pattern without extension");
    pattern.set_placeholder_text(Some("%track% - %artist% - %title%"));
    content.append(
        &gtk::Label::builder()
            .label("%track%, %artist%, %title%, %album%, %date% · %% for %")
            .wrap(true)
            .xalign(0.0)
            .build(),
    );
    Box::new(move |grid| {
        let result =
            names::tags_from_file_name(grid, &pattern.text()).map_err(|error| error.to_string())?;
        let mut message = changed(result.changed);
        if result.skipped > 0 {
            use std::fmt::Write;
            let files = count(result.skipped, "file", "files");
            let _ = write!(message, " · {files} skipped");
        }
        Ok(message)
    })
}

fn fill_fields(content: &gtk::Box) -> Apply {
    let value = entry(
        content,
        "Value for selected cells only (leave blank to clear)",
    );
    Box::new(move |grid| Ok(changed(grid.fill(&value.text()))))
}

fn number_fields(content: &gtk::Box, scope: &str) -> Apply {
    let start = entry(content, &format!("Start value for {scope}"));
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
        Ok(changed(grid.number(
            start,
            usize::try_from(width.value_as_int()).unwrap_or_default(),
        )))
    })
}

fn replace_fields(content: &gtk::Box) -> Apply {
    let pattern = entry(content, "Find");
    let replacement = entry(content, "Replace with");
    let regex = check(content, "Regular expression");
    let sensitive = check(content, "Match case");
    let all = check(content, "Entire grid");
    Box::new(move |grid| {
        grid.replace(
            &pattern.text(),
            &replacement.text(),
            regex.is_active(),
            sensitive.is_active(),
            all.is_active(),
        )
        .map(changed)
        .map_err(|error| error.to_string())
    })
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
