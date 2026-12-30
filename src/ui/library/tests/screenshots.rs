//! The pictures of the app on the documentation site, taken of its windows with a made-up
//! collection. `docs/screenshots.sh` runs this part alone and keeps the pictures. In the other runs
//! they go into a temporary folder, so that a change to the windows that breaks them shows at once.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gtk::{glib, graphene, prelude::*};
use lofty::{
    config::WriteOptions,
    id3::v2::Id3v2Tag,
    picture::{MimeType, Picture, PictureType},
    tag::TagExt,
};
use media_organizer::{
    folder::Column,
    grid::{CellId, Grid, RecordId},
    tags::{self, Custom, Field},
};

use super::{
    Library, Paths, Target, activate, build, editor_dialog, field, input, paths, row, select,
    wait_for, wait_for_library,
};
use crate::ui::testing::respond;

/// An album that nobody has made.
struct Album {
    artist: &'static str,
    title: &'static str,
    year: &'static str,
    genre: &'static str,
    /// The colors of its cover, from one corner to the other.
    colors: [[u8; 3]; 2],
    /// The title of each song, and how many seconds it lasts.
    songs: &'static [(&'static str, usize)],
}

const ALBUMS: [Album; 3] = [
    Album {
        artist: "Tin Lanterns",
        title: "Night Ferry",
        year: "2021",
        genre: "Indie Folk",
        colors: [[32, 88, 152], [255, 169, 71]],
        // The quick guide corrects the last title.
        songs: &[
            ("Lamplight", 222),
            ("Salt Road", 245),
            ("Night Ferry", 317),
            ("Cold Harbor", 208),
            ("Paper boats", 174),
        ],
    },
    Album {
        artist: "Velvet Static",
        title: "Paper Maps",
        year: "2019",
        genre: "Synthpop",
        colors: [[81, 40, 130], [255, 113, 159]],
        songs: &[
            ("Signal Fires", 231),
            ("Paper Maps", 262),
            ("Tidewater", 189),
            ("Afterglow Avenue", 287),
        ],
    },
    Album {
        artist: "Northern Quay",
        title: "Low Tide Signals",
        year: "2023",
        genre: "Post-Rock",
        colors: [[8, 104, 94], [185, 241, 217]],
        songs: &[
            ("Harbor Bells", 372),
            ("Low Tide", 278),
            ("Breakwater", 423),
            ("The Long Way Out", 386),
        ],
    },
];

/// The song that the pictures play.
const PLAYED: &str = "02 Salt Road.mp3";

/// How many songs the collection has.
fn songs() -> usize {
    ALBUMS.iter().map(|album| album.songs.len()).sum()
}

/// A square front cover that goes from one color to the other, with a disc in its middle.
fn cover([from, to]: [[u8; 3]; 2]) -> Picture {
    const SIDE: u32 = 480;
    let mut pixels = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let [across, down] = [x, y].map(|at| at.abs_diff(SIDE / 2));
            let in_disc = across * across + down * down < (SIDE / 4) * (SIDE / 4);
            // The disc has the colors the other way around.
            let far = if in_disc { 2 * SIDE - x - y } else { x + y };
            let mix = |index: usize| {
                let [from, to] = [from, to].map(|color| u32::from(color[index]));
                u8::try_from((from * (2 * SIDE - far) + to * far) / (2 * SIDE)).unwrap()
            };
            pixels.extend([mix(0), mix(1), mix(2), 255]);
        }
    }
    let pixels = glib::Bytes::from_owned(pixels);
    let format = gtk::gdk::MemoryFormat::R8g8b8a8;
    let side = i32::try_from(SIDE).unwrap();
    let stride = usize::try_from(SIDE * 4).unwrap();
    let texture = gtk::gdk::MemoryTexture::new(side, side, format, &pixels, stride);
    Picture::unchecked(texture.save_to_png_bytes().to_vec())
        .pic_type(PictureType::CoverFront)
        .mime_type(MimeType::Png)
        .build()
}

/// Make the collection: a folder for each artist with one for the album in it, and a tone of the
/// right length for each song.
fn collection(music: &Path) {
    // The sample has a tag of 20 bytes and a frame that tells how long it is, and then four frames
    // of sound. Without the first two, a player takes the length from the size of the file.
    const SOUND: usize = 202;
    const SAMPLES: usize = 4 * 1152;
    let tone = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tone.mp3");
    let tone = fs::read(tone).unwrap();
    for album in &ALBUMS {
        let folder = music.join(album.artist).join(album.title);
        fs::create_dir_all(&folder).unwrap();
        let total = album.songs.len().to_string();
        for (number, (title, seconds)) in (1..).zip(album.songs) {
            let path = folder.join(format!("{number:02} {title}.mp3"));
            fs::write(&path, tone[SOUND..].repeat(seconds * 44100 / SAMPLES)).unwrap();
            let mut tag = Id3v2Tag::new();
            tag.insert_picture(cover(album.colors));
            tag.save_to_path(&path, WriteOptions::new()).unwrap();
            let number = number.to_string();
            let mut values = vec![
                (Field::Title, *title),
                (Field::Artist, album.artist),
                (Field::AlbumArtist, album.artist),
                (Field::Album, album.title),
                (Field::TrackNumber, &number),
                (Field::TrackTotal, &total),
                (Field::ReleaseDate, album.year),
                (Field::Genre, album.genre),
            ];
            if path.ends_with(PLAYED) {
                values.push((Field::Rating, "4.5"));
            }
            let fields = values
                .into_iter()
                .map(|(field, value)| (field, vec![value.to_owned()]));
            tags::write(&path, &fields.collect(), &Custom::default()).unwrap();
        }
    }
}

/// Let the windows draw what has changed, and what follows a moment later, such as a cover.
fn settle() {
    let context = glib::MainContext::default();
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(700) {
        context.iteration(false);
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A part of a window, and how much of it from its top, if not all.
type Part<'a> = (&'a gtk::Widget, Option<f32>);

/// Where the pictures go, and how to take them.
struct Camera {
    folder: PathBuf,
}

impl Camera {
    /// Save a picture of a window as it is drawn now, in the pixels of its display, so that a
    /// display with a scale of 2 gives a picture that is sharp there. With `part`, the picture has
    /// only that part of the window, and of that only as much from its top as the height that
    /// comes with it.
    fn take(&self, window: &impl IsA<gtk::Window>, part: Option<Part>, name: &str) {
        settle();
        let window = window.upcast_ref::<gtk::Window>();
        #[expect(clippy::cast_precision_loss, reason = "a scale is 1, 2 or 3")]
        let scale = window.scale_factor() as f32;
        let snapshot = gtk::Snapshot::new();
        snapshot.scale(scale, scale);
        let (width, height) = (window.width(), window.height());
        gtk::WidgetPaintable::new(Some(window)).snapshot(
            &snapshot,
            f64::from(width),
            f64::from(height),
        );
        let node = snapshot.to_node().expect("the window draws something");
        let area = part.map(|(part, height)| {
            let bounds = part.compute_bounds(window).expect("a part of the window");
            let height = height.map_or(bounds.height(), |height| height.min(bounds.height()));
            let [x, y, width, height] =
                [bounds.x(), bounds.y(), bounds.width(), height].map(|side| side * scale);
            graphene::Rect::new(x.round(), y.round(), width.round(), height.round())
        });
        let renderer = window.renderer().expect("a window that is shown");
        let texture = renderer.render_texture(&node, area.as_ref());
        let file = self.folder.join(name).with_extension("png");
        texture.save_to_png(&file).unwrap();
        assert!(fs::metadata(&file).unwrap().len() > 1000, "{name} is empty");
    }
}

/// The widget that has both of these in it, and as little else as possible.
fn around(first: &impl IsA<gtk::Widget>, second: &impl IsA<gtk::Widget>) -> gtk::Widget {
    let mut widget = first.parent().unwrap();
    while !second.is_ancestor(&widget) {
        widget = widget.parent().unwrap();
    }
    widget
}

/// Have the next start open a window of this size, with the look for light or dark.
fn prepare(paths: &Paths, [width, height]: [i32; 2], dark: bool) {
    let window = format!("[Window]\nwidth={width}\nheight={height}\n");
    fs::write(&paths.panels, window).unwrap();
    let mode = if dark { "dark" } else { "light" };
    let look = format!("[Appearance]\ncolor-mode={mode}\n");
    fs::write(&paths.settings, look).unwrap();
}

/// Take the pictures of the documentation site.
pub(super) fn take_all(app: &gtk::Application) {
    // Where the pictures are kept, the collection has a path without a random part, as the tag
    // editor shows it.
    let kept = std::env::var_os("SCREENSHOTS").map(PathBuf::from);
    let temporary = tempfile::tempdir().unwrap();
    let dir = match &kept {
        Some(_) => std::env::temp_dir().join("media-organizer-pictures"),
        None => temporary.path().to_owned(),
    };
    let _ = fs::remove_dir_all(&dir);
    let camera = Camera {
        folder: kept.unwrap_or_else(|| dir.join("pictures")),
    };
    for folder in ["home", "root", "config"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    fs::create_dir_all(&camera.folder).unwrap();
    let music = dir.join("Music");
    let paths = paths(&dir);

    prepare(&paths, [1440, 900], false);
    first_start(app, &paths, &camera);
    collection(&music);
    main_window(app, &paths, Some(music), &camera, "window-light");
    prepare(&paths, [1440, 900], true);
    main_window(app, &paths, None, &camera, "window-dark");
    // The pictures of the player and the tag editor are of a smaller window, so that their text
    // stays large in the column of a page.
    prepare(&paths, [960, 500], false);
    small_window(app, &paths, &camera);
    // The collection of kept pictures is not in a folder that goes by itself.
    if !camera.folder.starts_with(&dir) {
        let _ = fs::remove_dir_all(&dir);
    }
}

/// The **Files** panel as it is before the library has a folder.
fn first_start(app: &gtk::Application, paths: &Paths, camera: &Camera) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, 0, 0);
    wait_for(|| library.welcome.is_mapped());
    let panel = around(&library.summary, &library.canvas);
    camera.take(&window, Some((&panel, None)), "first-start");
    window.close();
    wait_for(|| !window.is_visible());
}

/// A folder of the collection, by its path below the one that the library has.
fn folder(library: &Library, path: &Path) -> Target {
    Target::Folder {
        root: library.state.borrow().roots[0].id,
        path: path.into(),
    }
}

/// Play the second song of the playlist, and wait until it has played for three seconds.
fn play(library: &Library) {
    input::double_click_row(&library.player.playlist.canvas, 1);
    wait_for(|| library.player.time.text().starts_with("0:03 / "));
}

/// The window with the collection, an album in the playlist and a song of it playing. In the light
/// look, also the files that a search finds.
fn main_window(
    app: &gtk::Application,
    paths: &Paths,
    music: Option<PathBuf>,
    camera: &Camera,
    name: &str,
) {
    let first = music.is_some();
    let (window, library) = build(app, paths, music);
    window.present();
    wait_for_library(&library, songs(), 0);
    let all = format!("Music · {} files", songs());
    assert!(library.navigation.select(&folder(&library, Path::new(""))));
    wait_for(|| library.summary.text() == all);
    library
        .navigation
        .expand_below(&["My Library", "Music"], true);
    if first {
        // The playlist is kept for the next start.
        let album = &ALBUMS[0];
        let names = (1..).zip(album.songs);
        let names: Vec<_> = names
            .map(|(number, (title, _))| format!("{number:02} {title}.mp3"))
            .collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        select(&library, &names);
        wait_for(|| super::enabled(&library, "add-to-playlist"));
        activate(&library, "add-to-playlist");
        let summary = format!("Playlist · {} files · ", names.len());
        let panel = &library.player.playlist;
        wait_for(|| panel.summary.text().starts_with(&summary));
    }
    play(&library);
    input::click_row(&library.canvas, row(&library, PLAYED));
    camera.take(&window, None, name);
    if first {
        found(&library, &window, camera);
    }
    window.close();
    wait_for(|| !window.is_visible());
}

/// The **Files** panel with the songs that a search finds.
fn found(library: &Library, window: &gtk::ApplicationWindow, camera: &Camera) {
    library.search.set_text("harbor");
    let summary = format!("Music · 2 of {} files found", songs());
    wait_for(|| library.summary.text() == summary);
    // The list is empty below the two songs.
    let panel = around(&library.summary, &library.canvas);
    camera.take(window, Some((&panel, Some(200.0))), "find");
    library.search.set_text("");
    wait_for(|| !library.summary.text().contains("found"));
}

/// The player at the bottom of the window while a song of the playlist plays, and the tag editor on
/// an album, with a title that is corrected and not saved yet.
fn small_window(app: &gtk::Application, paths: &Paths, camera: &Camera) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, songs(), 0);
    play(&library);
    let bar = library.player.widget.clone().upcast::<gtk::Widget>();
    camera.take(&window, Some((&bar, None)), "player");

    let album = &ALBUMS[0];
    let files = Path::new(album.artist).join(album.title);
    assert!(library.navigation.select(&folder(&library, &files)));
    wait_for(|| library.summary.text() == format!("{} · 5 files", album.title));
    library.canvas.grab_focus();
    library.canvas.with_grid(Grid::select_all);
    wait_for(|| super::enabled(&library, "edit-tags"));
    activate(&library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 5 Files");
    wait_for(|| view.frame.status.text().is_empty());
    let title = CellId {
        record: RecordId(4),
        field: field(Column::Tag(Field::Title)),
    };
    view.canvas.with_grid(|grid| {
        assert_eq!(grid.value(title), "Paper boats");
        assert!(grid.edit(title, "Paper Boats"));
    });
    camera.take(&dialog, None, "edit-tags");
    dialog.close();
    respond("Discard Edits");
    wait_for(|| !dialog.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}
