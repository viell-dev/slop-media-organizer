//! The panel about the song that is played: its picture, what its tags say, with links to the files
//! that have the same, and its lyrics.

use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
    rc::Rc,
};

use gtk::{glib, pango, prelude::*};
use slop_media_organizer::{
    folder::{clock, printable_string},
    library::{Entry, Song},
    tags::{Custom, Field, release},
};

use super::{
    artwork::Cover,
    navigation::Browse,
    panels::{close_button, heading},
};

/// What leads to the files with the same value, by the group of the navigation pane.
type Follow = Box<dyn Fn(Browse, &str)>;

pub(super) struct NowPlaying {
    pub(super) widget: gtk::Box,
    pub(super) cover: Cover,
    /// What there is to say while nothing was played yet.
    nothing: gtk::Label,
    details: gtk::Box,
    lyrics: gtk::Box,
    words: gtk::Label,
    /// What the details were made of, to leave them alone until that changes.
    shown: RefCell<Vec<Detail>>,
    follow: Rc<OnceCell<Follow>>,
}

/// A field of the song with its values.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Detail {
    label: &'static str,
    /// The group of the navigation pane that has the values.
    by: Option<Browse>,
    values: Vec<String>,
}

/// The fields in two columns.
fn details(entry: &Entry, custom: &Custom, length: u64) -> [Vec<Detail>; 2] {
    // A song from a folder outside the library is not among the files that the groups have.
    let indexed = entry.is_indexed();
    let named = |label, by, field| Detail {
        label,
        by: indexed.then_some(by),
        values: if custom.hidden(field) {
            Vec::new()
        } else {
            let names = entry.names(field, custom).into_iter();
            names.map(Cow::into_owned).collect()
        },
    };
    let plain = |label, value: Option<String>| Detail {
        label,
        by: None,
        values: value.into_iter().collect(),
    };
    let year = Some(Field::ReleaseDate)
        .filter(|&field| !custom.hidden(field))
        .and_then(|field| entry.year(field, custom))
        .map(|year| year.to_string());
    // The first one is the main one, such as Album. The others say more about it.
    let mut release_type = named("Release Type", Browse::ReleaseType, Field::ReleaseType);
    release_type.values.truncate(1);
    for kind in &mut release_type.values {
        *kind = release::name(kind);
    }
    let mut columns = [
        vec![
            named("Artist", Browse::Artist, Field::Artist),
            named("Title", Browse::Title, Field::Title),
            named("Album", Browse::Album, Field::Album),
            named("Album Artist", Browse::AlbumArtist, Field::AlbumArtist),
        ],
        vec![
            Detail {
                by: indexed.then_some(Browse::ReleaseYear),
                ..plain("Release Year", year)
            },
            plain("Duration", (length > 0).then(|| clock(length))),
            named("Genre", Browse::Genre, Field::Genre),
            release_type,
        ],
    ];
    for column in &mut columns {
        column.retain(|detail| !detail.values.is_empty());
    }
    columns
}

impl NowPlaying {
    pub(super) fn new() -> Self {
        let widget = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["now_playing-panel"])
            .build();
        let close = close_button("Now Playing", &widget);
        widget.append(&heading(&gtk::Label::new(Some("Now Playing")), &[&close]));
        let nothing = gtk::Label::builder()
            .label("Nothing was played yet.")
            .css_classes(["dim-label"])
            .wrap(true)
            .build();
        let cover = Cover::wide();
        let details = gtk::Box::builder()
            .spacing(12)
            .homogeneous(true)
            .css_classes(["card"])
            .visible(false)
            .build();
        let words = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .selectable(true)
            .focus_on_click(false)
            .build();
        let lyrics = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .css_classes(["card"])
            .visible(false)
            .build();
        let title = gtk::Label::builder()
            .label("Lyrics")
            .xalign(0.0)
            .css_classes(["card-title"])
            .build();
        lyrics.append(&title);
        lyrics.append(&words);
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["cards"])
            .build();
        content.append(&nothing);
        content.append(&cover);
        content.append(&details);
        content.append(&lyrics);
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&content)
            .build();
        widget.append(&scrolled);
        Self {
            widget,
            cover,
            nothing,
            details,
            lyrics,
            words,
            shown: RefCell::default(),
            follow: Rc::default(),
        }
    }

    /// Have `follow` run for a value that was clicked.
    pub(super) fn connect_followed(&self, follow: impl Fn(Browse, &str) + 'static) {
        let first = self.follow.set(Box::new(follow)).is_ok();
        assert!(first, "only one can be told");
    }

    /// Show a song with this length in seconds.
    pub(super) fn show(&self, song: &Song, custom: &Custom, length: u64) {
        self.nothing.set_visible(false);
        let entry = &song.entry;
        let columns = details(entry, custom, length);
        let now = columns.concat();
        self.details.set_visible(!now.is_empty());
        if self.shown.replace(now.clone()) != now {
            while let Some(column) = self.details.first_child() {
                self.details.remove(&column);
            }
            for column in columns {
                self.details.append(&self.column(&column));
            }
        }
        let words = if custom.hidden(Field::Lyrics) {
            String::new()
        } else {
            entry.values(Field::Lyrics, custom).join("\n\n")
        };
        // GTK takes a text up to the first NUL.
        let words = words.replace('\0', "\n");
        self.lyrics.set_visible(!words.trim().is_empty());
        if self.words.text() != words {
            self.words.set_text(&words);
        }
    }

    fn column(&self, details: &[Detail]) -> gtk::Box {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 8);
        for detail in details {
            let field = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let label = gtk::Label::builder()
                .label(detail.label)
                .xalign(0.0)
                .css_classes(["field-name"])
                .build();
            field.append(&label);
            for value in &detail.values {
                field.append(&self.value(detail.by, value));
            }
            column.append(&field);
        }
        column
    }

    fn value(&self, by: Option<Browse>, value: &str) -> gtk::Label {
        let label = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(pango::WrapMode::WordChar)
            .css_classes(["field-value"])
            .build();
        let text = printable_string(value);
        if let Some(by) = by {
            let text = glib::markup_escape_text(&text);
            // The address only makes it a link. It leads nowhere outside the app.
            label.set_markup(&format!("<a href=\"navigation:\">{text}</a>"));
            let follow = Rc::clone(&self.follow);
            let value = value.to_owned();
            label.connect_activate_link(move |_, _| {
                if let Some(follow) = follow.get() {
                    follow(by, &value);
                }
                glib::Propagation::Stop
            });
        } else {
            label.set_text(&text);
        }
        label
    }
}

#[cfg(test)]
impl NowPlaying {
    /// Each field in view with its values.
    pub(super) fn fields(&self) -> Vec<(&'static str, Vec<String>)> {
        let shown = self.shown.borrow();
        let fields = shown.iter();
        fields
            .map(|detail| (detail.label, detail.values.clone()))
            .collect()
    }

    pub(super) fn lyrics(&self) -> Option<String> {
        let shown = self.lyrics.is_visible();
        shown.then(|| self.words.text().into())
    }
}
