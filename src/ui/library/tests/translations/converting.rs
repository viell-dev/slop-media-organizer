//! **Convert Files** and **Rip Songs**.

use media_organizer::{convert::Search, tr, tr_count};

use super::{
    super::{
        converting::{is_offered, press},
        ripping, *,
    },
    check, unmarked,
};

/// Check the texts of a window, apart from the names of files, a title and the results with a sign.
#[track_caller]
fn look(place: &str, window: &gtk::Window, least: usize) {
    let (marked, mut missing) = unmarked(window);
    missing.retain(|text| {
        let has_sign = text.starts_with("✓ ") || text.starts_with("⚠ ⟦");
        // What is uncertain in a song, after the name of its file.
        let is_uncertain = text.contains(".flac: ⟦") && text.ends_with("⟧.");
        let is_file = Path::new(text)
            .extension()
            .is_some_and(|end| end == "flac" || end == "mp3");
        let is_value = is_file || text == "GLASS HARBOR";
        !has_sign && !is_uncertain && !is_value && !SOUNDS.contains(&text.as_str())
    });
    check(place, (marked, missing), least);
}

fn close(window: &gtk::Window) {
    window.close();
    wait_for(|| !window.is_visible());
}

pub(super) fn open_all(app: &gtk::Application) {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Music");
    let texts = dir.path().join("texts");
    fs::create_dir(&music).unwrap();
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    fs::copy(fixtures.join("tone.flac"), music.join("One.flac")).unwrap();
    ripping::write_texts(&texts, ["Ada Fern", "Ada Fern", "Ada Fern", ""]);
    ripping::insert([2, 3, 1], &texts);
    let paths = paths(dir.path());
    let (window, library) = build(app, &paths, Some(music));
    window.present();
    wait_for_library(&library, 1, 0);
    let has_program = Search::new(None, &paths.programs).program.is_some();
    convert(&library, has_program);
    rip(&library, has_program);
    window.close();
    wait_for(|| !window.is_visible());
    ripping::remove();
}

fn open(library: &Library, file: &str) -> gtk::Window {
    wait_for(|| library.state.borrow().is_idle());
    wait_for(|| names(library).iter().any(|name| name == file));
    select(library, &[file]);
    wait_for(|| enabled(library, "convert-files"));
    activate(library, "convert-files");
    opened(tr!("Convert Files"))
}

fn convert(library: &Library, has_program: bool) {
    let window = open(library, "One.flac");
    if !has_program {
        look("Convert Files without FFmpeg", &window, 40);
        return close(&window);
    }
    let count = 1;
    let commit = tr_count!("Convert {count} File", "Convert {count} Files", count);
    wait_for(|| is_offered(&window, &commit));
    look("Convert Files", &window, 80);
    press(&window, tr!("Show Advanced Settings"));
    look("the advanced view", &window, 80);
    press(&window, &commit);
    wait_for(|| is_offered(&window, tr!("Close")));
    look("Convert Files at the end", &window, 80);
    close(&window);

    let window = open(library, "One.mp3");
    look("Convert Files without a format", &window, 80);
    close(&window);
}

fn rip(library: &Rc<Library>, has_program: bool) {
    let window = ripping::open(library, &[1, 2]);
    if !has_program {
        wait_for(|| {
            let search = widgets::<gtk::Label>(&window).into_iter();
            let mut shown = search.filter(WidgetExt::is_mapped);
            shown.any(|label| label.text().contains("FFmpeg"))
        });
        look("Rip Songs without FFmpeg", &window, 40);
        return close(&window);
    }
    let songs = 2;
    let commit = tr_count!("Rip {songs} Song", "Rip {songs} Songs", songs);
    wait_for(|| is_offered(&window, &commit));
    look("Rip Songs", &window, 80);
    press(&window, &commit);
    wait_for(|| is_offered(&window, tr!("Close")));
    look("Rip Songs at the end", &window, 80);
    close(&window);
}

// Still to be marked: what the files have, and what the formats are good for.
const SOUNDS: &[&str] = &[
    "FLAC, 44.1 kHz, 16 bit",
    "Lossless: the sound stays exactly as it is. Files are about half as large as WAV.",
    "Lossy: small files that play everywhere. Best variable quality (V0), often about 245 kbit/s.",
];
