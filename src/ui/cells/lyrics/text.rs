//! The text of lyrics, with the buttons that take it from a file or change all of it.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use gtk::{accessible::Property, gio, glib, prelude::*};
use media_organizer::{
    lyrics::{self, Lyrics, in_lines},
    tags::Field,
    tr,
};

/// How long to look for the file beside a song before the user can choose one.
const PATIENCE: Duration = Duration::from_secs(1);

pub(in crate::ui) struct Text {
    /// It is insensitive while another text is on its way.
    pub(in crate::ui) view: gtk::TextView,
    pub(in crate::ui) from_file: gtk::Button,
    /// Takes the times out of the text.
    pub(in crate::ui) remove: gtk::Button,
    /// Says what is wrong with a file that was chosen.
    pub(in crate::ui) message: gtk::Label,
}

impl Default for Text {
    fn default() -> Self {
        let view = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            // Tab goes on to the buttons.
            .accepts_tab(false)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(10)
            .right_margin(10)
            .build();
        view.update_property(&[Property::Label(Field::Lyrics.display_name())]);
        let button = |text, tip| {
            gtk::Button::builder()
                .label(text)
                .use_underline(true)
                .tooltip_text(tip)
                .build()
        };
        let from_file = button(
            tr!("Open _File"),
            tr!("Take the text of an .lrc or .txt file"),
        );
        view.bind_property("sensitive", &from_file, "sensitive")
            .build();
        Self {
            view,
            from_file,
            remove: button(
                tr!("_Remove Times"),
                tr!("Take the times such as [01:23.45] out, for players that show them"),
            ),
            message: gtk::Label::builder()
                .wrap(true)
                .xalign(0.0)
                .css_classes(["error"])
                .visible(false)
                .build(),
        }
    }
}

impl Text {
    pub(in crate::ui) fn get(&self) -> String {
        let buffer = self.view.buffer();
        let (start, end) = buffer.bounds();
        in_lines(&buffer.text(&start, &end, true)).into_owned()
    }

    /// Show a text, with the cursor before its first line.
    pub(in crate::ui) fn show(&self, text: &str) {
        let buffer = self.view.buffer();
        buffer.begin_irreversible_action();
        buffer.set_text(text);
        buffer.end_irreversible_action();
        buffer.place_cursor(&buffer.start_iter());
    }

    /// Put another text there. Ctrl+Z brings the one before back.
    pub(in crate::ui) fn replace(&self, text: &str) {
        let buffer = self.view.buffer();
        let (mut start, mut end) = buffer.bounds();
        buffer.begin_user_action();
        buffer.delete(&mut start, &mut end);
        buffer.insert(&mut end, text);
        buffer.end_user_action();
        buffer.place_cursor(&buffer.start_iter());
    }

    pub(in crate::ui) fn remove_times(&self) {
        self.replace(Lyrics::new(&self.get()).text());
    }

    /// Offer what there is to do with the text as it is now.
    pub(in crate::ui) fn update(&self) {
        self.message.set_visible(false);
        self.remove.set_sensitive(
            self.view.is_sensitive()
                && self.view.is_editable()
                && Lyrics::new(&self.get()).is_timed(),
        );
    }

    /// Keep the text as it is until another one is there, or let the user go on with it.
    pub(in crate::ui) fn wait(&self, waits: bool) {
        self.view.set_sensitive(!waits);
        self.update();
        if !waits {
            self.view.grab_focus();
        }
    }

    /// Have the user choose a file with the lyrics of `song`, and return what is in it.
    pub(in crate::ui) async fn choose(
        &self,
        window: &gtk::Window,
        song: Option<PathBuf>,
    ) -> Option<String> {
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        for (name, extensions) in [
            (tr!("Lyrics (.lrc, .txt)"), &["lrc", "txt"][..]),
            (tr!("All files"), &[]),
        ] {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some(name));
            for extension in extensions {
                filter.add_suffix(extension);
            }
            if extensions.is_empty() {
                filter.add_pattern("*");
            }
            filters.append(&filter);
        }
        let chooser = gtk::FileDialog::builder()
            .title(tr!("Open Lyrics"))
            .modal(true)
            .filters(&filters)
            .build();
        if let Some(song) = song {
            let folder = song.parent().map(gio::File::for_path);
            let beside = gio::spawn_blocking(move || lyrics::beside(&song));
            self.wait(true);
            // A share that does not answer is not waited for.
            let beside = glib::future_with_timeout(PATIENCE, beside).await;
            self.wait(false);
            match beside {
                Ok(Ok(Some(file))) => chooser.set_initial_file(Some(&gio::File::for_path(file))),
                _ => chooser.set_initial_folder(folder.as_ref()),
            }
        }
        let file = chooser.open_future(Some(window)).await;
        self.read(&file.ok()?.path()?).await
    }

    /// Return the text of a file, or say what is wrong with that.
    pub(in crate::ui) async fn read(&self, path: &Path) -> Option<String> {
        let file = path.to_owned();
        self.wait(true);
        let read = gio::spawn_blocking(move || lyrics::read(&file)).await;
        self.wait(false);
        match read.expect("reading a file does not panic") {
            Ok(text) => Some(text),
            Err(error) => {
                self.message
                    .set_text(&tr!("Could not read the file: {error}", error));
                self.message.set_visible(true);
                None
            }
        }
    }
}
