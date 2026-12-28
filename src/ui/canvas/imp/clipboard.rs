//! Copying and pasting cells. Other programs get their text, and this one also how it is split.

use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};

use super::{Canvas, bulk::changed, lyrics::in_lines};

/// The format of cells with their splits, which is tab-separated text like the plain one. A text
/// without it is not from these cells.
const CELLS: &str = "application/x-media-organizer-cells";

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
                let cells = splits.unwrap_or_else(|| text.clone());
                let cells = glib::Bytes::from_owned(cells.into_bytes());
                let text = gdk::ContentProvider::for_value(&text.to_value());
                let cells = gdk::ContentProvider::for_bytes(CELLS, &cells);
                let content = gdk::ContentProvider::new_union(&[cells, text]);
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
            let clipboard = canvas.clipboard();
            let cells = clipboard.formats().contain_mime_type(CELLS);
            let (request, apply) = self.paste_request(cells);
            if cells {
                read_cells(&clipboard, &request, apply);
            } else {
                clipboard.read_text_async(Some(request.as_ref()), apply);
            }
        }
    }

    /// Prepare to paste what is on the clipboard, which can be `cells` that were copied here.
    pub(in crate::ui) fn paste_request(
        &self,
        cells: bool,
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
                    Ok(Some(text)) if !cells && imp.cursor_has_lines() && is_one(&text) => {
                        let text = in_lines(&text);
                        imp.run_bulk(|grid| grid.fill(text.trim_end_matches('\n')));
                    }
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

/// Whether a text of another program is a single one with several lines, such as lyrics, and does not
/// look like the cells of a spreadsheet.
fn is_one(text: &str) -> bool {
    !text.contains(['\t', '\0']) && !text.starts_with('"')
}

/// Read cells with their splits from the clipboard.
fn read_cells(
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
    let formats = [CELLS];
    clipboard.read_async(
        &formats,
        glib::Priority::DEFAULT,
        Some(request.as_ref()),
        read,
    );
}
