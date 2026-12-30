use gtk::{gio, glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    grid::{Grid, LetterCase},
    reorder::To,
    tr, tr_mark, translation,
};

use super::{Canvas, column_menu::COLUMN_MENU, picture::hint};
use crate::ui::{
    cells::{
        Apply, auto_number, changed, credits, entry, entry_limit, lookup, split_selected,
        tags_from_name, values,
    },
    icons::Icon,
};

/// A command of a button or a menu, installed on the canvas as the action `grid.<name>`.
pub(in crate::ui) struct MenuCommand {
    label: &'static str,
    pub(in crate::ui) name: &'static str,
    /// Key bindings in GTK accelerator syntax. The key of the cell button is not one of them, as
    /// `Canvas::handle_grid_key` finds out which command it stands for.
    keys: &'static [&'static str],
    run: fn(&Canvas),
}

impl MenuCommand {
    pub(in crate::ui) fn label(&self) -> &'static str {
        translation::find(self.label)
    }

    pub(in crate::ui) fn item(&self, action: &str) -> gio::MenuItem {
        let item = gio::MenuItem::new(Some(self.label()), Some(action));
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

/// A command whose `label` is marked with [`tr_mark!`].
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
    command(tr_mark!("Undo"), "undo", &["<Control>z"], Canvas::undo),
    command(
        tr_mark!("Redo"),
        "redo",
        &["<Control><Shift>z", "<Control>y"],
        Canvas::redo,
    ),
];

/// What the context menu of a cell starts with.
pub(super) static CELL_MENU: [&[MenuCommand]; 1] = [&[
    command(tr_mark!("Cut"), "cut", &["<Control>x"], Canvas::cut),
    command(tr_mark!("Copy"), "copy", &["<Control>c"], Canvas::copy),
    command(tr_mark!("Paste"), "paste", &["<Control>v"], Canvas::paste),
    command(
        tr_mark!("Select All"),
        "select-all",
        &["<Control>a"],
        |imp| {
            imp.grid_mut().select_all();
        },
    ),
]];

/// What the context menu of a cell also has if the cell shows the value of the recording of a song, or
/// would do so without a value of its own.
pub(super) static KEEP_EMPTY_MENU: [&[MenuCommand]; 1] =
    [&[command(tr_mark!("Keep Empty"), "keep-empty", &[], |imp| {
        imp.run_bulk(Grid::keep_empty_selected);
    })]];

/// The menu **More** below the grid, with a separator between the groups.
pub(in crate::ui) static MORE_MENU: [&[MenuCommand]; 6] = [
    &[
        command(tr_mark!("Fill Down"), "fill-down", &["<Control>d"], |imp| {
            imp.run_bulk(Grid::fill_down);
            imp.reveal_cursor();
        }),
        command(tr_mark!("Fill with Value"), "fill", &[], |imp| {
            imp.bulk_dialog(Icon::Fill, tr!("Fill with Value"), fill_fields);
        }),
        command(tr_mark!("Auto-number"), "number", &[], |imp| {
            let grid = imp.grid();
            let Some(cursor) = grid.cursor() else {
                imp.report(tr!("Select a column to number"));
                return;
            };
            let title = grid.title(grid.field(cursor.column));
            let scope = match grid.number_from_row() {
                Some(row) => tr!(
                    // Translators: {title} is the name of a column.
                    "{title} · rows {first} through {last}",
                    title,
                    first = row + 1,
                    last = grid.rows()
                ),
                None => tr!(
                    // Translators: {title} is the name of a column.
                    "{title} · selected cells only",
                    title
                ),
            };
            drop(grid);
            if let Some(window) = imp.window() {
                auto_number(&imp.cells, &window, &scope);
            }
        }),
    ],
    &[
        command(
            tr_mark!("Find and Replace"),
            "replace",
            &["<Control>h"],
            |imp| {
                imp.bulk_dialog(Icon::Search, tr!("Find and Replace"), replace_fields);
            },
        ),
        command(tr_mark!("Tags from File Name"), "from-name", &[], |imp| {
            if let Some(window) = imp.window() {
                tags_from_name(&imp.cells, &window);
            }
        }),
        command(tr_mark!("Look Up Tags"), "look-up", &[], |imp| {
            if let Some(window) = imp.window() {
                lookup::open(&imp.cells, &window, lookup::Rows::Files);
            }
        }),
    ],
    &[
        command(tr_mark!("Split Cell"), "split", &[], Canvas::split_cell),
        command(
            tr_mark!("Split Multiple Artists"),
            "split-selected",
            &[],
            |imp| {
                split_selected(&imp.cells);
            },
        ),
        command(
            tr_mark!("Split Multiple Values"),
            "split-selected-values",
            &[],
            |imp| {
                values::split_selected(&imp.cells);
            },
        ),
        command(tr_mark!("Edit Credits"), "credits", &[], |imp| {
            if let Some(window) = imp.window() {
                credits::open(&imp.cells, &window);
            }
        }),
        command(
            tr_mark!("Edit Pictures"),
            "pictures",
            &[],
            Canvas::edit_pictures,
        ),
    ],
    &[
        command(tr_mark!("Uppercase"), "upper", &[], |imp| {
            imp.run_bulk(|grid| grid.convert_case(LetterCase::Upper));
        }),
        command(tr_mark!("Lowercase"), "lower", &[], |imp| {
            imp.run_bulk(|grid| grid.convert_case(LetterCase::Lower));
        }),
        command(tr_mark!("Title Case"), "title", &[], |imp| {
            imp.run_bulk(|grid| grid.convert_case(LetterCase::Title));
        }),
        command(tr_mark!("Sentence Case"), "sentence", &[], |imp| {
            imp.run_bulk(|grid| grid.convert_case(LetterCase::Sentence));
        }),
    ],
    &[
        command(
            tr_mark!("Move Rows Up"),
            "move-rows-up",
            &["<Alt>Up", "<Alt>KP_Up"],
            |imp| imp.step_rows(To::Earlier),
        ),
        command(
            tr_mark!("Move Rows Down"),
            "move-rows-down",
            &["<Alt>Down", "<Alt>KP_Down"],
            |imp| imp.step_rows(To::Later),
        ),
    ],
    &[
        command(
            tr_mark!("Clear Cells"),
            "clear",
            &["Delete", "KP_Delete"],
            |imp| {
                let has_pictures = imp.cursor_has_pictures();
                imp.report_bulk(|grid| match grid.clear_selected() {
                    0 if has_pictures => Err(hint().to_owned()),
                    cells => Ok(changed(cells)),
                });
            },
        ),
        command(
            tr_mark!("Clear Visible Tags of Selected Files"),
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
    pub(in crate::ui) fn run_bulk(&self, apply: impl FnOnce(&mut Grid) -> usize) {
        self.cells.run_bulk(apply);
    }

    pub(super) fn report_bulk(&self, apply: impl FnOnce(&mut Grid) -> Result<String, String>) {
        self.cells.report_bulk(apply);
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
            self.cells.redo();
        }
    }

    fn undo(&self) {
        if !self.step_history(true) {
            self.cells.undo();
        }
    }

    fn bulk_dialog(&self, icon: Icon, title: &str, fields: impl FnOnce(&gtk::Box) -> Apply) {
        if let Some(window) = self.window() {
            let (dialog, _) = self.cells.build_dialog(&window, icon, title, fields);
            dialog.present();
        }
    }
}

fn fill_fields(content: &gtk::Box) -> Apply {
    let value = whole_text(
        content,
        tr!("Value for selected cells only (leave blank to clear)"),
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

fn replace_fields(content: &gtk::Box) -> Apply {
    let pattern = whole_text(content, tr!("Find"));
    let replacement = whole_text(content, tr!("Replace with"));
    let regex = check(content, tr!("Regular expression"));
    let sensitive = check(content, tr!("Match case"));
    let all = check(content, tr!("Entire grid"));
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
            return Err(tr!("This text is too long, so its end may be missing.").into());
        }
        Ok(entry.text())
    }
}

fn check(content: &gtk::Box, label: &str) -> gtk::CheckButton {
    let button = gtk::CheckButton::with_label(label);
    content.append(&button);
    button
}
