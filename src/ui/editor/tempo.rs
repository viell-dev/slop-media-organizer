//! Tempo commands take the rows of the selection, even with no BPM column.

use std::rc::Rc;

use gtk::{gio, prelude::*};
use media_organizer::{folder::bpm, grid::RecordId, tags::Field};

use super::Editor;
use crate::ui::cells::tempo;

impl Editor {
    pub(super) fn tempo_menu(self: &Rc<Self>, actions: &gio::SimpleActionGroup, menu: &gio::Menu) {
        if self.custom_tags.current().hidden(Field::Bpm) {
            return;
        }
        let bpm = gio::Menu::new();
        for (name, label) in [
            ("tap", "Tap BPM…"),
            ("calculate", "Calculate BPM…"),
            ("unsure", "Select Unsure BPM"),
            ("halve", "Halve BPM"),
            ("double", "Double BPM"),
        ] {
            let action = gio::SimpleAction::new(&format!("{name}-bpm"), None);
            let editor = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(editor) = editor.upgrade() {
                    editor.tempo(name);
                }
            });
            actions.add_action(&action);
            bpm.append(Some(label), Some(&format!("batch.{name}-bpm")));
        }
        menu.append_submenu(Some("BPM"), &bpm);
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
                    tempo::tap(&window, cells, record);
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
            self.cells.report("No unsure BPM values in the list");
        } else {
            self.front.show_files(&unsure);
            self.cells
                .report(format!("Unsure BPM · {} selected", unsure.len()));
        }
    }
}
