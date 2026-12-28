//! The commands beside the BPM of a song.

use super::*;
use crate::ui::testing::{tap_tempo, write_tones};

/// The numbers of all files. Those of the others are only seen after going there.
fn tempos(form: &Form) -> [String; 3] {
    let tempos = [(); 3].map(|()| {
        let tempo = form.value("BPM");
        form.next();
        tempo
    });
    form.previous();
    form.previous();
    tempos
}

fn command(form: &Form, name: &str) {
    form.entry("BPM").activate_action(name, None).unwrap();
    form.catch_up();
}

/// Run a calculation to its end.
fn calculate(form: &Form, replace: bool) {
    let dialog = opened("Calculate BPM");
    let option = widgets::<gtk::CheckButton>(&dialog).remove(0);
    assert_eq!(option.is_visible(), replace);
    option.set_active(replace);
    press(&dialog, "Calculate");
    wait_for(|| !dialog.is_visible());
    form.catch_up();
}

pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    for (name, beats) in [("a.wav", 6), ("b.wav", 6), ("c.wav", 0)] {
        write_tones(
            &music.join(name),
            &[&[0.5][..], &[0.0, 0.5].repeat(beats)].concat(),
        );
    }
    let (window, library) = build(app, &paths(dir.path()), Some(music.clone()));
    window.present();
    wait_for(|| settled(&library, 3, 0));
    library
        .canvas
        .activate_action("grid.select-all", None)
        .unwrap();
    let form = Form::open(&library);
    // The table has more commands, as it has a selection.
    assert!(form.window.activate_action("batch.tap-bpm", None).is_err());
    one_song(&form);
    all_songs(&form);
    form.save();
    let bpm = |name: &str| saved(&music.join(name), [Field::Bpm, Field::Title, Field::Artist]);
    assert_eq!(bpm("c.wav")[0], "100");
    window.close();
    wait_for(|| !window.is_visible());
}

/// With an open lock, everything is only for the song that is shown.
fn one_song(form: &Form) {
    form.entry("BPM").grab_focus();
    assert!(form.press(Key::F4, Mod::empty()));
    let tap = opened("Tap BPM for “a.wav”");
    tap_tempo(&tap);
    form.catch_up();
    let tapped = form.value("BPM");
    assert_ne!(tapped, "");
    assert!(form.has_focus("BPM"));
    assert_eq!(tempos(form), [&tapped, "", ""]);
    form.undo();

    form.write("BPM", "60");
    command(form, "field.double");
    assert_eq!(tempos(form), ["120", "", ""], "what was typed counts");
    form.undo();
    form.undo();

    let unsure = || form.label("? Unsure");
    assert!(!unsure().is_visible());
    press(&form.window, "Calculate…");
    calculate(form, false);
    let calculated = form.value("BPM");
    assert_ne!(calculated, "");
    assert_eq!(tempos(form), [&calculated, "", ""]);
    assert!(unsure().is_visible());
    let files: gtk::ListView = widgets(&form.window).remove(0);
    let marks = widgets::<gtk::Label>(&files).into_iter();
    let marks = marks.filter(|label| label.text() == "?" && label.is_visible());
    assert_eq!(marks.count(), 1);
    form.write("BPM", "100");
    form.next();
    form.previous();
    assert!(!unsure().is_visible(), "it is a number of the user now");
}

/// With a closed one, it is for all of them.
fn all_songs(form: &Form) {
    form.lock("BPM").emit_clicked();
    assert_eq!(tempos(form), ["100"; 3]);
    command(form, "field.halve");
    assert_eq!(tempos(form), ["50"; 3]);
    form.undo();

    press(&form.window, "Tap…");
    tap_tempo(&opened("Tap BPM for “a.wav”"));
    form.catch_up();
    let tapped = form.value("BPM");
    assert_ne!(tapped, "100");
    assert_eq!(tempos(form), [&*tapped; 3]);
    assert!(form.lock("BPM").is_active());
    form.undo();

    // Nothing is found in the last one, so the songs do not have the same value then.
    command(form, "field.calculate");
    calculate(form, true);
    let [first, second, last] = tempos(form);
    assert!(first != "100" && second == first && last == "100");
    assert!(!form.lock("BPM").is_active());
    form.undo();

    form.window
        .activate_action("batch.calculate-bpm", None)
        .unwrap();
    calculate(form, true);
    assert_eq!(
        tempos(form),
        [&*first, &first, "100"],
        "it is for all files"
    );
}
