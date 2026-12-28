//! Tempo commands shared by the table and the tag wizard.

mod tap;

use std::{
    cell::Cell,
    fmt::Write,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use gtk::{glib, prelude::*, subclass::prelude::*};
use media_organizer::{
    folder::bpm::{self, Tempos},
    grid::RecordId,
    tempo,
};

use super::Cells;
use crate::ui::{dialog, icons::Icon, measuring::Measuring};

pub(in crate::ui) use tap::open as tap;

pub(super) type Listen = Box<dyn Fn(RecordId) -> Option<gtk::Box>>;

impl Cells {
    /// Give a dialog for one record the buttons that play that song.
    pub(in crate::ui) fn connect_listen(
        &self,
        listen: impl Fn(RecordId) -> Option<gtk::Box> + 'static,
    ) {
        self.imp()
            .listen
            .set(Box::new(listen))
            .unwrap_or_else(|_| unreachable!());
    }
}

/// Each detector needs the sound and its spectrum in memory at once.
const WORKERS: usize = 2;

/// Warn before every calculation. Keep Stop available even when the caller has no progress bar.
pub(in crate::ui) fn calculate(parent: &gtk::Window, cells: &Cells, records: Vec<RecordId>) {
    let (window, content) = dialog::titled(parent, Icon::Warning, "Calculate BPM", 430);
    let note = explanation(records.len());
    content.append(&note);
    let replace = gtk::CheckButton::with_label("Replace existing BPM values");
    let existing = records
        .iter()
        .filter(|&&record| {
            let grid = cells.grid();
            bpm::cell(&grid, record).is_some_and(|cell| !grid.value(cell).is_empty())
        })
        .count();
    replace.set_visible(existing > 0);
    content.append(&replace);
    let calculate = gtk::Button::with_label("Calculate");
    let missing = existing < records.len();
    calculate.set_sensitive(missing);
    replace.connect_toggled(glib::clone!(
        #[weak]
        calculate,
        move |button| {
            calculate.set_sensitive(button.is_active() || missing);
        }
    ));
    let cancel = dialog::buttons(&window, &content, &calculate);
    let generation = cells.generation();
    let running = Rc::new(Cell::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    window.connect_close_request(glib::clone!(
        #[strong]
        running,
        #[strong]
        stop,
        move |_| {
            if running.get() {
                stop.store(true, Ordering::Relaxed);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
    ));
    calculate.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        cells,
        move |calculate| {
            if cells.generation() != generation || running.replace(true) {
                return;
            }
            let mut tempos = Tempos::new(&cells.grid(), &records, replace.is_active());
            let measuring = Measuring::for_rows(
                &cells.grid(),
                tempos.files(),
                &stop,
                WORKERS,
                tempo::measure_parts,
            );
            replace.set_visible(false);
            calculate.set_visible(false);
            cancel.set_label("Stop");
            cancel.grab_focus();
            let stop = Arc::clone(&stop);
            let running = Rc::clone(&running);
            let note = note.clone();
            glib::spawn_future_local(async move {
                measuring
                    .run(
                        &cells,
                        &stop,
                        |text| note.set_text(text),
                        |row, result| tempos.add(row, result),
                    )
                    .await;
                if generation == cells.generation() && window.is_visible() {
                    let (consistent, unsure, skipped) = tempos.apply(&mut cells.grid_mut());
                    let mut text = format!("BPM · {consistent} consistent · {unsure} unsure");
                    if skipped > 0 {
                        let _ = write!(text, " · {skipped} skipped");
                    }
                    if stop.load(Ordering::Relaxed) {
                        text.insert_str(0, "Stopped · ");
                    }
                    cells.report(text);
                }
                running.set(false);
                window.close();
            });
        }
    ));
    window.present();
}

/// What to know before a calculation for so many songs.
fn explanation(songs: usize) -> gtk::Label {
    let songs = match songs {
        1 => "one song".to_owned(),
        songs => format!("{songs} songs"),
    };
    gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .yalign(0.0)
        // The buttons stay where they are when the progress takes its place.
        .vexpand(true)
        .label(format!(
            "This calculates the tempo of {songs} from the sound.\n\n\
             Calculated tempos can be wildly wrong. Consistent means the estimates agree. \
             Even halving or doubling the number may miss the beat. Check by ear before saving.\n\n\
             A question mark beside a row and its BPM means the result is unsure."
        ))
        .build()
}

/// The text in a tooltip and for a screen reader. A question mark is never part of a tag.
pub(in crate::ui) fn hint(
    grid: &media_organizer::grid::Grid,
    cell: media_organizer::grid::CellId,
) -> Option<&'static str> {
    Some(match bpm::level(grid, cell)? {
        tempo::Level::Consistent => {
            "Consistent BPM · Both detectors and three parts of the song agree"
        }
        tempo::Level::Unsure => "Unsure BPM · Tap along to check the tempo",
    })
}
