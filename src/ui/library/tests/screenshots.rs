//! The pictures of the app on the documentation site, taken of its windows with a made-up
//! collection, each in the light and in the dark look. `docs/screenshots.sh` runs this part alone and
//! keeps the pictures. In the other runs they go into a temporary folder, so that a change to the
//! windows that breaks them shows at once.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gtk::{gdk, glib, graphene, prelude::*};
use lofty::{
    config::WriteOptions,
    id3::v2::Id3v2Tag,
    picture::{MimeType, Picture, PictureType},
    tag::TagExt,
};
use media_organizer::{
    folder::Column,
    grid::{CellId, Grid, RecordId, Select},
    player::DiscMenu,
    tags::{self, Custom, Field},
};

use super::{
    Library, Paths, Target, activate, build, editor_dialog, field, input, libraries, paths, row,
    select, settings::Dialog, video, wait_for, wait_for_library,
};
use crate::ui::{
    appearance::ColorMode,
    canvas::manage_columns_dialog,
    opened,
    testing::{respond, widgets},
};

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

/// Its lyrics, with the time at which each line is sung.
const LYRICS: &str = "\
[00:00.50]White dust on the salt road
[00:12.00]and the tide a mile away
[00:18.50]We carried what the boat left
[00:25.00]to the far end of the bay
[00:31.50]Nobody counts the lanterns
[00:38.00]nobody keeps the time
[00:44.50]The salt road takes us over
[00:51.00]and the long way back is mine
";

/// The music video in the folder of the second album, which belongs to its first song.
const VIDEO: &str = "Signal Fires (music video).mp4";

/// The copy of a DVD with a concert, in the folder of the third artist.
const DISC: &str = "Live at the Lighthouse.iso";

/// How many songs the collection has.
/// A concert in one file, with a CUE sheet beside it that lists its songs.
const RECORDING: &str = "Harbor Sessions.mp3";

/// The songs of the concert, and the second at which each starts.
const SETS: [(&str, usize); 3] = [("Lamplight", 0), ("Salt Road", 215), ("Night Ferry", 452)];

/// How many seconds the concert lasts.
const CONCERT: usize = 600;

/// New songs that have no tags yet, in the folder where such files wait.
const NEW: [&str; 3] = [
    "01 - Hollow Pines - First Frost.mp3",
    "02 - Hollow Pines - Kindling.mp3",
    "03 - Hollow Pines - Thaw.mp3",
];

/// An artist whose songs have tags as old programs wrote them.
const OLD: &str = "Marigold";

/// The artists of the song whose artist is split in a picture.
const GUEST: &str = "Northern Quay feat. Tin Lanterns";

/// The genre of the same song, for the picture of how that is split.
const GENRES: &str = "Post-Rock/Ambient";

/// How many files the pages about putting a collection in order add.
const ADDED: usize = 1 + NEW.len() + 2;

fn songs() -> usize {
    ALBUMS.iter().map(|album| album.songs.len()).sum()
}

/// How many files it has with the video and the disc.
fn files() -> usize {
    songs() + 2
}

/// A file that the tests have for all to use.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(name)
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
/// right length for each song. One album has a music video beside its songs, and one artist the
/// copy of a DVD.
fn collection(music: &Path) {
    for album in &ALBUMS {
        let folder = music.join(album.artist).join(album.title);
        fs::create_dir_all(&folder).unwrap();
        let total = album.songs.len().to_string();
        for (number, (title, seconds)) in (1..).zip(album.songs) {
            let path = folder.join(format!("{number:02} {title}.mp3"));
            fs::write(&path, tone(*seconds)).unwrap();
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
                values.extend([(Field::Rating, "4.5"), (Field::Lyrics, LYRICS)]);
            }
            write(&path, values);
        }
    }
    let album = &ALBUMS[1];
    let video = music.join(album.artist).join(album.title).join(VIDEO);
    fs::copy(fixture("playback/music-video.mp4"), &video).unwrap();
    let values = vec![
        (Field::Title, album.songs[0].0),
        (Field::Artist, album.artist),
        (Field::AlbumArtist, album.artist),
        (Field::Album, album.title),
        (Field::ReleaseDate, album.year),
        (Field::Genre, album.genre),
    ];
    write(&video, values);
    let disc = music.join(ALBUMS[2].artist).join(DISC);
    fs::copy(fixture("discs/menu.iso"), disc).unwrap();
}

/// The sound of a song that lasts this many seconds, without any tags.
fn tone(seconds: usize) -> Vec<u8> {
    // The sample has a tag of 20 bytes and a frame that tells how long it is, and then four frames
    // of sound. Without the first two, a player takes the length from the size of the file.
    const SOUND: usize = 202;
    const SAMPLES: usize = 4 * 1152;
    let tone = fs::read(fixture("fixtures/tone.mp3")).unwrap();
    tone[SOUND..].repeat(seconds * 44100 / SAMPLES)
}

/// Add what the later pages show: a concert with a CUE sheet, new songs without tags, and two songs
/// with a tag of ID3v2.3 and an older one at their end that names the artist in capitals.
fn more_files(music: &Path) {
    let album = &ALBUMS[0];
    let concert = music.join(album.artist).join(RECORDING);
    fs::write(&concert, tone(CONCERT)).unwrap();
    let title = Path::new(RECORDING).file_stem().unwrap().to_str().unwrap();
    let values = vec![
        (Field::Title, title),
        (Field::Artist, album.artist),
        (Field::Album, title),
        (Field::ReleaseDate, "2022"),
        (Field::Genre, album.genre),
    ];
    write(&concert, values);
    let head = format!(
        "PERFORMER \"{}\"\nTITLE \"{title}\"\nFILE \"{RECORDING}\" MP3\n",
        album.artist
    );
    let tracks = (1..).zip(SETS).map(|(number, (song, start))| {
        let (minutes, seconds) = (start / 60, start % 60);
        format!(
            "  TRACK {number:02} AUDIO\n    TITLE \"{song}\"\n    INDEX 01 {minutes:02}:{seconds:02}:00\n"
        )
    });
    let sheet: String = std::iter::once(head).chain(tracks).collect();
    fs::write(concert.with_extension("cue"), sheet).unwrap();

    let new = music.join("incoming");
    fs::create_dir_all(&new).unwrap();
    for name in NEW {
        fs::write(new.join(name), tone(200)).unwrap();
    }

    let old = music.join(OLD).join("Tin Roof");
    fs::create_dir_all(&old).unwrap();
    for (number, song) in (1..).zip(["Kettle Song", "Dry Season"]) {
        let frame = |name: &str, value: &str| {
            let size = u32::try_from(value.len() + 1).unwrap().to_be_bytes();
            [name.as_bytes(), &size[..], &[0; 3], value.as_bytes()].concat()
        };
        let track = number.to_string();
        let frames = [
            frame("TIT2", song),
            frame("TPE1", OLD),
            frame("TALB", "Tin Roof"),
            frame("TYER", "2004"),
            frame("TRCK", &track),
        ];
        let frames = frames.concat();
        let size = [21, 14, 7, 0].map(|shift| u8::try_from((frames.len() >> shift) & 127).unwrap());
        let padded = |value: &str| {
            let mut bytes = value.as_bytes().to_vec();
            bytes.resize(30, 0);
            bytes
        };
        // The comment ends with a zero and the number of the track.
        let mut comment = vec![0; 30];
        comment[29] = number;
        let old_tag = [
            b"TAG".to_vec(),
            padded(song),
            padded(&OLD.to_uppercase()),
            padded("Tin Roof"),
            b"2004".to_vec(),
            comment,
            vec![255],
        ];
        let file = [b"ID3\x03\0\0".to_vec(), size.to_vec(), frames, tone(180)];
        let path = old.join(format!("{number:02} {song}.mp3"));
        fs::write(path, [file.concat(), old_tag.concat()].concat()).unwrap();
    }
}

/// Save these tags in a file.
fn write(path: &Path, values: Vec<(Field, &str)>) {
    let fields = values
        .into_iter()
        .map(|(field, value)| (field, vec![value.to_owned()]));
    tags::write(path, &fields.collect(), &Custom::default()).unwrap();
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
    /// Save two pictures of a window, in the light look and in the dark one, which has `-dark` at the
    /// end of its name. They are in the pixels of the display, so that one with a scale of 2 gives
    /// pictures that are sharp there. With `part`, they have only that part of the window, and of that
    /// only as much from its top as the height that comes with it.
    fn take(
        &self,
        library: &Library,
        window: &impl IsA<gtk::Window>,
        part: Option<Part>,
        name: &str,
    ) {
        self.take_with(library, window, part, None, name);
    }

    /// The same with a menu that is open in the window, which is drawn apart from it.
    fn take_with(
        &self,
        library: &Library,
        window: &impl IsA<gtk::Window>,
        part: Option<Part>,
        menu: Option<&gtk::Popover>,
        name: &str,
    ) {
        let mut look = library.settings.borrow().appearance;
        for (mode, end) in [(ColorMode::Light, ""), (ColorMode::Dark, "-dark")] {
            look.mode = mode;
            library.style.show(look);
            self.save(window.upcast_ref(), part, menu, &format!("{name}{end}"));
        }
        look.mode = ColorMode::Light;
        library.style.show(look);
    }

    fn save(
        &self,
        window: &gtk::Window,
        part: Option<Part>,
        menu: Option<&gtk::Popover>,
        name: &str,
    ) {
        settle();
        #[expect(clippy::cast_precision_loss, reason = "a scale is 1, 2 or 3")]
        let scale = window.scale_factor() as f32;
        let snapshot = gtk::Snapshot::new();
        snapshot.scale(scale, scale);
        let draw = |widget: &gtk::Widget| {
            // While a widget waits to be laid out or drawn anew, as after a text in it has changed,
            // there is nothing to see of it.
            let (width, height) = (widget.width(), widget.height());
            let picture = || {
                let picture = gtk::Snapshot::new();
                let paintable = gtk::WidgetPaintable::new(Some(widget));
                paintable.snapshot(&picture, f64::from(width), f64::from(height));
                picture.to_node()
            };
            wait_for(|| picture().is_some());
            snapshot.append_node(picture().expect("the window is drawn"));
        };
        draw(window.upcast_ref());
        if let Some(menu) = menu {
            let (x, y) = place(window, menu);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(x, y));
            draw(menu.upcast_ref());
            snapshot.restore();
        }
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

/// Where an open menu is in its window. The display has it at a place in the surface of the
/// window, and both draw from a corner that can have a shadow before it.
fn place(window: &gtk::Window, menu: &gtk::Popover) -> (f32, f32) {
    let surface = menu.surface().and_downcast::<gdk::Popup>();
    let surface = surface.expect("a menu that is open");
    let (own, around) = (menu.surface_transform(), window.surface_transform());
    let x = f64::from(surface.position_x()) + own.0 - around.0;
    let y = f64::from(surface.position_y()) + own.1 - around.1;
    #[expect(clippy::cast_possible_truncation, reason = "a place in a window")]
    let [x, y] = [x, y].map(|at| at as f32);
    (x, y)
}

/// The widget that has both of these in it, and as little else as possible.
fn around(first: &impl IsA<gtk::Widget>, second: &impl IsA<gtk::Widget>) -> gtk::Widget {
    let mut widget = first.parent().unwrap();
    while !second.is_ancestor(&widget) {
        widget = widget.parent().unwrap();
    }
    widget
}

/// Have the next start open a window of this size in the light look. `panels` has lines for the
/// panels that are not as they come, such as `playlist=false`.
fn prepare(paths: &Paths, [width, height]: [i32; 2], panels: &str) {
    let window = format!("[Window]\nwidth={width}\nheight={height}\n[Panels]\n{panels}");
    fs::write(&paths.panels, window).unwrap();
    fs::write(&paths.settings, "[Appearance]\ncolor-mode=light\n").unwrap();
}

/// Take the pictures of the documentation site.
pub(super) fn take_all(app: &gtk::Application) {
    // Where the pictures are kept, the collection has a path without a random part, as the tag
    // editor shows it. `SCREENSHOTS_MUSIC` names an empty folder for it, which can have a path
    // such as a reader has.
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
    let music = match std::env::var_os("SCREENSHOTS_MUSIC") {
        Some(folder) => {
            let folder = PathBuf::from(folder);
            let mut files = fs::read_dir(&folder).expect("a folder for the collection");
            assert!(
                files.next().is_none(),
                "the folder for the collection has files"
            );
            folder
        }
        None => dir.join("Music"),
    };
    let paths = paths(&dir);

    prepare(&paths, [1440, 900], "");
    first_start(app, &paths, &camera);
    collection(&music);
    main_window(app, &paths, &music, &camera);
    // The other pictures are of smaller windows, so that their text stays large in the column of a
    // page.
    prepare(&paths, [960, 500], "");
    small_window(app, &paths, &camera);
    let files_only = "now-playing=false\nplaylist=false\n";
    prepare(&paths, [1000, 560], files_only);
    browsing(app, &paths, &camera);
    // The album starts with an empty playlist.
    fs::remove_file(&paths.playlist).unwrap();
    let sides = "navigation-size=250\nnow-playing-size=310\n";
    prepare(&paths, [1240, 760], sides);
    watching(app, &paths, &camera, false);
    prepare(&paths, [1100, 640], sides);
    watching(app, &paths, &camera, true);
    // The pictures of the pages about putting a collection in order need more files. They come
    // last, so that the pictures before them stay as they are.
    more_files(&music);
    prepare(&paths, [1100, 620], files_only);
    ordering(app, &paths, &camera);
    prepare(&paths, [1100, 780], files_only);
    wizard(app, &paths, &camera);
    prepare(&paths, [1100, 780], files_only);
    control(app, &paths, &music, &camera);
    prepare(&paths, [1100, 780], "navigation-size=400\n");
    several_libraries(app, &paths, &camera);
    // The collection of kept pictures is not in a folder that goes by itself.
    if !camera.folder.starts_with(&dir) {
        let artists = ALBUMS.iter().map(|album| album.artist);
        for folder in artists.chain(["incoming", OLD]) {
            let _ = fs::remove_dir_all(music.join(folder));
        }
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
    camera.take(&library, &window, Some((&panel, None)), "first-start");
    window.close();
    wait_for(|| !window.is_visible());
}

/// The first library, once there is another one, and the commands for it.
fn several_libraries(app: &gtk::Application, paths: &Paths, camera: &Camera) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, files() + ADDED, 0);
    libraries::command(&library, 0, "My Library", "New Library");
    widgets::<gtk::Entry>(&opened("New Library"))[0].set_text("Classical");
    respond("Create");
    let nav = &library.navigation;
    wait_for(|| nav.name() == "Classical");
    nav.expand(0, "My Library", false);
    nav.widget.vadjustment().set_value(0.0);
    settle();
    let part = Some((nav.widget.upcast_ref(), Some(246.0)));
    let menu = nav.right_click(0, "My Library").unwrap();
    // Open the menu to the right of the library names.
    let (_, mut at) = menu.pointing_to();
    at.set_x(200);
    at.set_y(at.y() + 16);
    menu.set_pointing_to(Some(&at));
    camera.take_with(
        &library,
        &window,
        part,
        Some(menu.upcast_ref()),
        "libraries",
    );
    menu.popdown();
    close(window.upcast_ref());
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

/// The window with the collection, an album in the playlist and a song of it playing, and the files
/// that a search finds.
fn main_window(app: &gtk::Application, paths: &Paths, music: &Path, camera: &Camera) {
    let (window, library) = build(app, paths, Some(music.to_owned()));
    window.present();
    wait_for_library(&library, files(), 0);
    let all = format!("Music · {} files", files());
    assert!(library.navigation.select(&folder(&library, Path::new(""))));
    wait_for(|| library.summary.text() == all);
    library
        .navigation
        .expand_below(&["My Library", "Music"], true);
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
    play(&library);
    input::click_row(&library.canvas, row(&library, PLAYED));
    camera.take(&library, &window, None, "window");
    let labels = widgets::<gtk::Label>(&library.player.now_playing.widget);
    let heading = labels.into_iter().find(|label| label.text() == "Lyrics");
    let words = heading.unwrap().parent().unwrap();
    camera.take(&library, &window, Some((&words, None)), "lyrics");
    found(&library, &window, camera);
    equalizer(&library, camera);
    disc(&library, &window, camera);
    window.close();
    wait_for(|| !window.is_visible());
}

/// The window of the equalizer, turned on and with one of its presets.
fn equalizer(library: &Library, camera: &Camera) {
    library.player.equalizer.emit_clicked();
    let window = opened("Equalizer");
    widgets::<gtk::CheckButton>(&window).remove(0).activate();
    let presets = widgets::<gtk::MenuButton>(&window).remove(0);
    let rock = 5_i32.to_variant();
    presets
        .activate_action("preset.choose", Some(&rock))
        .unwrap();
    assert_eq!(
        widgets::<gtk::Label>(&presets).remove(0).text().as_str(),
        "Rock"
    );
    camera.take(library, &window, None, "equalizer");
    // The pictures that follow are of songs as they are.
    widgets::<gtk::CheckButton>(&window).remove(0).activate();
    window.close();
    wait_for(|| !window.is_visible());
}

/// The **Video** panel with the menu of a disc in its picture, and the menu of the panel open.
/// An older mpv plays the disc and does not open its menu, and the picture needs OpenGL.
fn disc(library: &Library, window: &gtk::ApplicationWindow, camera: &Camera) {
    let player = &library.player;
    let panel = &player.video.panel;
    input::double_click_row(&library.canvas, row(library, DISC));
    wait_for(|| panel.is_mapped() && player.seek.is_sensitive());
    let button = widgets::<gtk::MenuButton>(panel).remove(0);
    let menu = button.popover().unwrap();
    let on_disc = widgets::<gtk::Widget>(&menu).into_iter().any(|item| {
        item.type_().name() == "GtkModelButton" && item.property::<String>("text") == "Disc Menu"
    });
    if on_disc && player.video.area.is_visible() {
        player
            .video
            .area
            .activate_action("video.disc", None)
            .unwrap();
        wait_for(|| player.played.borrow().as_ref().unwrap().menu() == DiscMenu::Shown);
        // The menu has two buttons on a third color.
        wait_for(|| video::colors(library, &player.video.area).is_some_and(|count| count >= 3));
        button.popup();
        wait_for(|| menu.is_mapped());
        let part = Some((panel.upcast_ref(), None));
        camera.take_with(library, window, part, Some(&menu), "video-menu");
        menu.popdown();
    }
    activate(library, "stop");
    wait_for(|| !panel.is_visible());
}

/// The **Files** panel with the songs that a search finds.
fn found(library: &Library, window: &gtk::ApplicationWindow, camera: &Camera) {
    library.search.set_text("harbor");
    let summary = format!("Music · 2 of {} files found", files());
    wait_for(|| library.summary.text() == summary);
    // The list is empty below the two songs.
    let panel = around(&library.summary, &library.canvas);
    camera.take(library, window, Some((&panel, Some(200.0))), "find");
    library.search.set_text("");
    wait_for(|| !library.summary.text().contains("found"));
}

/// The player at the bottom of the window while a song of the playlist plays, and the tag editor on
/// an album, with a title that is corrected and not saved yet.
fn small_window(app: &gtk::Application, paths: &Paths, camera: &Camera) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, files(), 0);
    play(&library);
    let bar = library.player.widget.clone().upcast::<gtk::Widget>();
    camera.take(&library, &window, Some((&bar, None)), "player");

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
    camera.take(&library, &dialog, None, "edit-tags");
    dialog.close();
    respond("Discard Edits");
    wait_for(|| !dialog.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}

/// An album that is found by its genre and its artist, and the window that chooses the columns of
/// the files.
fn browsing(app: &gtk::Application, paths: &Paths, camera: &Camera) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, files(), 0);
    let album = &ALBUMS[1];
    let rows = ["Genre", album.genre, album.artist, album.title];
    let navigation = &library.navigation;
    for depth in 1..rows.len() {
        navigation.expand_below(&rows[..depth], true);
        wait_for(|| {
            navigation
                .below(&rows[..depth])
                .contains(&rows[depth].to_owned())
        });
    }
    navigation.choose_below(&rows);
    let summary = format!("{} · {} files", album.title, album.songs.len() + 1);
    wait_for(|| library.summary.text() == summary);
    camera.take(&library, &window, None, "browse");

    let columns = manage_columns_dialog(&library.canvas);
    camera.take(&library, &columns, None, "columns");
    columns.close();
    wait_for(|| !columns.is_visible());
    window.close();
    wait_for(|| !window.is_visible());
}

/// The album that has a music video, played from its folder: its songs and the video are in the
/// playlist, and the video plays. In theater mode, its picture has the window above the player.
fn watching(app: &gtk::Application, paths: &Paths, camera: &Camera, theater: bool) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, files(), 0);
    let album = &ALBUMS[1];
    let player = &library.player;
    let count = album.songs.len() + 1;
    if !theater {
        let rows = ["My Library", "Music", album.artist, album.title];
        for depth in 1..rows.len() {
            library.navigation.expand_below(&rows[..depth], true);
        }
        library.navigation.choose_below(&rows);
        let summary = format!("{} · {count} files", album.title);
        wait_for(|| library.summary.text() == summary);
        libraries::command(&library, 3, album.title, "Play");
        let summary = format!("Playlist · {count} files · ");
        wait_for(|| player.playlist.summary.text().starts_with(&summary));
    }
    input::double_click_row(&player.playlist.canvas, u32::try_from(count).unwrap() - 1);
    wait_for(|| player.video.panel.is_mapped() && player.time.text().starts_with("0:03 / "));
    let area = &player.video.area;
    let drawn = || !area.get_visible() || video::colors(&library, area).is_some_and(|all| all >= 4);
    if theater {
        player.video.change_theater();
        wait_for(|| player.video.theater.is_mapped());
    }
    wait_for(drawn);
    camera.take(
        &library,
        &window,
        None,
        if theater { "theater" } else { "album" },
    );
    window.close();
    wait_for(|| !window.is_visible());
}

/// Choose a folder of the collection and select all its files.
fn all_of(library: &Library, path: &str, summary: &str) {
    assert!(library.navigation.select(&folder(library, Path::new(path))));
    wait_for(|| library.summary.text() == summary);
    library.canvas.grab_focus();
    library.canvas.with_grid(Grid::select_all);
    // This needs a selection. By then, the window has its size, which others take a part of.
    wait_for(|| super::enabled(library, "convert-files"));
}

/// Whether a window has a label with this text.
fn says(window: &gtk::Window, text: &str) -> bool {
    let labels = widgets::<gtk::Label>(window).into_iter();
    labels.map(|label| label.text()).any(|label| label == text)
}

fn close(window: &gtk::Window) {
    window.close();
    wait_for(|| !window.is_visible());
}

/// The pictures of the pages about putting a collection in order: a recording with its subtracks
/// and the window that marks them, the new names of an album, the tags that the names of new
/// files give, and what a save changes in files that nobody has edited.
fn ordering(app: &gtk::Application, paths: &Paths, camera: &Camera) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, files() + ADDED, 0);
    let album = &ALBUMS[0];
    let artist = format!("{} · 6 files, 3 subtracks", album.artist);
    all_of(&library, album.artist, &artist);
    select(&library, &[RECORDING]);
    library
        .canvas
        .activate_action("grid.expand-all", None)
        .unwrap();
    let panel = around(&library.summary, &library.canvas);
    camera.take(&library, &window, Some((&panel, Some(330.0))), "subtracks");
    wait_for(|| super::enabled(&library, "edit-subtracks"));
    let editor = library.open_subtracks().unwrap();
    wait_for(|| editor.strip.songs().len() == SETS.len() && editor.strip.width() > 0);
    let marks = editor.window.upgrade().unwrap();
    camera.take(&library, &marks, None, "edit-subtracks");
    close(&marks);

    let album = &ALBUMS[2];
    let songs = Path::new(album.artist).join(album.title);
    let summary = format!("{} · {} files", album.title, album.songs.len());
    all_of(&library, songs.to_str().unwrap(), &summary);
    wait_for(|| super::enabled(&library, "rename-files"));
    activate(&library, "rename-files");
    let rename = opened("Rename Files");
    // The second template sorts the files into folders.
    widgets::<gtk::DropDown>(&rename).remove(0).set_selected(1);
    let first = format!("01. {} - {}.mp3", album.artist, album.songs[0].0);
    wait_for(|| says(&rename, &first));
    camera.take(&library, &rename, None, "rename-files");
    close(&rename);

    all_of(&library, "incoming", "incoming · 3 files");
    wait_for(|| super::enabled(&library, "edit-tags"));
    activate(&library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 3 Files");
    wait_for(|| view.frame.status.text().is_empty());
    view.canvas.activate_action("grid.from-name", None).unwrap();
    let names = opened("Tags from File Name");
    let pattern = widgets::<gtk::Entry>(&names).remove(0);
    pattern.set_text("%track% - %artist% - %title%");
    wait_for(|| says(&names, "9 cells would change"));
    camera.take(&library, &names, None, "file-names");
    close(&names);
    close(&dialog);

    all_of(&library, OLD, &format!("{OLD} · 2 files"));
    wait_for(|| super::enabled(&library, "edit-tags"));
    activate(&library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 2 Files");
    wait_for(|| view.frame.status.text().is_empty() && view.frame.info.count() == 2);
    view.frame.info.widget.emit_clicked();
    let info = opened("Save Information");
    camera.take(&library, &info, None, "save-information");
    close(&info);
    close(&dialog);
    close(window.upcast_ref());
}

/// The wizard on an album, with a lock closed that gives all its songs the same genre.
fn wizard(app: &gtk::Application, paths: &Paths, camera: &Camera) {
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, files() + ADDED, 0);
    let album = &ALBUMS[2];
    let songs = Path::new(album.artist).join(album.title);
    let summary = format!("{} · {} files", album.title, album.songs.len());
    all_of(&library, songs.to_str().unwrap(), &summary);
    wait_for(|| super::enabled(&library, "edit-in-wizard"));
    activate(&library, "edit-in-wizard");
    let form = opened("Edit Tags (wizard)");
    let lock = || {
        let labels = widgets::<gtk::Label>(&form).into_iter();
        let mut tags = labels.filter(|label| label.is_mapped() && label.text() == "Genre");
        tags.find_map(|label| label.prev_sibling().and_downcast::<gtk::ToggleButton>())
    };
    // The form shows the sound of a file once it has read the files.
    let read = || {
        let labels = widgets::<gtk::Label>(&form).into_iter();
        labels
            .map(|label| label.text())
            .any(|text| text.contains("Hz"))
    };
    wait_for(|| read() && lock().is_some());
    lock().unwrap().emit_clicked();
    wait_for(|| lock().unwrap().is_active() && says(&form, "Genre now goes to all files"));
    camera.take(&library, &form, None, "wizard");
    close(&form);
    close(window.upcast_ref());
}

/// The pictures for the pages about control over the files: the choices for each kind of metadata,
/// the fields of a tag, and how the artists and genres of a song are split.
fn control(app: &gtk::Application, paths: &Paths, music: &Path, camera: &Camera) {
    let album = &ALBUMS[2];
    let songs = Path::new(album.artist).join(album.title);
    // One song gets a second artist and genre. No other picture has them, as this comes last.
    let title = album.songs[1].0;
    let guest = music.join(&songs).join(format!("02 {title}.mp3"));
    write(&guest, vec![(Field::Artist, GUEST), (Field::Genre, GENRES)]);
    let (window, library) = build(app, paths, None);
    window.present();
    wait_for_library(&library, files() + ADDED, 0);
    let summary = format!("{} · {} files", album.title, album.songs.len());
    all_of(&library, songs.to_str().unwrap(), &summary);

    let settings = Dialog::open(&library);
    settings.choose_advanced("Metadata in Files");
    let pages = widgets::<gtk::Stack>(&settings.window).remove(0);
    let page = pages.visible_child().unwrap();
    let whole = Some((&page, Some(340.0)));
    camera.take(&library, &settings.window, whole, "metadata-in-files");

    // The first tag of the list is the title.
    settings.choose_advanced("Tag Mapping");
    let list = settings.page::<gtk::ListBox>().remove(0);
    list.select_row(list.row_at_index(0).as_ref());
    settings.button("_Edit Tag").emit_clicked();
    let fields = opened("Edit Tag");
    // Narrower than it opens, so that the text of the picture is large enough to read on a page.
    fields.set_default_size(800, 600);
    wait_for(|| says(&fields, album.songs[0].0));
    camera.take(&library, &fields, None, "edit-tag");
    close(&fields);
    close(&settings.window);

    wait_for(|| super::enabled(&library, "edit-tags"));
    activate(&library, "edit-tags");
    let (dialog, view) = editor_dialog("Edit Tags of 4 Files");
    wait_for(|| view.frame.status.text().is_empty());
    for (tag, window, picture) in [
        (Field::Artist, "Split Artist", "split-artist"),
        (Field::Genre, "Split Genre", "split-genre"),
    ] {
        view.canvas.with_grid(|grid| {
            let cell = CellId {
                record: RecordId(1),
                field: field(Column::Tag(tag)),
            };
            let position = grid.position(cell).unwrap();
            grid.select(position, Select::Replace);
        });
        view.canvas.activate_action("grid.split", None).unwrap();
        let split = opened(&format!("{window} of “{title}”"));
        camera.take(&library, &split, None, picture);
        close(&split);
    }
    close(&dialog);
    close(window.upcast_ref());
}
