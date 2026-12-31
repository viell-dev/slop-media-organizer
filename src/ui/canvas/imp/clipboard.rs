//! Copying and pasting cells. Other programs get their text, and this one also how it is split.

use std::rc::Rc;

use gtk::{gdk, gio, glib, prelude::*, subclass::prelude::*};
use media_organizer::{lyrics::in_lines, tr};

use super::Canvas;
use crate::ui::cells::{changed, together};

/// Cells copied in the app, with their splits and lists. The TSV can contain NULs between values.
const CELLS: &str = "application/x-media-organizer-cells";

/// The format in which a spreadsheet says that its text consists of cells.
const PAGE: &str = "text/html";

type ClipboardText = Result<Option<String>, glib::Error>;

impl Canvas {
    pub(super) fn copy(&self) {
        if self.grid().cursor().is_some() && self.copy_range() {
            self.report(tr!("Copied active range"));
        }
    }

    /// Copy the active range, then clear the same cells, so Cut never clears what it did not copy.
    pub(super) fn cut(&self) {
        if self.copy_range() {
            self.report_bulk(|grid| {
                Ok(tr!(
                    // Translators: {changed} is a text such as “3 cells changed”.
                    "Cut active range · {changed}",
                    changed = changed(grid.clear_active_range())
                ))
            });
        }
    }

    /// Put the active range on the clipboard, or say why it cannot be.
    fn copy_range(&self) -> bool {
        let grid = self.grid();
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
            let has = |format| clipboard.formats().contain_mime_type(format);
            let (request, apply) = self.paste_request();
            if has(CELLS) {
                read(&clipboard, CELLS, &request, |text| apply(text, true));
            } else if self.cursor_has_lines() && has(PAGE) {
                let (from, cancel) = (clipboard.clone(), Rc::clone(&request));
                read(&clipboard, PAGE, &request, move |page| {
                    let cells = matches!(page, Ok(Some(page)) if has_table(&page));
                    from.read_text_async(Some(cancel.as_ref()), move |text| {
                        apply(text.map(|t| t.map(Into::into)), cells);
                    });
                });
            } else {
                clipboard.read_text_async(Some(request.as_ref()), move |text| {
                    apply(text.map(|t| t.map(Into::into)), false);
                });
            }
        }
    }

    /// Prepare to paste what is on the clipboard, and whether that is known to be cells.
    pub(in crate::ui) fn paste_request(
        &self,
    ) -> (
        Rc<gio::Cancellable>,
        impl FnOnce(ClipboardText, bool) + use<>,
    ) {
        let canvas = self.obj().downgrade();
        let generation = self.cells.generation();
        let selection = self.grid().selection_for_paste();
        let request = Rc::clone(&self.paste_reads.borrow());
        let apply = {
            let request = Rc::clone(&request);
            move |text: ClipboardText, cells: bool| {
                let Some(canvas) = canvas.upgrade() else {
                    return;
                };
                let imp = canvas.imp();
                if request.is_cancelled()
                    || !canvas.is_mapped()
                    || !canvas.is_sensitive()
                    || generation != imp.cells.generation()
                    || imp.editor.borrow().is_some()
                    || selection != imp.grid().selection_for_paste()
                {
                    return;
                }
                match text {
                    Ok(Some(text)) if !cells && imp.cursor_has_lines() && has_lines(&text) => {
                        let text = in_lines(&text);
                        let text = text.trim_end_matches('\n');
                        imp.run_bulk(|grid| {
                            let cells = grid.cursor().map(|cursor| together(grid, cursor));
                            let new = |now: &str| (now != text).then(|| text.to_owned());
                            grid.edit_cells(&cells.unwrap_or_default(), new)
                        });
                    }
                    Ok(Some(text)) => {
                        imp.report_bulk(|grid| {
                            let result = if cells {
                                grid.paste_cells(&text)
                            } else {
                                grid.paste(&text)
                            };
                            result.map(changed).map_err(|e| e.to_string())
                        });
                    }
                    Ok(None) => imp.report(tr!("Clipboard has no text")),
                    Err(error) => imp.report(error.to_string()),
                }
            }
        };
        (request, apply)
    }
}

/// Whether a text of another program has several lines, such as lyrics, and does not look like the
/// cells of a spreadsheet.
fn has_lines(text: &str) -> bool {
    let lines = text.trim_end_matches(['\r', '\n']);
    lines.contains(['\r', '\n']) && !text.contains(['\t', '\0']) && !text.starts_with('"')
}

/// Whether a page has a table.
fn has_table(page: &str) -> bool {
    page.to_ascii_lowercase().contains("<table")
}

/// Read a format from the clipboard that is a text.
fn read(
    clipboard: &gdk::Clipboard,
    format: &str,
    request: &Rc<gio::Cancellable>,
    apply: impl FnOnce(ClipboardText) + 'static,
) {
    let cancel = Rc::clone(request);
    let page = format == PAGE;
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
                let bytes = whole.steal_as_bytes();
                // A page can be in UTF-16, where every other byte of its tags is a NUL.
                let mut text = String::from_utf8_lossy(&bytes).into_owned();
                if page {
                    text.retain(|c| c != '\0');
                }
                apply(result.map(|_| Some(text)));
            },
        );
    };
    clipboard.read_async(
        &[format],
        glib::Priority::DEFAULT,
        Some(request.as_ref()),
        read,
    );
}
