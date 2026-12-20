//! Copying and pasting cells. Other programs get their text, and this one also how it is split.

use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};

use super::{Canvas, bulk::changed};

/// The format of cells with their splits, which is tab-separated text like the plain one.
const SPLITS: &str = "application/x-slop-media-organizer-cells";

type ClipboardText = Result<Option<glib::GString>, glib::Error>;

impl Canvas {
    pub(super) fn copy(&self) {
        if self.grid().borrow().cursor().is_some() && self.copy_range() {
            self.report("Copied active range");
        }
    }

    /// Copy the active range, then clear the same cells, so Cut never clears what it did not copy.
    pub(super) fn cut(&self) {
        if self.copy_range() {
            self.report_bulk(|grid| {
                Ok(format!(
                    "Cut active range · {}",
                    changed(grid.clear_active_range())
                ))
            });
        }
    }

    /// Put the active range on the clipboard, or say why it cannot be.
    fn copy_range(&self) -> bool {
        let grid = self.grid().borrow();
        let copied = grid.copy().and_then(|text| Ok((text, grid.copy_splits()?)));
        match copied {
            Ok((text, splits)) => {
                let text = gdk::ContentProvider::for_value(&text.to_value());
                let content = splits.map_or_else(
                    || text.clone(),
                    |splits| {
                        let splits = glib::Bytes::from_owned(splits.into_bytes());
                        let splits = gdk::ContentProvider::for_bytes(SPLITS, &splits);
                        gdk::ContentProvider::new_union(&[splits, text.clone()])
                    },
                );
                let set = self.obj().clipboard().set_content(Some(&content));
                if let Err(error) = &set {
                    self.report(error.to_string());
                }
                set.is_ok()
            }
            Err(error) => {
                self.report(error.to_string());
                false
            }
        }
    }

    pub(in crate::ui) fn discard_pastes(&self, message: Option<&str>) {
        // Each pending callback holds a clone until it receives its clipboard result.
        if Rc::strong_count(&self.paste_reads.borrow()) > 1 {
            self.paste_reads.take().cancel();
            if let Some(message) = message {
                self.report(message);
            }
        }
    }

    pub(super) fn paste(&self) {
        let canvas = self.obj();
        if canvas.is_sensitive() && canvas.is_mapped() {
            let (request, apply) = self.paste_request();
            let clipboard = canvas.clipboard();
            if clipboard.formats().contain_mime_type(SPLITS) {
                read_splits(&clipboard, &request, apply);
            } else {
                clipboard.read_text_async(Some(request.as_ref()), apply);
            }
        }
    }

    pub(in crate::ui) fn paste_request(
        &self,
    ) -> (Rc<gio::Cancellable>, impl FnOnce(ClipboardText) + use<>) {
        let canvas = self.obj().downgrade();
        let generation = self.grid_generation.get();
        let selection = self.grid().borrow().selection_for_paste();
        let request = Rc::clone(&self.paste_reads.borrow());
        let apply = {
            let request = Rc::clone(&request);
            move |text: ClipboardText| {
                let Some(canvas) = canvas.upgrade() else {
                    return;
                };
                let imp = canvas.imp();
                if request.is_cancelled()
                    || !canvas.is_mapped()
                    || !canvas.is_sensitive()
                    || generation != imp.grid_generation.get()
                    || imp.editor.borrow().is_some()
                    || selection != imp.grid().borrow().selection_for_paste()
                {
                    return;
                }
                match text {
                    Ok(Some(text)) => {
                        imp.report_bulk(|grid| {
                            grid.paste(&text).map(changed).map_err(|e| e.to_string())
                        });
                    }
                    Ok(None) => imp.report("Clipboard has no text"),
                    Err(error) => imp.report(error.to_string()),
                }
            }
        };
        (request, apply)
    }
}

/// Read cells with their splits from the clipboard.
fn read_splits(
    clipboard: &gdk::Clipboard,
    request: &Rc<gio::Cancellable>,
    apply: impl FnOnce(ClipboardText) + 'static,
) {
    let cancel = Rc::clone(request);
    let read = move |stream: Result<(gio::InputStream, glib::GString), glib::Error>| {
        let stream = match stream {
            Ok((stream, _)) => stream,
            Err(error) => return apply(Err(error)),
        };
        let output = gio::MemoryOutputStream::new_resizable();
        let whole = output.clone();
        output.splice_async(
            &stream,
            gio::OutputStreamSpliceFlags::CLOSE_SOURCE | gio::OutputStreamSpliceFlags::CLOSE_TARGET,
            glib::Priority::DEFAULT,
            Some(cancel.as_ref()),
            move |result| {
                let text = || String::from_utf8_lossy(&whole.steal_as_bytes()).into_owned();
                apply(result.map(|_| Some(text().into())));
            },
        );
    };
    let formats = [SPLITS];
    clipboard.read_async(
        &formats,
        glib::Priority::DEFAULT,
        Some(request.as_ref()),
        read,
    );
}
