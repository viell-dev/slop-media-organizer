//! The playlist panel between the file list and the player bar.
//!
//! It holds the songs and says which comes before and after. The player bar decides when to go
//! there.
//!
//! The songs are kept in a file that other players can open too: an extended M3U file with the
//! address of each. Lines that others ignore have the order of a shuffled playlist, and which song
//! within a file is meant. The place in the playlist is among the settings of the player.

use std::{
    cell::{Cell, RefCell},
    fmt::Write,
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, SystemTime},
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{
    folder::clock,
    grid::{Grid, RecordId, Source},
    held::patiently,
    library::{Entry, Names, Playlist, Progress, Song, Within},
    player::Part,
    reorder::To,
    tags::Custom,
    tr, tr_mark, translation,
};

use super::{
    super::{
        appearance::Panel,
        canvas::{Canvas, MAX_ROWS},
        computed::ComputedColumns,
        custom_tags::CustomTags,
        file_manager, key_file,
    },
    panels::{close_button, heading},
    rows::Rows,
};

/// How long after a change it is stored, along with others made meanwhile.
const SAVE_DELAY: Duration = Duration::from_secs(1);

/// Where the settings of the player have how far the playlist has come: the place it is at,
/// whether the song there is the current one, and how many of the shuffled ones were played.
const PLACE: (&str, [&str; 4]) = ("Playlist", ["row", "current", "played", "asked"]);

/// What the line with the shuffled order starts with. Songs are numbered from zero.
const SHUFFLED: &str = "#MEDIA-ORGANIZER-SHUFFLED:";

/// What the line before the address of a file starts with if only a song within that file is meant.
const SUBTRACK: &str = "#MEDIA-ORGANIZER-SUBTRACK:";

/// What the line with the shuffled order started with up to `0.1.0-alpha.26`.
const FORMER_SHUFFLED: &str = "#SLOP-MEDIA-ORGANIZER-SHUFFLED:";

/// The fewest rows that the user can leave room for, with the headings among them.
const LEAST_ROWS: i32 = 3;

/// How many of them there is room for at first.
const FIRST_ROWS: i32 = 11;

/// The commands of the panel, as `playlist.<name>`: label, name and keys.
const COMMANDS: [(&str, &str, &str); 5] = [
    (tr_mark!("Move Up"), "move-up", "<Alt>Up|<Alt>KP_Up"),
    (tr_mark!("Move Down"), "move-down", "<Alt>Down|<Alt>KP_Down"),
    (tr_mark!("Randomize Order"), "randomize", ""),
    (
        tr_mark!("Remove from Playlist"),
        "remove",
        "Delete|KP_Delete",
    ),
    (tr_mark!("Clear Playlist"), "clear", ""),
];

/// Where songs go in the playlist.
#[derive(Clone, Copy, Debug)]
pub(super) enum At<'a> {
    End,
    /// After the current song.
    Next,
    /// Behind this file, if it comes after the current song, or else after that one.
    Behind(&'a Path),
}

pub(super) struct PlaylistPanel {
    pub(super) widget: gtk::Box,
    pub(super) canvas: Canvas,
    pub(super) summary: gtk::Label,
    /// Why the playlist is not stored, if it is not.
    pub(super) problem: gtk::Label,
    pub(super) actions: gio::SimpleActionGroup,
    /// The file with the songs, and the settings of the player.
    file: PathBuf,
    settings: PathBuf,
    /// What was stored last, once the stored playlist has been taken up.
    stored: RefCell<Option<Stored>>,
    saving: Cell<bool>,
}

/// What tells one state of the playlist from another.
#[derive(Clone, Copy, Eq, PartialEq)]
struct Stored {
    revision: u64,
    progress: Progress,
}

impl Stored {
    fn of(playlist: &Playlist) -> Self {
        Self {
            revision: playlist.revision(),
            progress: playlist.progress(),
        }
    }
}

impl PlaylistPanel {
    /// An empty playlist. It is stored in `file`, and its place in
    /// `settings`, once [`restore`](Self::restore) was called.
    pub(super) fn new(
        custom_tags: &Rc<CustomTags>,
        computed: &Rc<ComputedColumns>,
        file: PathBuf,
        settings: PathBuf,
    ) -> Rc<Self> {
        let playlist = Playlist::new(custom_tags.current());
        let canvas = Canvas::new(Grid::with_row_selection(Box::new(playlist)));
        canvas.follow_custom_tags(custom_tags, |grid, custom| {
            grid.reshape_source(|playlist: &mut Playlist| playlist.set_custom(custom))
        });
        canvas.follow_computed::<Playlist>(computed);
        canvas.set_panel(Panel::Playlist);
        let summary = gtk::Label::new(None);
        let problem = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .margin_start(8)
            .margin_end(8)
            .margin_top(6)
            .margin_bottom(6)
            .visible(false)
            .build();
        let list = canvas.scrolled();
        let widget = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(Panel::Playlist.classes())
            .build();
        let close = close_button(tr!("Close Playlist"), &widget);
        widget.append(&heading(&summary, &[&close]));
        widget.append(&list);
        widget.append(&problem);
        widget.append(&canvas.column_status());
        let panel = Rc::new(Self {
            widget,
            canvas,
            summary,
            problem,
            actions: gio::SimpleActionGroup::new(),
            file,
            settings,
            stored: RefCell::default(),
            saving: Cell::default(),
        });
        panel.install_commands();
        panel.changed();
        let weak = Rc::downgrade(&panel);
        panel.canvas.connect_grid_changed(move || {
            if let Some(panel) = weak.upgrade() {
                panel.changed();
                panel.save_soon();
            }
        });
        let weak = Rc::downgrade(&panel);
        panel.canvas.connect_rows_dropped(move |to| {
            if let Some(panel) = weak.upgrade() {
                panel.drop_selected(to);
            }
        });
        panel.canvas.connect_map(move |canvas| {
            list.set_min_content_height(LEAST_ROWS * canvas.row_height());
        });
        panel
    }

    /// The height of the panel until the user chooses another one, if it is this wide.
    pub(super) fn first_height(&self, width: i32) -> i32 {
        let (least, ..) = self.widget.measure(gtk::Orientation::Vertical, width);
        least + (FIRST_ROWS - LEAST_ROWS) * self.canvas.row_height()
    }

    fn install_commands(self: &Rc<Self>) {
        let keys = gtk::ShortcutController::new();
        let menu = gio::Menu::new();
        for (label, name, trigger) in COMMANDS {
            let action = gio::SimpleAction::new(name, None);
            let panel = Rc::downgrade(self);
            action.connect_activate(move |action, _| {
                if let Some(panel) = panel.upgrade() {
                    panel.run(&action.name());
                }
            });
            self.actions.add_action(&action);
            let name = format!("playlist.{name}");
            let item = gio::MenuItem::new(Some(translation::find(label)), Some(&name));
            if let Some(first) = trigger.split('|').next().filter(|key| !key.is_empty()) {
                item.set_attribute_value("accel", Some(&first.to_variant()));
                keys.add_shortcut(gtk::Shortcut::new(
                    gtk::ShortcutTrigger::parse_string(trigger),
                    Some(gtk::NamedAction::new(&name)),
                ));
            }
            menu.append_item(&item);
        }
        let place = menu.n_items();
        menu.append_item(&file_manager::song_item(None));
        menu.append(Some(tr!("Select All")), Some("grid.select-all"));
        menu.append(
            Some(tr!("Delete Files from Disk")),
            Some("win.delete-from-playlist"),
        );
        self.widget
            .insert_action_group("playlist", Some(&self.actions));
        self.canvas.add_controller(keys);
        let panel = Rc::downgrade(self);
        self.canvas.set_context_menu(move |record| {
            let song = panel.upgrade().and_then(|panel| {
                // The first entry only gets the focus if it is available when the menu opens.
                panel.changed();
                let song = |grid: &Grid| Some(grid.source::<Playlist>()?.song(record?).clone());
                panel.canvas.read_grid(song)
            });
            menu.remove(place);
            menu.insert_item(place, &file_manager::song_item(song.as_ref()));
            menu.clone().upcast()
        });
    }

    /// Do what one of the [`COMMANDS`] does.
    fn run(&self, name: &str) {
        let next = self.canvas.read_grid(|playlist| match name {
            "move-up" => Playlist::with_selected_moved(playlist, To::Earlier),
            "move-down" => Playlist::with_selected_moved(playlist, To::Later),
            "randomize" => Playlist::randomized(playlist),
            "remove" => Playlist::without_selected(playlist),
            _ => Playlist::cleared(playlist),
        });
        let Some(next) = next else {
            return;
        };
        if !matches!(name, "remove" | "clear") {
            self.unsort();
        }
        self.show(next);
        self.canvas.reveal_cursor();
    }

    /// Move the selected songs to where they were dropped.
    fn drop_selected(&self, to: To) {
        let moved = |playlist: &Grid| Playlist::with_selected_moved(playlist, to);
        if let Some(next) = self.canvas.read_grid(moved) {
            self.unsort();
            self.show(next);
        }
    }

    /// End a sort, with which a new order of the songs could not be seen.
    fn unsort(&self) {
        self.canvas.with_grid(|grid| grid.set_sorting([]));
    }

    /// Show a changed playlist in the place of the current one, scrolled to the same place and
    /// sorted in the same way.
    fn show(&self, next: Grid) {
        let scrolls = [self.canvas.hadjustment(), self.canvas.vadjustment()];
        let scrolls = scrolls.map(|scroll| scroll.map(|scroll| (scroll.value(), scroll)));
        let centers = self.canvas.cancel_center();
        self.canvas.set_grid(next);
        if centers {
            // The current song has another record now.
            self.center();
        }
        for (value, scroll) in scrolls.into_iter().flatten() {
            scroll.set_value(value);
        }
    }

    /// Scroll the current song to the middle, where the songs before and after it can be seen.
    fn center(&self) {
        if let Some(current) = self.current() {
            self.canvas.center(current);
        }
    }

    /// Show what the playlist has, and enable the commands that apply.
    fn changed(&self) {
        // A new grid names itself after the file list.
        let name = tr!("Playlist");
        self.canvas.update_property(&[Property::Label(name)]);
        let (songs, selected) = self
            .canvas
            .read_grid(|grid| (grid.rows(), grid.selected_count() > 0));
        let seconds = self.read(Playlist::duration_ms) / 1000;
        self.summary.set_text(&if songs == 0 {
            tr!("The playlist is empty. Select files and press Ctrl+Enter to add them.").to_owned()
        } else {
            let songs = self.read(Rows::of_playlist).text();
            tr!(
                // Translators: {songs} is “12 files” or “2 files, 3 subtracks”, and {length} is
                // the time that all of them take, as in “1:02:45”.
                "Playlist · {songs} · {length}",
                songs,
                length = length(seconds)
            )
        });
        for (_, name, _) in COMMANDS {
            let action = self.actions.lookup_action(name);
            if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
                action.set_enabled(match name {
                    "clear" => songs > 0,
                    "randomize" => songs > 1,
                    _ => selected,
                });
            }
        }
    }

    /// Add songs where the user asked for them. The first ones bring the panel into view. Return
    /// whether there is room for them.
    pub(super) fn add(&self, songs: Vec<Song>, at: At) -> bool {
        let first = !songs.is_empty() && self.is_empty();
        let added = self.insert(songs, at);
        if added && first {
            self.widget.set_visible(true);
        }
        added
    }

    fn insert(&self, songs: Vec<Song>, at: At) -> bool {
        let before = self.canvas.read_grid(Grid::rows);
        if before as usize + songs.len() > MAX_ROWS as usize {
            return false;
        }
        let behind = match at {
            At::End => {
                self.canvas.with_grid(|grid| {
                    grid.extend_source(|playlist: &mut Playlist| playlist.add(songs))
                });
                return true;
            }
            At::Next => None,
            At::Behind(file) => Some(file),
        };
        let next = |grid: &Grid| Playlist::with_next(grid, songs, behind);
        if let Some(grid) = self.canvas.read_grid(next) {
            self.show(grid);
        }
        true
    }

    pub(super) fn is_empty(&self) -> bool {
        self.canvas.read_grid(Grid::rows) == 0
    }

    /// Take all songs out.
    pub(super) fn clear(&self) {
        self.run("clear");
    }

    /// Take up the stored playlist: `find` makes songs of its files, given when they were stored.
    /// Nothing is played.
    pub(super) fn restore(&self, find: impl FnOnce(&[PathBuf], Option<SystemTime>) -> Vec<Song>) {
        let (lines, order) = match read(&self.file) {
            Ok(stored) => stored,
            Err(error) => {
                // It stays as it is for the user to look at.
                self.widget.set_visible(true);
                let file = self.file.display();
                let problem = tr!(
                    "Changes to this playlist are not saved. Could not read {file}: {error}",
                    file,
                    error = error.text(translation::find)
                );
                return self.report(&problem, &error.text(|reason| reason));
            }
        };
        let when = fs::metadata(&self.file).and_then(|file| file.modified());
        let (files, parts): (Vec<_>, Vec<_>) = lines.into_iter().unzip();
        let songs = find(&files, when.ok()).into_iter().zip(parts);
        let mut same = true;
        let custom = self.custom();
        let songs = songs.map(|(file, within)| {
            let Some(within) = within else {
                return file;
            };
            let stored = within.position();
            let song = part_of(&file, within, &custom);
            same &= song.entry.within.as_deref().map(Within::position) == Some(stored);
            song
        });
        let songs: Vec<_> = songs.collect();
        same &= songs.iter().map(Song::path).eq(files);
        self.insert(songs, At::End);
        let (group, [place, current, played, asked]) = PLACE;
        let settings = key_file::read(&self.settings);
        let number = |key| settings.uint64(group, key).unwrap_or_default();
        let progress = Progress {
            place: u32::try_from(number(place)).unwrap_or_default(),
            current: settings.boolean(group, current).unwrap_or_default(),
            played: usize::try_from(number(played)).unwrap_or_default(),
            asked: usize::try_from(number(asked)).unwrap_or_default(),
        };
        self.change(|playlist| playlist.resume(progress, order));
        let mut stored = self.read(Stored::of);
        if !same {
            // Some have other paths or positions now.
            stored.revision = stored.revision.wrapping_sub(1);
        }
        self.stored.replace(Some(stored));
        self.save();
        self.center();
    }

    fn save_soon(self: &Rc<Self>) {
        if self.stored.borrow().is_none() || self.saving.replace(true) {
            return;
        }
        let panel = Rc::downgrade(self);
        glib::timeout_add_local_once(SAVE_DELAY, move || {
            if let Some(panel) = panel.upgrade() {
                panel.saving.set(false);
                panel.save();
            }
        });
    }

    /// Store what has changed since the last time, and the columns, as the window closes.
    pub(super) fn close(&self) {
        self.save();
        self.canvas.flush_column_settings();
    }

    /// Store what has changed since the last time.
    pub(super) fn save(&self) {
        let mut stored = self.stored.borrow_mut();
        let Some(stored) = &mut *stored else {
            return;
        };
        let now = self.read(Stored::of);
        if now.revision != stored.revision {
            if let Err(error) = self.read(|playlist| write(&self.file, playlist)) {
                // The place would be one in songs that are not stored.
                let problem = tr!("Could not save the playlist: {error}", error);
                return self.report(&problem, &error);
            }
            stored.revision = now.revision;
        }
        if now.progress != stored.progress {
            let (group, [place, current, played, asked]) = PLACE;
            let progress = now.progress;
            let written = key_file::change(&self.settings, |settings| {
                settings.set_uint64(group, place, progress.place.into());
                settings.set_boolean(group, current, progress.current);
                settings.set_uint64(group, played, progress.played as u64);
                settings.set_uint64(group, asked, progress.asked as u64);
            });
            if let Err(error) = written {
                let problem = tr!("Could not save the place in the playlist: {error}", error);
                return self.report(&problem, &error);
            }
            stored.progress = progress;
        }
        self.problem.set_visible(false);
    }

    /// Say why the playlist is not stored.
    fn report(&self, problem: &str, error: &str) {
        // The window may be closing. The log is in English.
        eprintln!("The playlist {} is not saved: {error}", self.file.display());
        self.problem.set_text(problem);
        self.problem.set_visible(true);
    }

    /// Show the new states of the files that were at these paths, if the playlist has any.
    pub(super) fn follow(&self, files: &[(PathBuf, Song)]) {
        if self.read(|playlist| files.iter().any(|(path, _)| playlist.contains(path))) {
            let custom = self.custom();
            self.change(|playlist| playlist.update(files, &custom));
        }
    }

    /// Leave out the files that are `gone`.
    pub(super) fn forget(&self, gone: impl Fn(&Path) -> bool) {
        let next = self
            .canvas
            .read_grid(|playlist| Playlist::without_files(playlist, gone));
        if let Some(next) = next {
            self.show(next);
            // Nothing would find the files again.
            self.save();
        }
    }

    /// Ask the playlist something.
    pub(super) fn read<R>(&self, read: impl FnOnce(&Playlist) -> R) -> R {
        self.canvas
            .read_grid(|grid| read(grid.source().expect("the panel has a playlist")))
    }

    /// The definitions of tags that its songs are shown with.
    pub(super) fn custom(&self) -> Custom {
        self.read(|playlist| playlist.custom().clone())
    }

    /// Call library folders by these names.
    pub(super) fn set_names(&self, names: Names) {
        self.change(|playlist| playlist.set_names(names));
    }

    /// Change what the playlist knows, but not its songs.
    fn change<R>(&self, change: impl FnOnce(&mut Playlist) -> R) -> R {
        let changed = self.canvas.update_source(change);
        changed.expect("the panel has a playlist")
    }

    /// The song the playlist is at.
    pub(super) fn current(&self) -> Option<RecordId> {
        self.read(Playlist::current)
    }

    /// Have the playlist go to one of its songs, if there is one to go to, and return that one to
    /// be played. It is selected and brought to the middle, once, so that the list then stays where
    /// the user puts it until the next song starts. A context menu for the selection before closes,
    /// and a drag of it ends.
    pub(super) fn go(&self, to: impl FnOnce(&mut Playlist) -> Option<RecordId>) -> Option<Song> {
        let record = self.change(to)?;
        self.canvas.let_go();
        self.canvas
            .with_grid(|grid| grid.select_records([record], Some(record)));
        self.center();
        Some(self.read(|playlist| playlist.song(record).clone()))
    }

    /// Forget the place in the playlist.
    pub(super) fn stop(&self) {
        self.change(Playlist::stop);
    }

    pub(super) fn set_shuffled(&self, shuffled: bool) {
        self.change(|playlist| playlist.set_shuffled(shuffled));
    }

    /// Mark the current song as one that could not be played.
    pub(super) fn fail(&self, reason: &str) {
        self.change(|playlist| playlist.fail(reason.to_owned()));
    }
}

/// The length of a playlist, with hours if it has any.
fn length(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    if hours == 0 {
        clock(seconds)
    } else {
        format!("{hours}:{minutes:02}:{:02}", seconds % 60)
    }
}

/// A song within a file, as far as anything is known of it.
fn part_of(file: &Song, within: Within, custom: &Custom) -> Song {
    let song = Song {
        folder: Rc::clone(&file.folder),
        entry: Rc::new(Entry {
            within: Some(Box::new(within)),
            ..Entry::clone(&file.entry)
        }),
    };
    song.in_file(file, custom)
}

/// A file in the stored playlist, or a song within it.
type Line = (PathBuf, Option<Within>);

/// Why the stored playlist cannot be read.
#[derive(Debug)]
enum Unreadable {
    System(io::Error),
    /// What is wrong with it, in English. It is marked for translation.
    Content(&'static str),
}

impl Unreadable {
    /// The reason in the language that `find` looks up.
    fn text(&self, find: impl Fn(&'static str) -> &'static str) -> String {
        match self {
            Self::System(error) => error.to_string(),
            Self::Content(reason) => find(reason).to_owned(),
        }
    }
}

/// The files that the playlist at `path` names, and the order in which it plays them if it is
/// shuffled. Other addresses are left out.
fn read(path: &Path) -> Result<(Vec<Line>, Option<Vec<RecordId>>), Unreadable> {
    let text = match patiently(|| fs::read_to_string(path)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        text => text.map_err(Unreadable::System)?,
    };
    if text.contains('\0') {
        // GLib cannot take it, and it is no text.
        // Translators: The {error} in “Could not read {file}: {error}”, about a playlist.
        return Err(Unreadable::Content(tr_mark!("it is damaged")));
    }
    let order = text.lines().find_map(|line| {
        line.strip_prefix(SHUFFLED)
            .or_else(|| line.strip_prefix(FORMER_SHUFFLED))
    });
    let order = order.map(|order| {
        let songs = order.split(',').map(|song| song.parse().map(RecordId));
        // Without an order that can be used, the songs are shuffled again.
        songs.collect::<Result<_, _>>().unwrap_or_default()
    });
    let mut files = Vec::new();
    let mut within = None;
    for line in text.lines() {
        if let Some(part) = line.strip_prefix(SUBTRACK) {
            within = read_part(part);
        } else if !line.starts_with('#') {
            let within = within.take();
            if let Ok((file, _)) = glib::filename_from_uri(line) {
                files.push((file, within));
            }
        }
    }
    if files.len() > MAX_ROWS as usize {
        // Translators: The {error} in “Could not read {file}: {error}”, about a playlist.
        return Err(Unreadable::Content(tr_mark!("it has too many files")));
    }
    Ok((files, order))
}

/// Which song within the file in the next line is meant: its number, and in nanoseconds where it starts
/// and ends. The latter are for a file that has other songs by now, or that cannot be read.
fn read_part(text: &str) -> Option<Within> {
    let mut numbers = text.split(',').map(|number| number.parse::<u64>().ok());
    let number = numbers.next()??.try_into().ok()?;
    let start = Duration::from_nanos(numbers.next()??);
    let end = numbers.next().flatten().map(Duration::from_nanos);
    Some(Within::unread(number, Part { start, end }))
}

fn write_part(text: &mut String, within: &Within) {
    let (number, part) = within.position();
    let _ = write!(text, "{SUBTRACK}{number},{}", part.start.as_nanos());
    if let Some(end) = part.end {
        let _ = write!(text, ",{}", end.as_nanos());
    }
    text.push('\n');
}

fn write(path: &Path, playlist: &Playlist) -> Result<(), String> {
    let mut text = "#EXTM3U\n".to_owned();
    if let Some(order) = playlist.shuffled_order() {
        text.push_str(SHUFFLED);
        for (index, song) in order.iter().enumerate() {
            let comma = if index == 0 { "" } else { "," };
            let _ = write!(text, "{comma}{}", song.0);
        }
        text.push('\n');
    }
    for record in (0..playlist.records()).map(RecordId) {
        if let Some(within) = &playlist.song(record).entry.within {
            write_part(&mut text, within);
        }
        // An address names any file, also one whose name is not Unicode or has several lines.
        let address = glib::filename_to_uri(playlist.song(record).path(), None);
        text.push_str(&address.map_err(|error| error.to_string())?);
        text.push('\n');
    }
    if let Some(folder) = path.parent() {
        // Writing says what is wrong if this fails.
        let _ = fs::create_dir_all(folder);
    }
    key_file::write(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use media_organizer::{paths, tags::Custom};

    use super::{super::live::unread_song, *};
    use crate::testing;

    #[test]
    fn long_playlists_have_hours() {
        let lengths = [0, 3599, 3600, 90_061].map(length);
        assert_eq!(lengths, ["0:00", "59:59", "1:00:00", "25:01:01"]);
    }

    #[test]
    fn stored_songs_are_read_again_whatever_their_names() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data/playlist.m3u8");
        assert_eq!(read(&file).unwrap(), (Vec::new(), None));
        let folder = if cfg!(windows) { "C:/music" } else { "/music" };
        let folder = paths::absolute(Path::new(folder)).unwrap();
        let names: [&[u8]; 4] = [b"a b.flac", b"#1\n50%.mp3", b"\xe9.ogg", "é.ogg".as_bytes()];
        let songs = names.map(|name| folder.join(testing::name(name)));
        let mut playlist = Playlist::new(Custom::default());
        playlist.add(songs.iter().map(|song| unread_song(song)));
        write(&file, &playlist).unwrap();
        let lines = songs.clone().map(|song| (song, None)).to_vec();
        assert_eq!(read(&file).unwrap(), (lines.clone(), None));
        let text = fs::read_to_string(&file).unwrap();
        let first = text.strip_prefix("#EXTM3U\nfile:///").unwrap();
        let first = first.strip_prefix("C:/").unwrap_or(first);
        assert!(first.starts_with("music/a%20b.flac\n"), "{text}");
        playlist.set_shuffled(true);
        let order = playlist.shuffled_order().unwrap().to_vec();
        write(&file, &playlist).unwrap();
        assert_eq!(read(&file).unwrap(), (lines, Some(order)));
        let former = format!("{FORMER_SHUFFLED}1,0\nfile:///a\n");
        fs::write(&file, former).unwrap();
        assert_eq!(read(&file).unwrap().1, Some(vec![RecordId(1), RecordId(0)]));
        for order in ["", "1,,0", "x"] {
            fs::write(&file, format!("{SHUFFLED}{order}\n")).unwrap();
            assert_eq!(read(&file).unwrap(), (Vec::new(), Some(Vec::new())));
        }
        fs::write(&file, "#EXTM3U\n#EXTINF:1,x\n\nhttp://host/a.mp3\nb.mp3\n").unwrap();
        assert_eq!(read(&file).unwrap(), (Vec::new(), None));
        assert!(
            read(dir.path()).is_err(),
            "what cannot be read is not an empty playlist"
        );
        // A song within a file, and what is of no use as one.
        let part = |start, end: Option<u64>| {
            let end = end.map(Duration::from_micros);
            let start = Duration::from_micros(start);
            Some(Within::unread(2, Part { start, end }))
        };
        for (line, within) in [
            ("2,12500000,30000000", part(12_500, Some(30_000))),
            ("2,12500000", part(12_500, None)),
            ("2", None),
            ("x,1,2", None),
        ] {
            fs::write(&file, format!("{SUBTRACK}{line}\nfile:///a\nfile:///a\n")).unwrap();
            let (lines, _) = read(&file).unwrap();
            let lines: Vec<_> = lines.into_iter().map(|(_, within)| within).collect();
            assert_eq!(lines, [within.clone(), None], "{line}");
            if let Some(within) = within {
                let mut text = String::new();
                write_part(&mut text, &within);
                assert_eq!(text, format!("{SUBTRACK}{line}\n"));
            }
        }
        let many = "file:///a\n".repeat(MAX_ROWS as usize);
        for (text, reason) in [
            ("file:///a\0.mp3\n".to_owned(), "it is damaged"),
            (many + "file:///b\n", "it has too many files"),
        ] {
            fs::write(&file, text).unwrap();
            assert_eq!(read(&file).unwrap_err().text(|text| text), reason);
        }
    }
}
