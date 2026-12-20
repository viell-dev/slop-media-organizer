//! The page about which tags a save writes.

use std::rc::Rc;

use gtk::{glib, prelude::*};
use slop_media_organizer::tags::{Mode, TagKind, Writing};

use super::{
    Settings, advanced,
    dialog::{Draft, Page, heading, note},
};

/// The part of the settings file with how tags are written, under the first name of the page.
const GROUP: &str = "Writing";
/// Where it has the version of new `ID3v2` tags.
const NEW_ID3: &str = "new-id3";

/// The versions for new `ID3v2` tags: whether it is `ID3v2.3`, its name in the settings file and on
/// the page.
const VERSIONS: [(bool, &str, &str); 2] = [(false, "2.4", "ID3v2.4"), (true, "2.3", "ID3v2.3")];

/// What a save can do with another tag, with the names in the settings file and on the page.
const MODES: [(Mode, &str, &str); 4] = [
    (Mode::Leave, "leave", "Leave untouched"),
    (Mode::Update, "update", "Update if present"),
    (Mode::Always, "always", "Always write"),
    (Mode::Remove, "remove", "Remove"),
];

/// The other tags, with their names in the settings file and on the page.
const OTHERS: [(TagKind, &str, &str); Writing::OTHERS.len()] = [
    (TagKind::Id3v1, "id3v1", "ID3v_1 in MP3 files"),
    (TagKind::Ape, "ape", "A_PE in MP3 files with ID3v2"),
    (
        TagKind::Riff,
        "riff-info",
        "RIFF _INFO in WAV files with ID3v2",
    ),
    (
        TagKind::Aiff,
        "aiff-text",
        "AIFF _text in AIFF files with ID3v2",
    ),
];

pub(super) fn load(file: &glib::KeyFile) -> Writing {
    let text = |key| file.string(GROUP, key).unwrap_or_default();
    let mut writing = Writing::default();
    let version = text(NEW_ID3);
    let mut versions = VERSIONS.into_iter();
    writing.new_id3v23 = versions.any(|(v3, key, _)| v3 && key == version);
    for (kind, key, _) in OTHERS {
        let mode = text(key);
        if let Some((mode, ..)) = MODES.into_iter().find(|(_, key, _)| *key == mode) {
            writing.set_mode(kind, mode);
        }
    }
    writing
}

pub(super) fn store(writing: Writing, file: &glib::KeyFile) {
    let mut versions = VERSIONS.into_iter();
    let version = versions.find(|(v3, ..)| *v3 == writing.new_id3v23);
    let (_, version, _) = version.expect("both versions are there");
    file.set_string(GROUP, NEW_ID3, version);
    for (kind, key, _) in OTHERS {
        let mode = MODES
            .into_iter()
            .find(|(mode, ..)| *mode == writing.mode(kind));
        let (_, mode, _) = mode.expect("every mode is there");
        file.set_string(GROUP, key, mode);
    }
}

pub(super) fn page(draft: &Rc<Draft>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&heading("New tags"));
    let version = row(
        "_Version of new tags in MP3 files",
        &VERSIONS.map(|(.., name)| name),
    );
    content.append(&version.0);
    content.append(&note(
        "Files that have an ID3v2 tag keep its version. Only ID3v2.2 becomes ID3v2.4. ID3v2.3 is \
         for players that cannot read the newer one. It stores a single value in each field, and \
         a date as a year or a full date.",
    ));
    content.append(&heading("Other tags of a file"));
    content.append(&note(
        "A file can have tags besides the one that the tag editor shows, and some players read \
         those. Here you choose what an edit does with them.",
    ));
    let modes = OTHERS.map(|(kind, _, name)| (kind, row(name, &MODES.map(|(.., name)| name))));
    for (_, (row, _)) in &modes {
        content.append(row);
    }
    content.append(&note(
        "Update if present edits the same fields in the other tag. Always write also adds that \
         tag to the files you edit, with everything it has a place for. Remove takes the tag out \
         of the files you edit. Values that only such a tag has are listed under Issues in the tag \
         editor before you save.",
    ));

    let version = version.1;
    version.connect_selected_notify(glib::clone!(
        #[strong]
        draft,
        move |version| {
            if let Some((v3, ..)) = VERSIONS.get(version.selected() as usize) {
                draft.change(|settings| settings.writing.new_id3v23 = *v3);
            }
        }
    ));
    let modes = modes.map(|(kind, (_, choice))| (kind, choice));
    for (kind, choice) in &modes {
        let kind = *kind;
        choice.connect_selected_notify(glib::clone!(
            #[strong]
            draft,
            move |choice| {
                if let Some((mode, ..)) = MODES.get(choice.selected() as usize) {
                    draft.change(|settings| settings.writing.set_mode(kind, *mode));
                }
            }
        ));
    }
    let show = glib::clone!(
        #[weak]
        draft,
        move || {
            let writing = draft.read(|settings| settings.writing);
            let select = |choice: &gtk::DropDown, index: Option<usize>| {
                let index = index.and_then(|index| index.try_into().ok());
                choice.set_selected(index.unwrap_or_default());
            };
            let mut versions = VERSIONS.iter();
            select(
                &version,
                versions.position(|(v3, ..)| *v3 == writing.new_id3v23),
            );
            for (kind, choice) in &modes {
                let mode = writing.mode(*kind);
                select(choice, MODES.iter().position(|(other, ..)| *other == mode));
            }
        }
    );
    Page {
        category: advanced::CATEGORY,
        name: "Metadata in Files",
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.writing = Settings::default().writing),
    }
}

/// A choice with its name before it.
fn row(name: &str, choices: &[&str]) -> (gtk::Box, gtk::DropDown) {
    let choice = gtk::DropDown::from_strings(choices);
    choice.set_valign(gtk::Align::Center);
    let label = gtk::Label::builder()
        .label(name)
        .use_underline(true)
        .mnemonic_widget(&choice)
        .wrap(true)
        .hexpand(true)
        .xalign(0.0)
        .build();
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.append(&label);
    row.append(&choice);
    (row, choice)
}
