//! Count the beats the user taps for one song.

use std::{
    cell::{Cell, RefCell},
    iter,
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{gdk, glib, prelude::*, subclass::prelude::*};
use media_organizer::{folder::bpm, grid::RecordId, tr, tr_count, tr_in};

use super::Cells;
use crate::ui::{
    cells::{changed, split},
    icons::Icon,
};

#[derive(Default)]
struct Taps {
    first: Option<Instant>,
    last: Option<Instant>,
    count: u32,
}

impl Taps {
    fn add(&mut self, now: Instant) {
        if let Some(last) = self.last {
            let since = now.duration_since(last);
            if since < Duration::from_millis(100) {
                return;
            }
            if since > Duration::from_secs(3) {
                *self = Self::default();
            }
        }
        self.first.get_or_insert(now);
        self.last = Some(now);
        self.count += 1;
    }

    fn bpm(&self) -> Option<String> {
        let elapsed = self.last?.duration_since(self.first?).as_secs_f64();
        (self.count >= 2).then(|| {
            (60.0 * f64::from(self.count - 1) / elapsed)
                .round()
                .to_string()
        })
    }
}

/// Set the BPM of a song to the rate at which the user taps, and of `others` to the same.
pub(in crate::ui) fn open(
    parent: &gtk::Window,
    cells: &Cells,
    record: RecordId,
    others: &[RecordId],
) {
    let Some(cell) = bpm::cell(&cells.grid(), record) else {
        return;
    };
    if !cells.grid().editable(cell) {
        cells.report(tr!("BPM is read-only"));
        return;
    }
    let all = iter::once(&record).chain(others);
    let all: Vec<_> = all
        .filter_map(|&record| bpm::cell(&cells.grid(), record))
        .collect();
    let title = tr!(
        "Tap BPM for “{song}”",
        song = split::song(&cells.grid(), cell)
    );
    let taps = Rc::new(RefCell::new(Taps::default()));
    let display = gtk::Label::builder().css_classes(["dialog-title"]).build();
    let tap = gtk::Button::builder()
        // Translators: The user presses this button on each beat of the song.
        .label(tr_in!("button", "Tap"))
        .height_request(56)
        .build();
    let reset = gtk::Button::with_label(tr_in!("button", "Reset"));
    let (dialog, apply) = cells.build_dialog(parent, Icon::Play, &title, |content| {
        if let Some(controls) = cells.imp().listen.get().and_then(|listen| listen(record)) {
            controls.set_halign(gtk::Align::Center);
            content.append(&controls);
        }
        content.append(&display);
        content.append(&gtk::Label::new(Some(tr!(
            "Press Space or click Tap on each beat."
        ))));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        tap.set_hexpand(true);
        row.append(&tap);
        row.append(&reset);
        content.append(&row);
        let taps = Rc::clone(&taps);
        Box::new(move |grid| {
            let bpm = taps.borrow().bpm().ok_or(tr!("Tap at least twice"))?;
            Ok(changed(
                grid.resplit(all.iter().map(|&cell| (cell, bpm.clone()))),
            ))
        })
    });
    let update = glib::clone!(
        #[weak]
        reset,
        #[weak]
        apply,
        move |taps: &Taps| {
            reset.set_sensitive(taps.count > 0);
            apply.set_sensitive(taps.count >= 2);
            let text = match taps.bpm() {
                Some(bpm) => tr_count!(
                    "{bpm} BPM · {taps} tap",
                    "{bpm} BPM · {taps} taps",
                    taps = taps.count,
                    bpm
                ),
                None if taps.count == 1 => tr!("Tap again").to_owned(),
                None => tr!("— BPM").to_owned(),
            };
            display.set_text(&text);
        }
    );
    update(&taps.borrow());
    let update = Rc::new(update);
    tap.connect_clicked(glib::clone!(
        #[strong]
        taps,
        #[strong]
        update,
        move |_| {
            taps.borrow_mut().add(Instant::now());
            update(&taps.borrow());
        }
    ));
    reset.connect_clicked(glib::clone!(
        #[weak]
        tap,
        move |_| {
            taps.replace(Taps::default());
            update(&taps.borrow());
            tap.grab_focus();
        }
    ));
    space_taps(&dialog, &tap);
    dialog.present();
    tap.grab_focus();
}

/// A held key is one beat, however long the desktop repeats it.
fn space_taps(dialog: &gtk::Window, tap: &gtk::Button) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let down = Rc::new(Cell::new(false));
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        tap,
        #[strong]
        down,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, modifiers| {
            if key != gdk::Key::space
                || !(modifiers & gtk::accelerator_get_default_mod_mask()).is_empty()
            {
                return glib::Propagation::Proceed;
            }
            if !down.replace(true) {
                tap.emit_clicked();
            }
            glib::Propagation::Stop
        }
    ));
    keys.connect_key_released(move |_, key, _, _| {
        if key == gdk::Key::space {
            down.set(false);
        }
    });
    dialog.add_controller(keys);
}

#[test]
fn count_intervals_and_start_over_after_a_pause() {
    let mut taps = Taps::default();
    let start = Instant::now();
    for ms in [0, 20, 490, 1010, 1500] {
        taps.add(start + Duration::from_millis(ms));
    }
    assert_eq!(taps.count, 4);
    assert_eq!(taps.bpm().as_deref(), Some("120"));
    taps.add(start + Duration::from_secs(5));
    assert_eq!(taps.count, 1);
    assert!(taps.bpm().is_none());
}
