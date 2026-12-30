//! Changing the sound in the window of the equalizer.

use gtk::prelude::*;

use crate::ui::{
    appearance::Panel,
    opened,
    testing::{assert_colored, button, widgets},
};

use super::{activate, build, paths, wait_for};

/// The values above the sliders, that of the preamp first.
fn values(window: &gtk::Window) -> Vec<String> {
    let grid = widgets::<gtk::Grid>(window).remove(0);
    let values = (1..).zip(widgets::<gtk::Scale>(window)).map(|(index, _)| {
        // The line behind the preamp has a column of its own.
        let column = if index == 1 { 1 } else { index + 1 };
        let value = grid.child_at(column, 0).and_downcast::<gtk::Label>();
        value.unwrap().text().to_string()
    });
    values.collect()
}

fn preset(window: &gtk::Window) -> String {
    let choice = widgets::<gtk::MenuButton>(window).remove(0);
    widgets::<gtk::Label>(&choice).remove(0).text().into()
}

/// Turn the equalizer on, change a band and keep that as a preset. The player hears of each change,
/// and all of it is there at the next start.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, None);
    window.present();
    wait_for(|| library.state.borrow().is_idle());
    let bar = &library.player;
    let tip = || bar.equalizer.tooltip_text().unwrap();
    assert_eq!(tip(), "Equalizer: off");
    bar.equalizer.emit_clicked();
    assert!(!bar.equalizer.is_active(), "only its window is open");
    let equalizer = opened("Equalizer");
    assert!(!equalizer.is_modal());
    assert_colored(&equalizer, Panel::Playlist);
    let sliders = widgets::<gtk::Scale>(&equalizer);
    let [flat, close] =
        ["_Reset to Flat", "_Close"].map(|label| button(equalizer.upcast_ref(), label).unwrap());
    assert!(!sliders[0].is_sensitive() && !flat.is_sensitive() && close.is_sensitive());

    let enabled = widgets::<gtk::CheckButton>(&equalizer).remove(0);
    enabled.activate();
    assert!(sliders[0].is_sensitive() && flat.is_sensitive());
    assert!(bar.equalizer.is_active());
    assert_eq!(tip(), "Equalizer: Flat");
    let heard = || (bar.equalizing.heard().preamp, bar.equalizing.heard().bands);
    let set = |slider: usize, value: f64| {
        let jump = gtk::ScrollType::Jump;
        sliders[slider].emit_by_name::<bool>("change-value", &[&jump, &value]);
    };
    set(0, -3.4);
    set(10, 5.0);
    assert_eq!(heard(), (-3, [0, 0, 0, 0, 0, 0, 0, 0, 0, 5]));
    wait_for(|| crate::ui::key_file::read(&paths.player).integer("Equalizer", "preamp") == Ok(-3));
    let shown = ["−3", "0", "0", "0", "0", "0", "0", "0", "0", "0", "+5"];
    assert_eq!(values(&equalizer), shown);
    assert_eq!(
        (preset(&equalizer).as_str(), tip().as_str()),
        ("Custom", "Equalizer: Custom")
    );

    button(equalizer.upcast_ref(), "_Save")
        .unwrap()
        .emit_clicked();
    let save = opened("Save Preset");
    widgets::<gtk::Entry>(&save).remove(0).set_text("Bright");
    save.default_widget()
        .and_downcast::<gtk::Button>()
        .unwrap()
        .emit_clicked();
    wait_for(|| !save.is_visible());
    assert_eq!(
        (preset(&equalizer).as_str(), tip().as_str()),
        ("Bright", "Equalizer: Bright")
    );
    flat.emit_clicked();
    assert_eq!(heard(), (0, [0; 10]));
    assert_eq!(values(&equalizer), ["0"; 11]);
    assert_eq!(preset(&equalizer), "Flat");
    equalizer
        .child()
        .unwrap()
        .activate_action("preset.choose", None)
        .unwrap_err();
    let row = widgets::<gtk::MenuButton>(&equalizer).remove(0);
    row.activate_action("preset.choose", Some(&8_i32.to_variant()))
        .unwrap();
    assert_eq!(heard(), (-3, [0, 0, 0, 0, 0, 0, 0, 0, 0, 5]));
    assert_eq!(values(&equalizer), shown);

    // The button shows the window that is open, and does not turn anything off.
    activate(&library, "equalizer");
    let windows = gtk::Window::list_toplevels().into_iter();
    let titles = windows.filter_map(|window| window.downcast::<gtk::Window>().ok()?.title());
    assert_eq!(titles.filter(|title| title == "Equalizer").count(), 1);
    assert!(bar.equalizer.is_active());
    window.close();
    wait_for(|| !window.is_visible());
    assert!(!equalizer.is_visible(), "it closes with the library");
    let (window, library) = build(app, &paths, None);
    window.present();
    let bar = &library.player;
    assert_eq!(bar.equalizer.tooltip_text().unwrap(), "Equalizer: Bright");
    assert_eq!(bar.equalizing.heard().bands[9], 5);
    window.close();
}
