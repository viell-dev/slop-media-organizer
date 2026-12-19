//! The playlist panel between the file list and the player bar.
//!
//! It holds the songs and says which comes before and after. The player bar decides when to go
//! there.
//!
//! The songs are kept in a file that other players can open too: an extended M3U file with the
//! address of each. The place in the playlist is among the settings of the player.

use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use slop_media_organizer::{
    folder::clock,
    grid::{FieldId, Grid, RecordId},
    library::{Playlist, Song},
};

use super::{
    super::{
        canvas::{Canvas, MAX_ROWS},
        custom_tags::CustomTags,
        editor::count,
    },
    player::{change_settings, settings},
};

/// How long after a change it is stored, along with others made meanwhile.
const SAVE_DELAY: Duration = Duration::from_secs(1);

/// Where the settings of the player have the row the playlist is at, and whether the song there
/// is the current one rather than the next.
const PLACE: (&str, &str, &str) = ("Playlist", "row", "current");

/// Room for the headings and four songs.
const HEIGHT: i32 = 170;

/// The commands of the panel, as `playlist.<name>`: label, name and keys.
const COMMANDS: [(&str, &str, &str); 4] = [
    ("Move Up", "move-up", "<Alt>Up|<Alt>KP_Up"),
    ("Move Down", "move-down", "<Alt>Down|<Alt>KP_Down"),
    ("Remove from Playlist", "remove", "Delete|KP_Delete"),
    ("Clear Playlist", "clear", ""),
];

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
#[derive(Clone, Eq, PartialEq)]
struct Stored {
    /// The revision of the songs, how they are sorted, and whether some are out of that order.
    songs: (u64, Vec<(FieldId, bool)>, bool),
    place: Option<(u32, bool)>,
}

impl Stored {
    fn of(grid: &Grid) -> Self {
        let revision = grid.source().map_or(0, Playlist::revision);
        Self {
            songs: (revision, grid.sorting(), grid.is_stale()),
            place: Playlist::place(grid),
        }
    }
}

impl PlaylistPanel {
    /// An empty playlist, hidden until it has songs. It is stored in `file`, and its place in
    /// `settings`, once [`restore`](Self::restore) was called.
    pub(super) fn new(custom_tags: &Rc<CustomTags>, file: PathBuf, settings: PathBuf) -> Rc<Self> {
        let playlist = Playlist::new(custom_tags.current());
        let canvas = Canvas::new(Grid::with_row_selection(Box::new(playlist)));
        canvas.follow_custom_tags(custom_tags, |grid, custom| {
            grid.reshape_source(|playlist: &mut Playlist| {
                let mapping = playlist.set_custom(custom);
                (mapping.clone(), mapping)
            })
        });
        let summary = gtk::Label::builder()
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .margin_start(8)
            .margin_end(8)
            .margin_top(6)
            .margin_bottom(6)
            .css_classes(["heading"])
            .build();
        let problem = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .margin_start(8)
            .margin_end(8)
            .margin_top(6)
            .margin_bottom(6)
            .visible(false)
            .build();
        let list = gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .min_content_height(HEIGHT)
            .child(&canvas)
            .build();
        let widget = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .visible(false)
            .build();
        widget.append(&summary);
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
        panel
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
            let item = gio::MenuItem::new(Some(label), Some(&name));
            if let Some(first) = trigger.split('|').next().filter(|key| !key.is_empty()) {
                item.set_attribute_value("accel", Some(&first.to_variant()));
                keys.add_shortcut(gtk::Shortcut::new(
                    gtk::ShortcutTrigger::parse_string(trigger),
                    Some(gtk::NamedAction::new(&name)),
                ));
            }
            menu.append_item(&item);
        }
        menu.append(Some("Select All"), Some("grid.select-all"));
        menu.append(Some("Manage Columns…"), Some("grid.manage-columns"));
        self.widget
            .insert_action_group("playlist", Some(&self.actions));
        self.canvas.add_controller(keys);
        self.canvas.set_row_menu(move || menu.clone().upcast());
    }

    /// Do what one of the [`COMMANDS`] does.
    fn run(&self, name: &str) {
        let next = self.canvas.read_grid(|playlist| match name {
            "move-up" => Playlist::with_selected_moved(playlist, true),
            "move-down" => Playlist::with_selected_moved(playlist, false),
            "remove" => Playlist::without_selected(playlist),
            _ => Playlist::cleared(playlist),
        });
        if let Some(next) = next {
            self.show(next);
        }
    }

    /// Show a changed playlist in the place of the current one, scrolled to the same row.
    fn show(&self, next: Grid) {
        let scroll = self
            .canvas
            .vadjustment()
            .map(|scroll| (scroll.value(), scroll));
        // The songs have their order now, which sorting them again would undo.
        self.canvas.with_grid(|grid| grid.set_sorting([]));
        self.canvas.set_grid(next);
        if let Some((value, scroll)) = scroll {
            scroll.set_value(value);
        }
        self.canvas.reveal_cursor();
    }

    /// Show what the playlist has, and enable the commands that apply.
    fn changed(&self) {
        // A new grid names itself after the file list.
        self.canvas.update_property(&[Property::Label("Playlist")]);
        let (songs, selected, seconds) = self.canvas.read_grid(|grid| {
            let playlist = grid.source::<Playlist>();
            let length = playlist.map_or(0, Playlist::duration_ms);
            (grid.rows(), grid.selected_count() > 0, length / 1000)
        });
        self.summary.set_text(&if songs == 0 {
            "The playlist is empty. Select files and press Ctrl+Enter to add them.".to_owned()
        } else {
            let songs = count(songs, "song", "songs");
            format!("Playlist · {songs} · {}", length(seconds))
        });
        for (_, name, _) in COMMANDS {
            let action = self.actions.lookup_action(name);
            if let Some(action) = action.and_downcast::<gio::SimpleAction>() {
                action.set_enabled(if name == "clear" { songs > 0 } else { selected });
            }
        }
    }

    /// Add songs at the end. The first ones bring the panel into view. Return whether there is
    /// room for them.
    pub(super) fn add(&self, songs: Vec<Song>) -> bool {
        let before = self.canvas.read_grid(Grid::rows);
        if before as usize + songs.len() > MAX_ROWS as usize {
            return false;
        }
        if before == 0 && !songs.is_empty() {
            self.widget.set_visible(true);
        }
        self.canvas
            .with_grid(|grid| grid.extend_source(|playlist: &mut Playlist| playlist.add(songs)));
        true
    }

    /// Take up the stored playlist: `find` makes songs of its files. Nothing is played.
    pub(super) fn restore(&self, find: impl FnOnce(Vec<PathBuf>) -> Vec<Song>) {
        let files = match read(&self.file) {
            Ok(files) => files,
            Err(error) => {
                // It stays as it is for the user to look at.
                self.widget.set_visible(true);
                let file = self.file.display();
                return self.report(&format!(
                    "Changes to this playlist are not saved. Could not read {file}: {error}"
                ));
            }
        };
        self.add(find(files));
        let (group, row, current) = PLACE;
        let settings = settings(&self.settings);
        if let (Ok(row), Ok(current)) = (
            settings.uint64(group, row),
            settings.boolean(group, current),
        ) && let Ok(row) = u32::try_from(row)
        {
            self.canvas
                .update_source(|playlist: &mut Playlist| playlist.resume(row, current));
        }
        self.stored.replace(Some(self.canvas.read_grid(Stored::of)));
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
    fn save(&self) {
        let mut stored = self.stored.borrow_mut();
        let Some(stored) = &mut *stored else {
            return;
        };
        let now = self.canvas.read_grid(Stored::of);
        if now.songs != stored.songs {
            let written = self.canvas.read_grid(|grid| {
                let rows = (0..grid.rows()).filter_map(|row| grid.record_at(row));
                let playlist = grid.source::<Playlist>();
                let songs = playlist.map(|playlist| rows.map(|song| playlist.song(song).path()));
                write(&self.file, songs.into_iter().flatten())
            });
            if let Err(error) = written {
                // The place would be one in songs that are not stored.
                return self.report(&format!("Could not save the playlist: {error}"));
            }
            stored.songs = now.songs;
        }
        if now.place != stored.place
            && let Some((at, is_current)) = now.place
        {
            let (group, row, current) = PLACE;
            let written = change_settings(&self.settings, |settings| {
                settings.set_uint64(group, row, at.into());
                settings.set_boolean(group, current, is_current);
            });
            if let Err(error) = written {
                return self.report(&format!(
                    "Could not save the place in the playlist: {error}"
                ));
            }
            stored.place = now.place;
        }
        self.problem.set_visible(false);
    }

    /// Say why the playlist is not stored.
    fn report(&self, problem: &str) {
        // The window may be closing.
        eprintln!("{problem}");
        self.problem.set_text(problem);
        self.problem.set_visible(true);
    }

    /// Show the new state of a file, if the playlist has it.
    pub(super) fn follow(&self, song: &Song) {
        let path = song.path();
        let has = |grid: &Grid| {
            let playlist = grid.source::<Playlist>();
            playlist.is_some_and(|playlist| playlist.contains(&path))
        };
        if self.canvas.read_grid(has) {
            self.canvas
                .update_source(|playlist: &mut Playlist| playlist.update(song));
        }
    }

    /// The song the playlist is at.
    pub(super) fn current(&self) -> Option<RecordId> {
        self.canvas
            .read_grid(|grid| grid.source::<Playlist>()?.current())
    }

    pub(super) fn first(&self) -> Option<RecordId> {
        self.canvas.read_grid(|grid| grid.record_at(0))
    }

    pub(super) fn next(&self) -> Option<RecordId> {
        self.canvas.read_grid(Playlist::next)
    }

    pub(super) fn previous(&self) -> Option<RecordId> {
        self.canvas.read_grid(Playlist::previous)
    }

    /// Be at a song, which is returned to be played.
    pub(super) fn start(&self, record: RecordId) -> Option<Song> {
        self.canvas.update_source(|playlist: &mut Playlist| {
            playlist.start(record);
            playlist.song(record).clone()
        })
    }

    /// Mark the current song as one that could not be played.
    pub(super) fn fail(&self, reason: &str) {
        self.canvas
            .update_source(|playlist: &mut Playlist| playlist.fail(reason.to_owned()));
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

/// The files that the playlist at `path` names. Other addresses are left out.
fn read(path: &Path) -> io::Result<Vec<PathBuf>> {
    let text = match fs::read_to_string(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        text => text?,
    };
    let invalid = |reason| Err(io::Error::new(io::ErrorKind::InvalidData, reason));
    if text.contains('\0') {
        // GLib cannot take it, and it is no text.
        return invalid("it is damaged");
    }
    let files = text.lines().filter(|line| !line.starts_with('#'));
    let files: Vec<_> = files
        .filter_map(|line| Some(glib::filename_from_uri(line).ok()?.0))
        .collect();
    if files.len() > MAX_ROWS as usize {
        return invalid("it has too many songs");
    }
    Ok(files)
}

fn write(path: &Path, songs: impl Iterator<Item = PathBuf>) -> Result<(), glib::Error> {
    let mut text = "#EXTM3U\n".to_owned();
    for song in songs {
        // An address names any file, also one whose name is not Unicode or has several lines.
        text.push_str(&glib::filename_to_uri(song, None)?);
        text.push('\n');
    }
    if let Some(folder) = path.parent() {
        // Writing says what is wrong if this fails.
        let _ = fs::create_dir_all(folder);
    }
    glib::file_set_contents(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    use super::*;

    #[test]
    fn long_playlists_have_hours() {
        let lengths = [0, 3599, 3600, 90_061].map(length);
        assert_eq!(lengths, ["0:00", "59:59", "1:00:00", "25:01:01"]);
    }

    #[test]
    fn stored_songs_are_read_again_whatever_their_names() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data/playlist.m3u8");
        assert_eq!(read(&file).unwrap(), [""; 0].map(PathBuf::from));
        let names: [&[u8]; 4] = [b"a b.flac", b"#1\n50%.mp3", b"\xe9.ogg", "é.ogg".as_bytes()];
        let songs = names.map(|name| Path::new("/music").join(OsStr::from_bytes(name)));
        write(&file, songs.iter().cloned()).unwrap();
        assert_eq!(read(&file).unwrap(), songs);
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            text.starts_with("#EXTM3U\nfile:///music/a%20b.flac\n"),
            "{text}"
        );
        fs::write(&file, "#EXTM3U\n#EXTINF:1,x\n\nhttp://host/a.mp3\nb.mp3\n").unwrap();
        assert_eq!(read(&file).unwrap(), [""; 0].map(PathBuf::from));
        assert!(
            read(dir.path()).is_err(),
            "what cannot be read is not an empty playlist"
        );
        let many = "file:///a\n".repeat(MAX_ROWS as usize);
        for (text, reason) in [
            ("file:///a\0.mp3\n".to_owned(), "it is damaged"),
            (many + "file:///b\n", "it has too many songs"),
        ] {
            fs::write(&file, text).unwrap();
            assert_eq!(read(&file).unwrap_err().to_string(), reason);
        }
    }
}
