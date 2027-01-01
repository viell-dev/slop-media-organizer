//! The panel about the song that is played: its picture, what its tags say, with links to the files
//! that have the same, and its lyrics.

mod lyrics;

use std::{
    borrow::Cow,
    cell::{OnceCell, RefCell},
    rc::Rc,
};

use gtk::{glib, pango, prelude::*};
use media_organizer::{
    folder::{clock, printable_string},
    library::{Entry, Song},
    tags::{Custom, Field, SEPARATOR, Split, release},
    tr, tr_in,
};

pub(super) use self::lyrics::Place;
use self::lyrics::Words;
use super::{
    super::appearance::Panel,
    artwork::Cover,
    navigation::Browse,
    panels::{close_button, heading},
};

/// What leads to the files with the same value, by the group of the Navigation panel.
type Follow = Box<dyn Fn(Browse, &str)>;

pub(super) struct NowPlaying {
    pub(super) widget: gtk::Box,
    pub(super) cover: Cover,
    /// What there is to say while nothing was played yet.
    nothing: gtk::Label,
    details: gtk::Grid,
    pub(super) lyrics: Rc<Words>,
    /// What the details were made of, to leave them alone until that changes.
    shown: RefCell<Vec<Detail>>,
    follow: Rc<OnceCell<Follow>>,
}

/// A field of the song with its values.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Detail {
    label: &'static str,
    /// The group of the Navigation panel that has the names.
    by: Option<Browse>,
    values: Vec<Vec<Part>>,
    /// What there is to say about the values, or nothing.
    tip: String,
}

/// A part of a value. Most have a single one, and an artist that is split has several.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Part {
    Name(String),
    /// The English key follows the same link even when its label is translated.
    ReleaseType(String),
    /// What is around the names, such as `feat.`.
    Between(String),
}

/// The values of a field in their parts, without those that say nothing.
fn parts(entry: &Entry, field: Field, custom: &Custom) -> Vec<Vec<Part>> {
    let split = entry.split(field, custom);
    let Some(split) = split.as_deref().and_then(Split::new) else {
        let values = entry.values(field, custom).into_iter();
        return whole(values.map(Cow::into_owned));
    };
    let mut name = true;
    let parts = split.parts().map(|part| {
        name = !name;
        let part = part.to_owned();
        if name {
            Part::Name(part)
        } else {
            Part::Between(part)
        }
    });
    vec![parts.collect()]
}

/// The name of a song or an album with what else belongs to it: `Name - Subtitle (Version)`.
fn full_name(entry: &Entry, custom: &Custom, [name, subtitle, version]: [Field; 3]) -> String {
    let text = |field| {
        let values = (!custom.hidden(field)).then(|| entry.values(field, custom));
        values.unwrap_or_default().join(SEPARATOR).trim().to_owned()
    };
    let with = |field, before, after| match text(field) {
        text if text.is_empty() => text,
        text => format!("{before}{text}{after}"),
    };
    let (subtitle, version) = (with(subtitle, " - ", ""), with(version, " (", ")"));
    brief(&format!("{}{subtitle}{version}", text(name)))
}

/// A text of a song as labels show it. Of one that is as long as a book, that is the start, as the
/// window would stand still for the layout of the whole.
pub(super) fn brief(text: &str) -> String {
    const MOST: usize = 2000;
    let start = &text[..text.floor_char_boundary(MOST)];
    let mut shown = printable_string(start);
    if start.len() < text.len() {
        shown.push('…');
    }
    shown
}

fn whole(values: impl IntoIterator<Item = String>) -> Vec<Vec<Part>> {
    let values = values.into_iter().filter(|value| !value.trim().is_empty());
    values.map(|value| vec![Part::Name(value)]).collect()
}

/// The fields in two columns, without the tags that are hidden everywhere.
fn details(entry: &Entry, custom: &Custom, length: Option<u64>) -> [Vec<Detail>; 2] {
    // A song from a folder outside the library is not among the files that the groups have.
    let indexed = entry.is_indexed();
    let made = |label, by, field, values| {
        (!custom.hidden(field)).then(|| Detail {
            label,
            by: indexed.then_some(by),
            values,
            tip: String::new(),
        })
    };
    let tag = |label, by, field| made(label, by, field, parts(entry, field, custom));
    let named = |label, by, fields: [Field; 3]| {
        let detail = tag(label, by, fields[0])?;
        let tip = full_name(entry, custom, fields);
        Some(Detail { tip, ..detail })
    };
    let title = [Field::Title, Field::Subtitle, Field::Version];
    let album = [Field::Album, Field::AlbumSubtitle, Field::AlbumVersion];
    let year = entry.year(Field::ReleaseDate, custom);
    let year = whole(year.map(|year| year.to_string()));
    // The main one, such as Album. The others say more about it.
    let types = entry.values(Field::ReleaseType, custom);
    let types: Vec<_> = types.into_iter().map(Cow::into_owned).collect();
    let release_type = release::english_names(&types)
        .into_iter()
        .take(1)
        .filter(|text| !text.trim().is_empty())
        .map(|name| vec![Part::ReleaseType(name)])
        .collect();
    let duration = length.map(|seconds| {
        let known = seconds > 0 || entry.content.info().is_some();
        Detail {
            label: tr!("Duration"),
            by: None,
            values: whole(known.then(|| clock(seconds))),
            tip: String::new(),
        }
    });
    let columns = [
        [
            tag(Field::Artist.display_name(), Browse::Artist, Field::Artist),
            named(Field::Title.display_name(), Browse::Title, title),
            named(Field::Album.display_name(), Browse::Album, album),
            tag(
                tr_in!("tag heading", "Album Artist"),
                Browse::AlbumArtist,
                Field::AlbumArtist,
            ),
        ],
        [
            made(
                tr_in!("tag heading", "Release Year"),
                Browse::ReleaseYear,
                Field::ReleaseDate,
                year,
            ),
            duration,
            tag(Field::Genre.display_name(), Browse::Genre, Field::Genre),
            made(
                tr_in!("tag heading", "Release Type"),
                Browse::ReleaseType,
                Field::ReleaseType,
                release_type,
            ),
        ],
    ];
    columns.map(|column| column.into_iter().flatten().collect())
}

impl NowPlaying {
    pub(super) fn new() -> Self {
        let widget = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(Panel::NowPlaying.classes())
            .build();
        let name = tr!("Now Playing");
        let close = close_button(tr!("Close Now Playing"), &widget);
        widget.append(&heading(&gtk::Label::new(Some(name)), &[&close]));
        let nothing = gtk::Label::builder()
            .label(tr!("Nothing has played yet."))
            .css_classes(["dim-label"])
            .wrap(true)
            .build();
        let cover = Cover::wide();
        let details = gtk::Grid::builder()
            .column_spacing(12)
            .row_spacing(10)
            .css_classes(["card"])
            .visible(false)
            .build();
        let lyrics = Words::new();
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["cards"])
            .build();
        content.append(&nothing);
        content.append(&cover);
        content.append(&details);
        content.append(&lyrics.widget);
        let scrolled = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&content)
            .build();
        cover.leave_room_in(&scrolled);
        widget.append(&scrolled);
        Self {
            widget,
            cover,
            nothing,
            details,
            lyrics,
            shown: RefCell::default(),
            follow: Rc::default(),
        }
    }

    /// Have `follow` run for a value that was clicked.
    pub(super) fn connect_followed(&self, follow: impl Fn(Browse, &str) + 'static) {
        let first = self.follow.set(Box::new(follow)).is_ok();
        assert!(first, "only one can be told");
    }

    /// Show a song with this length in seconds. A disc menu has no duration.
    pub(super) fn show(&self, number: u64, song: &Song, custom: &Custom, length: Option<u64>) {
        self.nothing.set_visible(false);
        let entry = &song.entry;
        let columns = details(entry, custom, length);
        let now = columns.concat();
        self.details.set_visible(true);
        if self.shown.replace(now.clone()) != now {
            while let Some(field) = self.details.first_child() {
                self.details.remove(&field);
            }
            for (column, details) in (0..).zip(&columns) {
                for (row, detail) in (0..).zip(details) {
                    let field = self.field(detail);
                    // The names at the start are the longer ones.
                    field.set_hexpand(column == 0);
                    self.details.attach(&field, column, row, 1, 1);
                }
            }
        }
        let album = if custom.hidden(Field::Album) {
            String::new()
        } else {
            entry.values(Field::Album, custom).join(", ")
        };
        self.cover.name(&if album.trim().is_empty() {
            tr!("Cover").to_owned()
        } else {
            tr!("Cover of {album}", album = brief(&album))
        });
        let words = (!custom.hidden(Field::Lyrics)).then(|| entry.values(Field::Lyrics, custom));
        // A file beside a recording has lyrics for the recording as a whole.
        self.lyrics
            .show(number, song.is_file().then(|| song.path()), words);
    }

    fn field(&self, detail: &Detail) -> gtk::Box {
        let field = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let label = gtk::Label::builder()
            .label(detail.label)
            .xalign(0.0)
            .css_classes(["field-name"])
            .build();
        field.append(&label);
        for value in &detail.values {
            let value = self.value(detail.by, value);
            value.set_tooltip_text(Some(detail.tip.as_str()).filter(|tip| !tip.is_empty()));
            field.append(&value);
        }
        if detail.values.is_empty() {
            let empty = value_label();
            // Translators: Stands where the value of a tag would be.
            empty.set_text(tr!("(empty)"));
            empty.add_css_class("dim-label");
            field.append(&empty);
        }
        field
    }

    fn value(&self, by: Option<Browse>, parts: &[Part]) -> gtk::Label {
        let label = value_label();
        let mut names = Vec::new();
        let markup = parts.iter().map(|part| {
            let (text, label) = match part {
                Part::Name(text) | Part::Between(text) => (text, text.as_str()),
                Part::ReleaseType(name) => (name, release::display_name(name)),
            };
            let shown = glib::markup_escape_text(&brief(label));
            if by.is_none() || matches!(part, Part::Between(_)) {
                return shown.into();
            }
            names.push(text.clone());
            // The address only says which name it is. It leads nowhere outside the app.
            let number = names.len() - 1;
            format!("<a href=\"navigation:{number}\">{shown}</a>")
        });
        let markup: String = markup.collect();
        label.set_markup(&markup);
        if let Some(by) = by {
            let follow = Rc::clone(&self.follow);
            label.connect_activate_link(move |_, address| {
                let number = address.strip_prefix("navigation:");
                let number = number.and_then(|number| number.parse::<usize>().ok());
                let name = number.and_then(|number| names.get(number));
                if let (Some(name), Some(follow)) = (name, follow.get()) {
                    follow(by, name);
                }
                glib::Propagation::Stop
            });
        }
        label
    }
}

fn value_label() -> gtk::Label {
    gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .css_classes(["field-value"])
        .build()
}

#[cfg(test)]
impl NowPlaying {
    /// Each field in view with its values.
    pub(super) fn fields(&self) -> Vec<(&'static str, Vec<String>)> {
        let text = |parts: &Vec<Part>| {
            let parts = parts.iter();
            parts
                .map(
                    |(Part::Name(text) | Part::Between(text) | Part::ReleaseType(text))| {
                        text.as_str()
                    },
                )
                .collect()
        };
        let shown = self.shown.borrow();
        let fields = shown.iter();
        fields
            .map(|detail| (detail.label, detail.values.iter().map(text).collect()))
            .collect()
    }
}
