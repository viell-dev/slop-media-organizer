//! Lyrics that move with the song in **Now Playing**.

use std::{cell::Cell, fmt::Write, fs, path::Path};

use gtk::prelude::*;
use lofty::{config::WriteOptions, ogg::tag::VorbisComments, tag::TagExt};

use crate::ui::testing::widgets;

use super::{Library, activate, build, input, paths, row, wait_for};

/// Lines that start every two seconds, from the tenth second on.
fn lines(name: &str) -> String {
    let mut text = String::new();
    for number in 0..20 {
        let start = 10 + 2 * number;
        writeln!(text, "[00:{start}.00]{name} {number}.").unwrap();
    }
    text
}

/// Do what is left to do.
fn settle() {
    for _ in 0..50 {
        gtk::glib::MainContext::default().iteration(false);
    }
}

/// A panel that was closed is where it would be now, unless the user looked at something else.
fn closed_panel(library: &Library, adjustment: &gtk::Adjustment) {
    let player = &library.player;
    let (words, panel) = (&player.now_playing.lyrics, &player.now_playing.widget);
    let heard = |line: &str| words.current().as_deref() == Some(line);
    for (from, to, follows) in [(3, 18, true), (18, 2, false)] {
        let line = |number| format!("Tag {number}.");
        wait_for(|| heard(&line(from)));
        adjustment.set_value(0.0);
        if follows {
            let clock = panel.frame_clock().unwrap();
            let frame = Cell::new(clock.frame_counter());
            panel.queue_draw();
            wait_for(|| {
                // Without a new frame, nothing is where it was scrolled to.
                let now = clock.frame_counter();
                if frame.replace(now) == now {
                    return false;
                }
                let sees = words.sees(&line(from));
                adjustment.set_value(adjustment.value() + if sees { 0.0 } else { 20.0 });
                sees
            });
        } else {
            wait_for(|| !words.sees(&line(from)));
        }
        panel.set_visible(false);
        words.click(&line(to));
        wait_for(|| player.time.text() == format!("0:{} / 1:00", 10 + 2 * to));
        assert!(heard(&line(from)), "nothing changes where nobody looks");
        panel.set_visible(true);
        wait_for(|| heard(&line(to)));
        if follows {
            wait_for(|| words.sees(&line(to)));
        } else {
            settle();
            assert!(adjustment.value() == 0.0, "it stays there");
        }
    }
}

/// Follow the lyrics of a song and then those of the file beside the next one, go to a line, and look
/// at another place in between.
pub(super) fn round_trip(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    fs::create_dir(&music).unwrap();
    let silence = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/playback/silence.flac");
    for (name, lyrics) in [("a.flac", lines("Tag")), ("b.flac", "Plain".to_owned())] {
        let song = music.join(name);
        fs::copy(&silence, &song).unwrap();
        let mut tags = VorbisComments::default();
        tags.push("LYRICS".into(), lyrics);
        tags.save_to_path(&song, WriteOptions::new()).unwrap();
        fs::write(song.with_extension("lrc"), lines("File")).unwrap();
    }
    let long = music.join("c.flac");
    fs::copy(&silence, &long).unwrap();
    let mut tags = VorbisComments::default();
    for name in ["TITLE", "ARTIST", "LYRICS"] {
        tags.push(name.into(), "La\n".repeat(50_000));
    }
    tags.save_to_path(&long, WriteOptions::new()).unwrap();
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.set_default_size(1000, 400);
    window.present();
    wait_for(|| library.summary.text() == "Music · 3 files");
    wait_for(|| library.state.borrow().is_idle());

    let player = &library.player;
    let words = &player.now_playing.lyrics;
    let heard = |line: &str| words.current().as_deref() == Some(line);
    let seek = |to: f64| {
        let step = gtk::ScrollType::Jump;
        let seek = &player.seek;
        seek.emit_by_name::<bool>("change-value", &[&step, &to]);
    };
    input::double_click_row(&library.canvas, row(&library, "a.flac"));
    wait_for(|| {
        words
            .text()
            .is_some_and(|text| text.starts_with("Tag 0.\nTag 1."))
    });
    assert_eq!((words.current(), words.source()), (None, None));
    wait_for(|| player.time.text() == "0:01 / 1:00");
    seek(9.7);
    wait_for(|| heard("Tag 0."));
    wait_for(|| heard("Tag 1."));
    assert!(player.seek.value() < 13.5, "it changes at the right time");

    // They scroll along as long as the line that is heard is in view.
    let scrolled = widgets::<gtk::ScrolledWindow>(&player.now_playing.widget).remove(0);
    let adjustment = scrolled.vadjustment();
    wait_for(|| adjustment.upper() > adjustment.page_size() * 1.5);
    adjustment.set_value(0.0);
    wait_for(|| words.sees("Tag 1."));
    assert!(!words.sees("Tag 18."));
    activate(&library, "play-pause");
    seek(46.5);
    wait_for(|| heard("Tag 18.") && words.sees("Tag 18."));
    adjustment.set_value(0.0);
    wait_for(|| !words.sees("Tag 18."));
    seek(44.5);
    wait_for(|| heard("Tag 17."));
    settle();
    assert!(
        adjustment.value() == 0.0,
        "the user looks at something else"
    );
    words.click("Tag 3.");
    wait_for(|| heard("Tag 3.") && player.time.text() == "0:16 / 1:00");

    closed_panel(&library, &adjustment);

    // The next song has its lyrics where those before were.
    words.click("Tag 19.");
    adjustment.set_value(adjustment.upper());
    wait_for(|| heard("Tag 19.") && words.sees("Tag 19."));
    input::double_click_row(&library.canvas, row(&library, "b.flac"));
    wait_for(|| words.source().is_some());
    assert_eq!(words.source().unwrap(), "From b.lrc");
    assert!(words.text().unwrap().starts_with("File 0.\n"));
    wait_for(|| words.sees("File 0."));
    seek(20.5);
    wait_for(|| heard("File 5."));
    activate(&library, "stop");
    wait_for(|| words.current().is_none());
    words.click("File 3.");
    assert_eq!(words.current(), None, "nothing is played");

    // The window would stand still for minutes if it showed all of these texts.
    assert!(!words.has_more());
    input::double_click_row(&library.canvas, row(&library, "c.flac"));
    wait_for(|| words.text().is_some_and(|text| text.starts_with("La\n")));
    let labels = widgets::<gtk::Label>(&player.now_playing.widget);
    let lengths = labels.iter().map(|label| label.text().lines().count());
    assert!(lengths.max() == Some(3000) && words.has_more());
    window.close();
    wait_for(|| !window.is_visible());
}
