//! Reading the pictures of the files in the background.

use std::{
    collections::{HashMap, HashSet},
    num::NonZeroUsize,
    sync::{
        Mutex, PoisonError,
        mpsc::{self, Receiver, TryRecvError},
    },
};

use gtk::glib;
use media_organizer::{
    folder::{
        Loaded, Records, load,
        pictures::{Chosen, Found, UNREADABLE, read},
    },
    grid::Grid,
    tags::pictures::Digest,
    tr,
};

use crate::ui::{editor::DELIVERY_INTERVAL, picture::Preview};

/// How many files are read at a time.
const THREADS: NonZeroUsize = NonZeroUsize::new(4).unwrap();

/// What was read of a file, with the previews of pictures that no other one had before.
type Read = (Result<Found, &'static str>, Vec<(Digest, Preview)>);

/// Files whose pictures are being read. That stops with the next ones if this is dropped.
pub(super) struct Reading {
    receiver: Receiver<Loaded<Read>>,
    total: usize,
}

impl Reading {
    pub(super) fn start(grid: &Grid, chosen: &Chosen) -> Self {
        let records = grid.source::<Records>().expect("the files are in it");
        let paths = chosen.files.iter().map(|&file| records.path(file));
        let paths: Vec<_> = paths.collect();
        let total = paths.len();
        let (sender, receiver) = mpsc::channel();
        let seen = Mutex::new(HashSet::new());
        // The threads end by themselves.
        let _ = load(
            paths,
            THREADS,
            move |path| {
                let mut previews = Vec::new();
                let found = read(path, |picture, bytes| {
                    let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
                    let is_new = seen.insert(picture.digest());
                    drop(seen);
                    if is_new && let Some(preview) = Preview::of(bytes) {
                        previews.push((picture.digest(), preview));
                    }
                });
                Ok((found, previews))
            },
            move |loaded| sender.send(loaded).is_ok(),
        );
        Self { receiver, total }
    }

    /// Wait for all files. `None` if the user does not want to know any more.
    pub(super) async fn finish(
        self,
        show: impl Fn(&str),
        is_open: impl Fn() -> bool,
    ) -> Option<(Vec<Result<Found, &'static str>>, HashMap<Digest, Preview>)> {
        let mut found = vec![Err(UNREADABLE); self.total];
        let mut previews = HashMap::new();
        let mut done = 0;
        loop {
            match self.receiver.try_recv() {
                Ok(loaded) => {
                    done += 1;
                    if let Ok((pictures, new)) = loaded.result {
                        found[loaded.record.0 as usize] = pictures;
                        previews.extend(new);
                    }
                }
                Err(TryRecvError::Disconnected) => return is_open().then_some((found, previews)),
                Err(TryRecvError::Empty) => {
                    if !is_open() {
                        return None;
                    }
                    show(&tr!("Reading {done} of {total}", done, total = self.total));
                    glib::timeout_future(DELIVERY_INTERVAL).await;
                }
            }
        }
    }
}
