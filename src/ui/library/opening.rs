//! Open the files and folders that the system passes to the app.
//!
//! Of several files, Explorer starts the app once for each. All copies of it pass their file on to the
//! one with the window, with the time when they were started. They get through one after another, and
//! not quite in the order in which they were started. Here they become one list again, with one question.

use std::{
    cell::Cell,
    cmp::Ordering,
    mem,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::Duration,
};

use futures_channel::{
    mpsc::{UnboundedReceiver, UnboundedSender, unbounded},
    oneshot,
};
use gtk::{gio, glib, prelude::*};
use media_organizer::{folder, library::Song, natural, tr, tr_count};

use super::{At, Library, live, renaming::shortened};

/// How long after one copy of the app Explorer starts the next one at most.
const APART: Duration = Duration::from_secs(1);

/// How long no other file has to come until they are all there.
const QUIET: Duration = Duration::from_millis(300);

/// What the app was started with.
#[derive(Clone, Debug, Default)]
pub(in crate::ui) struct Given {
    pub(in crate::ui) paths: Vec<PathBuf>,
    /// When it was started, if the system starts it once for each file.
    pub(in crate::ui) started: Option<Duration>,
}

impl From<Vec<PathBuf>> for Given {
    fn from(paths: Vec<PathBuf>) -> Self {
        Self {
            paths,
            started: None,
        }
    }
}

/// What the system has passed to the app.
#[derive(Default)]
pub(super) struct Opening {
    /// What came before the playlist of the last time was there.
    early: Vec<Given>,
    last: Option<Together>,
}

/// Files that were opened together.
struct Together {
    more: UnboundedSender<Given>,
    /// When the first and the last copy of the app for them were started.
    started: Option<(Duration, Duration)>,
    /// Whether the question about them is open. What is opened meanwhile belongs to them too.
    asking: Rc<Cell<bool>>,
}

impl Together {
    /// Take what was opened with them. Return whether it was.
    fn take(&mut self, given: &Given) -> bool {
        let is_near = match (self.started, given.started) {
            (Some((first, last)), Some(started)) => {
                first <= started + APART && started <= last + APART
            }
            _ => false,
        };
        if !(is_near || self.asking.get()) || self.more.unbounded_send(given.clone()).is_err() {
            return false;
        }
        if let Some(started) = given.started {
            let (first, last) = self.started.unwrap_or((started, started));
            self.started = Some((first.min(started), last.max(started)));
        }
        true
    }
}

/// The files of [`Together`] that are opened next, once no other one comes any more. Returns `None` once
/// something else is opened.
async fn next(more: &mut UnboundedReceiver<Given>) -> Option<Vec<PathBuf>> {
    let mut given = more.recv().await.ok()?;
    let mut files = Vec::new();
    loop {
        let paths = given.paths.into_iter();
        files.extend(paths.map(|path| (given.started, path)));
        match glib::future_with_timeout(QUIET, more.recv()).await {
            Ok(Ok(next)) => given = next,
            _ => break,
        }
    }
    // Several from one start keep their order.
    files.sort_by_key(|(started, _)| *started);
    let is_one_each = files.is_sorted_by(|one, next| one.0 < next.0);
    let mut files: Vec<_> = files.into_iter().map(|(_, path)| path).collect();
    if is_one_each {
        begin_at_the_top(&mut files);
    }
    Some(files)
}

/// Have files that are in the order of their names, or in the opposite one, begin with the first of
/// them. Explorer begins with the one that has the focus, which is the last one after a selection with
/// Shift, and goes on at the top behind the last.
fn begin_at_the_top(files: &mut [PathBuf]) {
    let name = |at: usize| {
        let name = files[at % files.len()].file_name().unwrap_or_default();
        name.to_string_lossy()
    };
    for order in [Ordering::Less, Ordering::Greater] {
        let mut ends =
            (1..=files.len()).filter(|&at| natural::compare(&name(at - 1), &name(at)) != order);
        if let (Some(end), None) = (ends.next(), ends.next()) {
            files.rotate_left(end % files.len());
            return;
        }
    }
}

/// What to do with the playlist when files are opened.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Answer {
    Cancel,
    Keep,
    Replace,
}

impl Library {
    /// Play the files that the system passes to the app, or show the folder and add it to the library
    /// first if no library folder contains it. Return whether the window should come to the front, which
    /// it does once for files that were opened together.
    pub(super) fn open(self: &Rc<Self>, given: Given) -> bool {
        if given.paths.is_empty() {
            return true;
        }
        let has_playlist = {
            let state = self.state.borrow();
            state.ready || state.unavailable
        };
        let mut opening = self.opening.borrow_mut();
        if !has_playlist {
            opening.early.push(given);
            return opening.early.len() == 1;
        }
        if opening.last.as_mut().is_some_and(|last| last.take(&given)) {
            return false;
        }
        let (more, arrivals) = unbounded();
        let asking = Rc::new(Cell::new(false));
        glib::spawn_future_local(open(Rc::downgrade(self), arrivals, Rc::clone(&asking)));
        let started = given.started.map(|started| (started, started));
        more.unbounded_send(given).expect("they are waited for");
        opening.last = Some(Together {
            more,
            started,
            asking,
        });
        true
    }

    /// Open what came before the playlist was there.
    pub(super) fn open_early(self: &Rc<Self>) {
        let early = mem::take(&mut self.opening.borrow_mut().early);
        for given in early {
            self.open(given);
        }
    }

    async fn ask_about_playlist(&self) -> Answer {
        self.wait_for_frame().await;
        let question = gtk::AlertDialog::builder()
            .modal(true)
            .message(tr!("Replace the playlist?"))
            .detail(tr!(
                // Translators: “Keep” is the button.
                "“Keep” plays the opened files now and leaves the others after them."
            ))
            .buttons([tr!("Cancel"), tr!("Keep"), tr!("Replace")])
            .cancel_button(0)
            .default_button(1)
            .build();
        let window = self.window.upgrade();
        match question.choose_future(window.as_ref()).await {
            Ok(1) => Answer::Keep,
            Ok(2) => Answer::Replace,
            _ => Answer::Cancel,
        }
    }

    /// Wait until the window has its size. Windows only puts a message in the middle of it then.
    async fn wait_for_frame(&self) {
        let (sender, frame) = oneshot::channel();
        let sender = Cell::new(Some(sender));
        if let Some(window) = self.window.upgrade() {
            window.add_tick_callback(move |_, _| {
                if let Some(sender) = sender.take() {
                    let _ = sender.send(());
                }
                glib::ControlFlow::Break
            });
            // It is also gone if the window closes first.
            let _ = frame.await;
        }
    }

    /// Say what was not opened, and why.
    async fn say_left_out(&self, message: &str, reason: &str) {
        self.wait_for_frame().await;
        self.refuse(message, reason);
    }
}

/// What a path is that the system passes.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    /// A song or a video. It can be gone by now, or its drive away, which the player says.
    Media,
    /// Another file.
    Other,
    /// A folder, or nothing that is there now. A library folder on a drive that is away can have it.
    Folder,
}

impl Kind {
    fn of(path: &Path) -> Self {
        if path.is_dir() {
            Self::Folder
        } else if folder::is_media(path) {
            Self::Media
        } else if path.is_file() {
            Self::Other
        } else {
            Self::Folder
        }
    }
}

/// Open files as they come, until something else is opened.
async fn open(
    library: Weak<Library>,
    mut arrivals: UnboundedReceiver<Given>,
    asking: Rc<Cell<bool>>,
) {
    let mut count = 0;
    let mut played: Option<PathBuf> = None;
    let mut is_cancelled = false;
    while let Some(paths) = next(&mut arrivals).await {
        count += paths.len();
        // A share or a drive can take long to say what they are.
        let look = gio::spawn_blocking(move || {
            let kinds = paths.into_iter().map(|path| (Kind::of(&path), path));
            kinds.collect::<Vec<_>>()
        });
        let found = look.await.expect("looking at paths does not panic");
        let Some(library) = library.upgrade() else {
            return;
        };
        if count == 1
            && let [(Kind::Folder, folder)] = found.as_slice()
        {
            library.show_folder(folder.clone());
            continue;
        }
        let mut files = Vec::new();
        let mut others = Vec::new();
        for (kind, path) in found {
            match kind {
                Kind::Media => files.push(path),
                Kind::Other => others.push(path),
                Kind::Folder => {}
            }
        }
        if !files.is_empty() && !is_cancelled {
            if played.is_none() && !library.player.playlist.is_empty() {
                asking.set(true);
                let answer = library.ask_about_playlist().await;
                asking.set(false);
                match answer {
                    Answer::Cancel => is_cancelled = true,
                    Answer::Keep => {}
                    Answer::Replace => library.player.playlist.clear(),
                }
            }
            if !is_cancelled {
                let last = library.play_opened(&files, played.as_deref());
                is_cancelled = last.is_none();
                played = last;
            }
        }
        if is_cancelled {
            continue;
        }
        if !others.is_empty() {
            let message = tr_count!(
                "The app cannot play {files} file",
                "The app cannot play {files} files",
                files = others.len()
            );
            let names = others.iter().filter_map(|path| path.file_name());
            let names: Vec<_> = names.map(|name| name.display().to_string()).collect();
            library.say_left_out(&message, &shortened(&names)).await;
        } else if played.is_none() {
            library
                .say_left_out(
                    tr!("The app opens one folder at a time"),
                    tr!("To add several folders, drag them to this window."),
                )
                .await;
        }
    }
}

impl Library {
    /// Play files now, or behind the one that was `played` last of those that were opened with them.
    /// Return the last one, or nothing if the playlist has no room for them.
    fn play_opened(&self, files: &[PathBuf], played: Option<&Path>) -> Option<PathBuf> {
        let mut unknown = Vec::new();
        let songs = self.songs_of(files, &mut unknown);
        let last = songs.last().map(Song::path);
        if !self.add_to_playlist(songs, played.map_or(At::Next, At::Behind)) {
            return None;
        }
        live::read_songs(unknown, Rc::downgrade(&self.player));
        if played.is_none() {
            self.player.next();
        }
        last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(started: Option<u64>, names: &[&str]) -> Given {
        Given {
            paths: names.iter().map(PathBuf::from).collect(),
            started: started.map(Duration::from_millis),
        }
    }

    #[test]
    fn files_come_in_the_order_in_which_they_were_opened() {
        let (more, mut arrivals) = unbounded();
        let context = glib::MainContext::new();
        let mut next = || {
            let files = context.block_on(next(&mut arrivals))?;
            let names = files.iter().map(|path| path.display().to_string());
            Some(names.collect::<String>())
        };
        let send = |given| more.unbounded_send(given).unwrap();
        send(given(Some(5200), &["y"]));
        send(given(Some(5100), &["x"]));
        send(given(Some(5000), &["z"]));
        send(given(Some(5300), &["w"]));
        assert_eq!(next().as_deref(), Some("zxyw"));
        // Other systems pass all files at once.
        send(given(None, &["z", "y"]));
        assert_eq!(next().as_deref(), Some("zy"));
        drop(more);
        assert_eq!(next(), None);
    }

    #[test]
    fn files_begin_at_the_top_if_they_are_sorted_by_name() {
        for (opened, expected) in [
            ("3 1 2", "1 2 3"),
            ("9 10 11 7 8", "7 8 9 10 11"),
            ("1 2 3", "1 2 3"),
            ("2 1", "1 2"),
            ("1 3 2", "3 2 1"),
            ("3 2 1", "3 2 1"),
            ("4", "4"),
            // In another order, nobody knows which one is at the top.
            ("4 1 3 2", "4 1 3 2"),
            ("1 1 2 2", "1 1 2 2"),
        ] {
            let mut files: Vec<PathBuf> = opened.split(' ').map(PathBuf::from).collect();
            begin_at_the_top(&mut files);
            let expected: Vec<PathBuf> = expected.split(' ').map(PathBuf::from).collect();
            assert_eq!(files, expected, "{opened}");
        }
    }

    #[test]
    fn files_that_are_opened_apart_do_not_belong_together() {
        let (more, _arrivals) = unbounded();
        let first = Duration::from_millis(5000);
        let mut together = Together {
            more,
            started: Some((first, first)),
            asking: Rc::default(),
        };
        let mut take = |started| together.take(&given(started, &["a"]));
        assert!(take(Some(5900)) && take(Some(6800)) && take(Some(4100)));
        assert!(!take(Some(7900)) && !take(Some(3000)) && !take(None));
        together.asking.set(true);
        assert!(together.take(&given(Some(9000), &["a"])));
        assert!(together.take(&given(None, &["a"])));
    }
}
