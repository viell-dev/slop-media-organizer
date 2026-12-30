//! Where new pictures come from: files that the user chooses or drops on the list, and what is on the
//! clipboard.

#[cfg(windows)]
mod windows;

use std::{fmt::Display, path::PathBuf, rc::Rc};

use gtk::{gdk, gio, glib, prelude::*};
use media_organizer::{
    tags::pictures::{LIMIT, Picture},
    tr, tr_count,
};

use super::Dialog;
use crate::ui::picture::{Preview, added};

/// The formats that files can have. Programs often offer a copied picture in both, and PNG keeps all
/// of it then.
const FORMATS: [&str; 2] = ["image/png", "image/jpeg"];

/// New pictures that are still to be read.
pub(super) enum New {
    Files(Vec<PathBuf>),
    /// The same as in a file.
    Bytes(Vec<u8>),
    /// A picture in a format that files cannot have.
    Pixels(gdk::Texture),
}

/// A new picture, or why the app cannot take it.
type Read = Result<(Picture, Preview), String>;

impl New {
    /// The files that are on this computer. `Err` says that there are only links. `None` is for what
    /// has no files at all, such as a folder inside an archive.
    fn of(files: &gdk::FileList) -> Option<Result<Self, String>> {
        let files = files.files();
        let paths: Vec<_> = files.iter().filter_map(FileExt::path).collect();
        if paths.is_empty() {
            let link = tr!(
                "This is only a link to a picture. Copy the picture itself, or save it as a file \
                 first."
            );
            return (!files.is_empty()).then(|| Err(link.to_owned()));
        }
        Some(Ok(Self::Files(paths)))
    }

    /// What is on the clipboard: files, or else a picture.
    async fn copied(clipboard: &gdk::Clipboard) -> Result<Self, String> {
        let nothing = match Self::copied_files(clipboard).await? {
            Some(Ok(files)) => return Ok(files),
            // There can be a picture too.
            Some(Err(reason)) => reason,
            None => tr!("There is no picture on the clipboard.").to_owned(),
        };
        let formats = clipboard.formats().union_deserialize_types();
        let mut known = FORMATS.into_iter();
        if let Some(format) = known.find(|format| formats.contain_mime_type(format)) {
            let stream = clipboard.read_future(&[format], glib::Priority::DEFAULT);
            let (stream, _) = stream.await.map_err(failed)?;
            return Ok(Self::Bytes(bytes(&stream).await.map_err(failed)?));
        }
        if formats.contains_type(gdk::Texture::static_type()) {
            let texture = clipboard.read_texture_future().await.map_err(failed)?;
            return texture.map(Self::Pixels).ok_or(nothing);
        }
        Err(nothing)
    }

    /// The files on the clipboard, the same as [`of`](Self::of) a list.
    async fn copied_files(
        clipboard: &gdk::Clipboard,
    ) -> Result<Option<Result<Self, String>>, String> {
        // GTK sees the files of other programs there, but has no code to read them.
        #[cfg(windows)]
        if !clipboard.is_local() {
            let paths = gio::spawn_blocking(windows::copied_files).await;
            let paths = paths.expect("reading the clipboard does not panic");
            let paths = paths.map_err(|error| failed(error.message()))?;
            return Ok((!paths.is_empty()).then(|| Ok(Self::Files(paths))));
        }
        let kind = gdk::FileList::static_type();
        let formats = clipboard.formats().union_deserialize_types();
        if !formats.contains_type(kind) {
            return Ok(None);
        }
        let files = clipboard.read_value_future(kind, glib::Priority::DEFAULT);
        let files = files.await.map_err(failed)?.get::<gdk::FileList>();
        Ok(files.ok().and_then(|files| Self::of(&files)))
    }

    fn read(self) -> Vec<Read> {
        match self {
            Self::Files(paths) => {
                let is_one = paths.len() == 1;
                let read = |path: PathBuf| {
                    let read = if path.is_dir() {
                        Err(tr!("You can only add picture files, not a folder.").to_owned())
                    } else {
                        added(Picture::open(&path))
                    };
                    if is_one {
                        return read;
                    }
                    let name = path.file_name().unwrap_or_default().display();
                    read.map_err(|reason| format!("{name}: {reason}"))
                };
                paths.into_iter().map(read).collect()
            }
            Self::Bytes(bytes) => vec![added(Picture::with(&bytes))],
            Self::Pixels(texture) => vec![added(Picture::with(&texture.save_to_png_bytes()))],
        }
    }
}

fn failed(error: impl Display) -> String {
    let error = error.to_string();
    tr!(
        "Cannot read the clipboard: {error}.",
        error = error.trim_end_matches('.')
    )
}

/// Read a picture to the end, or as far as the app needs to know that it is too large.
async fn bytes(stream: &gio::InputStream) -> Result<Vec<u8>, glib::Error> {
    let mut bytes = Vec::new();
    while bytes.len() <= LIMIT {
        let part = stream.read_bytes_future(1 << 20, glib::Priority::DEFAULT);
        let part = part.await?;
        if part.is_empty() {
            break;
        }
        bytes.extend_from_slice(&part);
    }
    Ok(bytes)
}

impl Dialog {
    /// Take files that are dropped on the list, and what the user pastes.
    pub(super) fn connect_new(self: &Rc<Self>) {
        self.drops.connect_drop(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            #[upgrade_or]
            false,
            move |_, files, _, _| {
                let files = files.get::<gdk::FileList>().ok();
                let new = files.and_then(|files| New::of(&files));
                let is_taken = new.is_some();
                if let Some(new) = new {
                    glib::spawn_future_local(async move { dialog.take(new, None).await });
                }
                is_taken
            }
        ));
        self.buttons.paste.connect_clicked(glib::clone!(
            #[weak(rename_to = dialog)]
            self,
            move |_| {
                glib::spawn_future_local(async move { dialog.paste().await });
            }
        ));
        let keys = gtk::ShortcutController::new();
        let paste = self.buttons.paste.downgrade();
        keys.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string("<Control>v|<Shift>Insert"),
            Some(gtk::CallbackAction::new(move |_, _| {
                if let Some(paste) = paste.upgrade().filter(WidgetExt::is_sensitive) {
                    paste.emit_clicked();
                }
                glib::Propagation::Stop
            })),
        ));
        // An entry gets the keys first, and pastes a text.
        if let Some(window) = self.window.upgrade() {
            window.add_controller(keys);
        }
    }

    async fn paste(&self) {
        if let Some(window) = self.window.upgrade() {
            self.wait();
            let new = New::copied(&window.clipboard()).await;
            self.take(new, None).await;
        }
    }

    fn wait(&self) {
        self.message.set_text(tr!("Reading the picture…"));
        self.set_busy(true);
    }

    /// Give the files new pictures, or put one in place of that in a row.
    pub(super) async fn take(&self, new: Result<New, String>, row: Option<usize>) {
        self.wait();
        let read = match new {
            Ok(new) => gio::spawn_blocking(move || new.read())
                .await
                .expect("reading a picture does not panic"),
            Err(reason) => vec![Err(reason)],
        };
        self.set_busy(false);
        let (total, mut left_out, mut number) = (read.len(), Vec::new(), row);
        for read in read {
            let (picture, preview) = match read {
                Ok(read) => read,
                Err(reason) => {
                    left_out.push(reason);
                    continue;
                }
            };
            self.previews.borrow_mut().insert(picture.digest(), preview);
            self.changed(|pictures| match row {
                Some(row) => pictures.replace(row, &picture),
                None => number = Some(pictures.add(&picture)),
            });
        }
        if let Some(reason) = left_out.first() {
            self.update(Some(&if total == 1 {
                reason.clone()
            } else {
                tr_count!(
                    // Translators: {reason} is a sentence about the first of these files.
                    "Left out {left_out} of {total} file. {reason}",
                    "Left out {left_out} of {total} files. {reason}",
                    total,
                    left_out = left_out.len(),
                    reason
                )
            }));
        }
        match number {
            Some(number) => self.select(number),
            None => _ = self.buttons.add.grab_focus(),
        }
    }
}
