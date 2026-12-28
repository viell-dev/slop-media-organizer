use gtk::{gio, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    grid::{Grid, LetterCase},
    reorder::To,
};

use super::{Canvas, column_menu::COLUMN_MENU, entry_limit, from_name};
use crate::ui::{dialog, editor::count, icons::Icon};

/// A command of a button or a menu, installed on the canvas as the action `grid.<name>`.
pub(in crate::ui) struct MenuCommand {
    pub(in crate::ui) label: &'static str,
    pub(in crate::ui) name: &'static str,
    /// Key bindings in GTK accelerator syntax. The key of the cell button is not one of them, as
    /// `Canvas::handle_grid_key` finds out which command it stands for.
    keys: &'static [&'static str],
    run: fn(&Canvas),
}

impl MenuCommand {
    pub(in crate::ui) fn item(&self, action: &str) -> gio::MenuItem {
        let item = gio::MenuItem::new(Some(self.label), Some(action));
        let key = match self.name {
            "choose" | "split" => Some("F4"),
            _ => self.keys.first().copied(),
        };
        if let Some(key) = key {
            item.set_attribute_value("accel", Some(&key.to_variant()));
        }
        item
    }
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

/// The commands with buttons of their own below the grid.
pub(in crate::ui) static BUTTONS: [MenuCommand; 2] = [
    command("Undo", "undo", &["<Control>z"], Canvas::undo),
    command(
        "Redo",
        "redo",
        &["<Control><Shift>z", "<Control>y"],
        Canvas::redo,
    ),
];

/// What the context menu of a cell starts with.
pub(super) static CELL_MENU: [&[MenuCommand]; 1] = [&[
    command("Cut", "cut", &["<Control>x"], Canvas::cut),
    command("Copy", "copy", &["<Control>c"], Canvas::copy),
    command("Paste", "paste", &["<Control>v"], Canvas::paste),
    command("Select All", "select-all", &["<Control>a"], |imp| {
        imp.grid_mut().select_all();
    }),
]];

/// What the context menu of a cell also has if the cell shows the value of the recording of a song, or
/// would do so without a value of its own.
pub(super) static KEEP_EMPTY_MENU: [&[MenuCommand]; 1] =
    [&[command("Keep Empty", "keep-empty", &[], |imp| {
        imp.run_bulk(Grid::keep_empty_selected);
    })]];

/// The menu **More** below the grid, with a separator between the groups.
pub(in crate::ui) static MORE_MENU: [&[MenuCommand]; 6] = [
    &[
        command("Fill Down", "fill-down", &["<Control>d"], |imp| {
            imp.run_bulk(Grid::fill_down);
            imp.reveal_cursor();
        }),
        command("Fill with Value…", "fill", &[], |imp| {
            imp.bulk_dialog(Icon::Fill, "Fill with Value", fill_fields);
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
            imp.bulk_dialog(Icon::Number, "Auto-number", |content| {
                number_fields(content, &scope)
            });
        }),
    ],
    &[
        command("Find and Replace…", "replace", &["<Control>h"], |imp| {
            imp.bulk_dialog(Icon::Search, "Find and Replace", replace_fields);
        }),
        command("Tags from File Name…", "from-name", &[], |imp| {
            from_name::open(imp);
        }),
    ],
    &[
        command("Split Cell…", "split", &[], Canvas::split_cell),
        command(
            "Split Multiple Artists",
            "split-selected",
            &[],
            Canvas::split_selected,
        ),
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
    &[
        command(
            "Move Rows Up",
            "move-rows-up",
            &["<Alt>Up", "<Alt>KP_Up"],
            |imp| imp.step_rows(To::Earlier),
        ),
        command(
            "Move Rows Down",
            "move-rows-down",
            &["<Alt>Down", "<Alt>KP_Down"],
            |imp| imp.step_rows(To::Later),
        ),
    ],
    &[
        command("Clear Cells", "clear", &["Delete", "KP_Delete"], |imp| {
            imp.run_bulk(Grid::clear_selected);
        }),
        command(
            "Clear Visible Tags of Selected Files",
            "clear-visible-tags",
            &[],
            |imp| imp.run_bulk(Grid::clear_visible_tags),
        ),
    ],
];

pub(super) fn commands() -> impl Iterator<Item = &'static MenuCommand> {
    let of_cells = CELL_MENU.into_iter().chain(KEEP_EMPTY_MENU);
    let groups = of_cells.chain(MORE_MENU).chain(COLUMN_MENU);
    BUTTONS.iter().chain(groups.flatten())
}

/// Row grids offer all column commands, and of the others only Select All.
pub(super) fn available(name: &str, rows: bool) -> bool {
    !rows
        || name == "select-all"
        || COLUMN_MENU
            .into_iter()
            .flatten()
            .any(|command| command.name == name)
}

pub(super) fn install(class: &mut <Canvas as ObjectSubclass>::Class) {
    for command in commands() {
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

    pub(super) fn report_bulk(&self, apply: impl FnOnce(&mut Grid) -> Result<String, String>) {
        let message = self.apply_bulk(apply).unwrap_or_else(|error| error);
        self.report(message);
    }

    /// Run a command, and add to its message why it left out cells.
    fn apply_bulk(
        &self,
        apply: impl FnOnce(&mut Grid) -> Result<String, String>,
    ) -> Result<String, String> {
        let (result, refusal) = self.grid_mut().refusals(apply);
        let with_refusal = |message| match refusal {
            Some(reason) => format!("{message}. {reason}"),
            None => message,
        };
        result.map(with_refusal)
    }

    /// Move the rows with a selected cell by one.
    fn step_rows(&self, to: To) {
        self.grid_mut().move_rows(to);
        self.reveal_cursor();
    }

    /// Have the owner go a step back or forward, if it does that itself.
    fn step_history(&self, back: bool) -> bool {
        let history = self.history.borrow();
        let step = history.as_ref();
        step.map(|step| step(back)).is_some()
    }

    fn redo(&self) {
        if !self.step_history(false) {
            self.run_bulk(Grid::redo);
        }
    }

    fn undo(&self) {
        if self.step_history(true) {
            return;
        }
        self.report_bulk(|grid| {
            Ok(match grid.undo() {
                // Saving settles edits, so after a save there may be nothing left here.
                0 => "No unsaved change to undo.".into(),
                count => changed(count),
            })
        });
    }

    fn bulk_dialog(&self, icon: Icon, title: &str, fields: impl FnOnce(&gtk::Box) -> Apply) {
        if let Some((dialog, _)) = self.build_dialog(icon, title, fields) {
            dialog.present();
        }
    }

    /// Build a dialog for a command. Returned with it is its **Apply** button.
    pub(super) fn build_dialog(
        &self,
        icon: Icon,
        title: &str,
        fields: impl FnOnce(&gtk::Box) -> Apply,
    ) -> Option<(gtk::Window, gtk::Button)> {
        let canvas = self.obj();
        let window = canvas.root().and_downcast::<gtk::Window>()?;
        let (dialog, content) = dialog::titled(&window, icon, title, 420);
        content.set_spacing(6);
        let apply = fields(&content);
        let error = gtk::Label::builder()
            .wrap(true)
            .xalign(0.0)
            .visible(false)
            .build();
        content.append(&error);
        let commit = gtk::Button::with_label("Apply");
        dialog::buttons(&dialog, &content, &commit);
        let generation = self.grid_generation.get();
        commit.connect_clicked(glib::clone!(
            #[weak]
            canvas,
            #[weak]
            dialog,
            move |_| {
                let imp = canvas.imp();
                if generation == imp.grid_generation.get() {
                    match imp.apply_bulk(&apply) {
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
        Some((dialog, commit))
    }
}

/// What a dialog does to the grid, with the message for the status line or what is wrong.
pub(super) type Apply = Box<dyn Fn(&mut Grid) -> Result<String, String>>;

/// The status message after a command changed this number of `cells`.
pub(super) fn changed(cells: usize) -> String {
    match cells {
        0 => "No cells changed".into(),
        _ => format!("{} changed", count(cells, "cell", "cells")),
    }
}

fn fill_fields(content: &gtk::Box) -> Apply {
    let value = whole_text(
        content,
        "Value for selected cells only (leave blank to clear)",
    );
    Box::new(move |grid| {
        let value = value()?;
        Ok(changed(if value.is_empty() {
            grid.clear_selected()
        } else {
            grid.fill(&value)
        }))
    })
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
    let pattern = whole_text(content, "Find");
    let replacement = whole_text(content, "Replace with");
    let regex = check(content, "Regular expression");
    let sensitive = check(content, "Match case");
    let all = check(content, "Entire grid");
    Box::new(move |grid| {
        grid.replace(
            &pattern()?,
            &replacement()?,
            regex.is_active(),
            sensitive.is_active(),
            all.is_active(),
        )
        .map(changed)
        .map_err(|error| error.to_string())
    })
}

/// Add an entry whose text is only used if it has all of it.
fn whole_text(
    content: &gtk::Box,
    label: &str,
) -> impl Fn() -> Result<glib::GString, String> + use<> {
    let entry = entry(content, label);
    let cut = entry_limit::watch(&entry);
    move || {
        if cut.get() {
            return Err("This text is too long, so its end may be missing.".into());
        }
        Ok(entry.text())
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
