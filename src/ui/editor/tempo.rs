//! Tempo commands take the rows of the selection, even with no BPM column.

use std::rc::Rc;

use gtk::{gio, prelude::*};
use media_organizer::{folder::bpm, grid::RecordId, tags::Field, tr, tr_count};

use super::Editor;
use crate::ui::cells::tempo;

impl Editor {
    /// Offer all commands in a menu of their own, for the rows of the selection.
    pub(super) fn tempo_menu(self: &Rc<Self>, actions: &gio::SimpleActionGroup, menu: &gio::Menu) {
        if self.custom_tags.current().hidden(Field::Bpm) {
            return;
        }
        let bpm = gio::Menu::new();
        for (name, label) in [
            ("tap", tr!("Tap BPM")),
            ("calculate", tr!("Calculate BPM")),
            ("unsure", tr!("Select Unsure BPM")),
            ("halve", tr!("Halve BPM")),
            ("double", tr!("Double BPM")),
        ] {
            self.tempo_command(actions, &bpm, name, label);
        }
        menu.append_submenu(Some(Field::Bpm.display_name()), &bpm);
    }

    /// Only offer to calculate the tempos of all songs.
    pub(in crate::ui) fn offer_tempos(
        self: &Rc<Self>,
        actions: &gio::SimpleActionGroup,
        menu: &gio::Menu,
    ) {
        if !self.custom_tags.current().hidden(Field::Bpm) {
            self.tempo_command(actions, menu, "calculate", tr!("Calculate BPM"));
        }
    }

    fn tempo_command(
        self: &Rc<Self>,
        actions: &gio::SimpleActionGroup,
        menu: &gio::Menu,
        name: &'static str,
        label: &str,
    ) {
        let action = gio::SimpleAction::new(&format!("{name}-bpm"), None);
        let editor = Rc::downgrade(self);
        action.connect_activate(move |_, _| {
            if let Some(editor) = editor.upgrade() {
                editor.tempo(name);
            }
        });
        actions.add_action(&action);
        menu.append(Some(label), Some(&format!("batch.{name}-bpm")));
    }

    fn tempo(&self, name: &str) {
        let Some(window) = self.window() else { return };
        if !self.ready() {
            return;
        }
        let cells = &self.cells;
        let records = self.front.chosen();
        if records.is_empty() {
            return;
        }
        match name {
            "tap" => {
                if let Some(cursor) = cells.grid().cursor() {
                    let record = cells.grid().cell(cursor).record;
                    tempo::tap(&window, cells, record, &[]);
                }
            }
            "calculate" => tempo::calculate(&window, cells, records),
            "unsure" => self.select_unsure(),
            _ => cells.run_bulk(|grid| bpm::scale(grid, &records, name == "double")),
        }
    }

    fn select_unsure(&self) {
        let unsure: Vec<RecordId> = {
            let grid = self.cells.grid();
            (0..grid.rows())
                .filter_map(|row| grid.record_at(row))
                .filter(|&record| bpm::unsure(&grid, record))
                .collect()
        };
        if unsure.is_empty() {
            self.cells.report(tr!("No unsure BPM values in the list"));
        } else {
            self.front.show_files(&unsure);
            self.cells.report(tr_count!(
                "Unsure BPM · {files} selected",
                "Unsure BPM · {files} selected",
                files = unsure.len()
            ));
        }
    }
}
