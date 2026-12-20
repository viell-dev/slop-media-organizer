//! The page about what the app does with each kind of metadata in each file format.

use std::rc::Rc;

use gtk::{accessible::Property, glib, prelude::*};
use slop_media_organizer::tags::{Format, Id3Version, Rules, Use};

use super::{
    Settings, advanced,
    dialog::{Draft, Page, heading, note},
};
use crate::ui::custom_tags::dialog::about_use;

/// What can be chosen for metadata that a save cannot write, or that does not belong in a file.
const UNWRITTEN: [Use; 4] = [Use::Read, Use::Take, Use::Remove, Use::Ignore];

/// What shows the choices that rules have.
type Show = Box<dyn Fn(&Rules)>;

impl Settings {
    fn change_rules(&mut self, change: impl FnOnce(&mut Rules)) {
        let mut rules = self.tags.rules().clone();
        change(&mut rules);
        self.tags.set_rules(rules);
    }
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&note(
        "A file can have several kinds of metadata. Here you choose for each what the app reads, \
         and what a save in the tag editor does with it. Tag Mapping has the same choice for single \
         fields.",
    ));
    let grid = gtk::Grid::builder()
        .row_spacing(6)
        .column_spacing(12)
        .build();
    let mut shows: Vec<Show> = Vec::new();
    let mut line = 0;
    for format in Format::ALL {
        for (index, (location, _)) in format.metadata().iter().enumerate() {
            let location = *location;
            let uses = if format.writes(location) {
                &Use::ALL[..]
            } else {
                &UNWRITTEN
            };
            let label = format!("{} in {} files", location.title(), format.title());
            let (choice, show) = choice(
                draft,
                &label,
                uses,
                Use::title,
                move |rules| rules.of(format, location),
                move |rules, usage| rules.choose(format, location, usage),
            );
            if index == 0 {
                let name = text(format.title());
                name.set_margin_end(12);
                grid.attach(&name, 0, line, 1, 1);
            }
            grid.attach(&text(location.title()), 1, line, 1, 1);
            grid.attach(&choice, 2, line, 1, 1);
            shows.push(show);
            line += 1;
        }
    }
    let others = "Metadata that does not belong in its file format";
    let (choice, show) = choice(
        draft,
        others,
        &UNWRITTEN,
        Use::title,
        Rules::foreign,
        Rules::choose_foreign,
    );
    shows.push(show);
    let label = text(others);
    label.set_tooltip_text(Some("Such as an ID3v2 tag in a FLAC file"));
    grid.attach(&label, 0, line, 2, 1);
    grid.attach(&choice, 2, line, 1, 1);
    content.append(&grid);
    content.append(&heading("What the choices do"));
    content.append(&note(&Use::ALL.map(about_use).join("\n")));
    content.append(&note(
        "Nothing is added to metadata with Read and update, not even another tag. Such metadata can \
         be there for one purpose, such as an APE tag with nothing but ReplayGain.",
    ));
    content.append(&note(
        "The tag editor lists under Issues what is lost with a save. Where no metadata is written, \
         only the library has the tags.",
    ));

    content.append(&heading("ID3v2"));
    let (row, show) = version(draft);
    shows.push(show);
    content.append(&row);
    content.append(&note(
        "ID3v2.3 is for players that cannot read the newer version. It has no fields for some tags, \
         and no place for a date with a month but no day.",
    ));
    let show = glib::clone!(
        #[weak]
        draft,
        move || {
            let rules = draft.read(|settings| settings.tags.rules().clone());
            for show in &shows {
                show(&rules);
            }
        }
    );
    Page {
        category: advanced::CATEGORY,
        name: "Metadata in Files",
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.tags.set_rules(Rules::default())),
    }
}

/// The choice of the version of `ID3v2`, with its name before it.
fn version(draft: &Rc<Draft>) -> (gtk::Box, Show) {
    let name = "Version that a save writes";
    let (choice, show) = choice(
        draft,
        name,
        &Id3Version::ALL,
        Id3Version::title,
        |rules| rules.id3,
        |rules, version| rules.id3 = version,
    );
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let name = text(name);
    name.set_hexpand(true);
    row.append(&name);
    row.append(&choice);
    (row, show)
}

/// A choice between `options`, called `label` by assistive technology, and what shows the one that
/// rules have.
fn choice<T: Copy + PartialEq + 'static>(
    draft: &Rc<Draft>,
    label: &str,
    options: &'static [T],
    title: fn(T) -> &'static str,
    read: impl Fn(&Rules) -> T + 'static,
    choose: impl Fn(&mut Rules, T) + 'static,
) -> (gtk::DropDown, Show) {
    let titles: Vec<_> = options.iter().map(|option| title(*option)).collect();
    let choice = gtk::DropDown::from_strings(&titles);
    choice.set_valign(gtk::Align::Center);
    choice.update_property(&[Property::Label(label)]);
    choice.connect_selected_notify(glib::clone!(
        #[strong]
        draft,
        move |choice| {
            if let Some(option) = options.get(choice.selected() as usize) {
                draft.change(|settings| {
                    settings.change_rules(|rules| choose(rules, *option));
                });
            }
        }
    ));
    let show = glib::clone!(
        #[weak]
        choice,
        move |rules: &Rules| {
            let chosen = read(rules);
            let index = options.iter().position(|option| *option == chosen);
            let index = index.and_then(|index| u32::try_from(index).ok());
            choice.set_selected(index.unwrap_or(gtk::INVALID_LIST_POSITION));
        }
    );
    (choice, Box::new(show))
}

fn text(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .xalign(0.0)
        .build()
}
