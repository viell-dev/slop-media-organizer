//! The page about how the app looks.

use std::rc::Rc;

use gtk::{accessible::Relation, glib, pango, prelude::*};
use media_organizer::{
    tags::Field,
    tr,
    translation::{self, Language},
};

use super::{
    super::settings::{
        Settings,
        dialog::{Category, Draft, Page, heading, note},
    },
    Appearance, Choice, ColorMode, Panel, Swatch, Theme,
};
use crate::ui::icons::Icon;

/// The lists of the example, with the song that plays and the row that is selected in each.
const SONGS: [[&str; 2]; 4] = [
    ["Glass Harbor", "Ada Fern"],
    ["Slow Tide", "Ada Fern"],
    ["Paper Lanterns", "Ada Fern"],
    ["Harbor Line", "Brass Atlas"],
];

/// The page has `restart` where the user can start the app again from it.
pub(in crate::ui) fn page(draft: &Rc<Draft>, restart: Option<&gtk::Button>) -> Page {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let first = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let theme = chooser::<Theme>(draft, |settings, theme| settings.theme = theme);
    let mode = chooser::<ColorMode>(draft, |settings, mode| settings.mode = mode);
    first.append(&labelled(tr!("_Theme"), &theme));
    first.append(&labelled(tr!("Color _mode"), &mode));
    let controls = gtk::CheckButton::builder()
        .label(tr!("Show _window controls"))
        .use_underline(true)
        .tooltip_text(tr!(
            "The buttons in the title bar of the main window, such as Close"
        ))
        .valign(gtk::Align::End)
        .build();
    controls.connect_toggled(glib::clone!(
        #[strong]
        draft,
        move |check| draft.change(|settings| settings.appearance.show_controls(check.is_active()))
    ));
    first.append(&controls);
    content.append(&first);

    let (language, available) = language_row(draft, restart, &content);

    let title = heading(tr!("Panel colors"));
    title.set_margin_top(6);
    content.append(&title);
    let about = note(tr!(
        "Each color comes with shades for rows, selections and icons. The Media Organizer theme \
         uses them."
    ));
    content.append(&about);
    let row = gtk::Box::builder().spacing(12).homogeneous(true).build();
    let swatches = Panel::ALL.map(|panel| {
        let choice = chooser::<Swatch>(draft, move |settings, swatch| {
            settings.set_swatch(panel, swatch);
        });
        choice.set_factory(Some(&chips()));
        choice.update_relation(&[Relation::DescribedBy(&[about.upcast_ref()])]);
        row.append(&labelled(panel.name(), &choice));
        choice
    });
    content.append(&row);
    let title = heading(tr!("Example"));
    title.set_margin_top(6);
    content.append(&title);
    content.append(&example());

    let show = glib::clone!(
        #[weak]
        draft,
        #[weak]
        row,
        move || {
            let appearance = draft.read(|settings| settings.appearance);
            let selected = available
                .iter()
                .position(|&item| Some(item) == appearance.language);
            language.set_selected(selected.map_or(0, |i| u32::try_from(i + 1).unwrap()));
            select(&theme, appearance.theme);
            select(&mode, appearance.mode);
            controls.set_active(appearance.shows_controls());
            for (panel, choice) in Panel::ALL.into_iter().zip(&swatches) {
                select(choice, appearance.swatch(panel));
            }
            row.set_sensitive(appearance.theme == Theme::Own);
        }
    );
    draft.connect_changed(glib::clone!(
        #[weak]
        row,
        move |settings| row.set_sensitive(settings.appearance.theme == Theme::Own)
    ));
    Page {
        category: Category::Views,
        key: "appearance",
        name: tr!("Appearance"),
        content,
        show: Box::new(show),
        reset: Box::new(|settings| settings.appearance = Appearance::default()),
    }
}

/// Keep the system choice first. Select and restore the other rows in the same display order. The
/// `restart` button is there while the chosen language is not the one that the app is in.
fn language_row(
    draft: &Rc<Draft>,
    restart: Option<&gtk::Button>,
    content: &gtk::Box,
) -> (gtk::DropDown, Vec<Language>) {
    let available = Language::sorted();
    let labels: Vec<_> = available.iter().map(|language| language.label()).collect();
    let languages: Vec<_> = std::iter::once(tr!("System language"))
        .chain(labels.iter().map(AsRef::as_ref))
        .collect();
    let language = gtk::DropDown::from_strings(&languages);
    language.connect_selected_notify(glib::clone!(
        #[strong]
        draft,
        #[strong]
        available,
        move |list| {
            let choice = list
                .selected()
                .checked_sub(1)
                .and_then(|index| available.get(index as usize))
                .copied();
            draft.change(|settings| settings.appearance.language = choice);
        }
    ));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.set_visible(Language::ALL.len() > 1);
    row.append(&labelled(tr!("_Language"), &language));
    let later = note(tr!("Takes effect the next time the app starts."));
    later.set_hexpand(true);
    later.set_valign(gtk::Align::End);
    later.set_margin_bottom(7);
    language.update_relation(&[Relation::DescribedBy(&[later.upcast_ref()])]);
    row.append(&later);
    if let Some(restart) = restart {
        restart.set_valign(gtk::Align::End);
        row.append(restart);
        let update = glib::clone!(
            #[weak]
            restart,
            move |settings: &Settings| {
                restart.set_visible(settings.appearance.language() != Language::running());
            }
        );
        draft.read(&update);
        draft.connect_changed(update);
    }
    content.append(&row);
    (language, available)
}

/// A list with every choice of a kind. `choose` puts the chosen one into the settings.
fn chooser<T: Choice>(
    draft: &Rc<Draft>,
    choose: impl Fn(&mut Appearance, T) + 'static,
) -> gtk::DropDown {
    let names: Vec<_> = T::ALL
        .iter()
        .map(|(.., name)| translation::find(name))
        .collect();
    let list = gtk::DropDown::from_strings(&names);
    list.connect_selected_notify(glib::clone!(
        #[strong]
        draft,
        move |list| {
            if let Some((choice, ..)) = T::ALL.get(list.selected() as usize) {
                draft.change(|settings| choose(&mut settings.appearance, *choice));
            }
        }
    ));
    list
}

/// The colors as a patch of each beside its name.
fn chips() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        line.append(&gtk::Box::builder().valign(gtk::Align::Center).build());
        line.append(&text(""));
        item.set_child(Some(&line));
    });
    factory.connect_bind(|_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().expect("list item");
        let line = item.child().expect("patch and name");
        let label = line.last_child().and_downcast::<gtk::Label>();
        if let Some((_, key, name)) = Swatch::ALL.get(item.position() as usize) {
            label.expect("name").set_text(translation::find(name));
            let patch = line.first_child().expect("patch");
            patch.set_css_classes(&["chip", key]);
        }
    });
    factory
}

fn select<T: Choice>(list: &gtk::DropDown, choice: T) {
    let place = T::ALL.iter().position(|(known, ..)| *known == choice);
    let place = place.and_then(|place| u32::try_from(place).ok());
    list.set_selected(place.expect("every choice is listed"));
}

fn labelled(name: &str, list: &gtk::DropDown) -> gtk::Box {
    let label = gtk::Label::builder()
        .label(name)
        .use_underline(true)
        .mnemonic_widget(list)
        .xalign(0.0)
        .build();
    let labelled = gtk::Box::new(gtk::Orientation::Vertical, 4);
    labelled.append(&label);
    labelled.append(list);
    labelled
}

/// A small window with made-up songs. It has the colors of the real one, which follow the choices.
fn example() -> gtk::Box {
    let example = gtk::Box::builder()
        .spacing(1)
        .css_classes(["example"])
        .accessible_role(gtk::AccessibleRole::Presentation)
        .overflow(gtk::Overflow::Hidden)
        .build();
    let navigation = panel(Panel::Navigation);
    for (icon, name) in [
        (Icon::Collection, tr!("Entire collection")),
        (Icon::Library, tr!("My Library")),
        (Icon::Artist, Field::Artist.display_name()),
        (Icon::Album, Field::Album.display_name()),
        (Icon::Genre, Field::Genre.display_name()),
    ] {
        let line = line(if matches!(icon, Icon::Collection) {
            "navigation-selected"
        } else {
            "plain"
        });
        line.append(&icon.image());
        line.append(&text(name));
        navigation.append(&line);
    }
    let lists = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(1)
        .css_classes(["lists"])
        .hexpand(true)
        .build();
    let files = panel(Panel::Files);
    let playlist = panel(Panel::Playlist);
    for (list, rows) in [
        (
            &files,
            ["plain", "files-playing", "files-selected", "files-stripe"].as_slice(),
        ),
        (&playlist, &["plain", "playlist-selected"]),
    ] {
        list.append(&cells(
            "columns",
            "",
            "",
            [Field::Title, Field::Artist].map(Field::display_name),
        ));
        for ((class, song), number) in rows.iter().zip(SONGS).zip(1..) {
            let mark = if number == 2 { "▶" } else { "" };
            list.append(&cells(class, &number.to_string(), mark, song));
        }
        lists.append(list);
    }
    let playing = panel(Panel::NowPlaying);
    for value in ["Slow Tide", "Ada Fern", "Paper Lanterns"] {
        let line = line("plain");
        line.append(&text(value));
        playing.append(&line);
    }
    playing.set_width_request(130);
    for part in [&navigation, &lists, &playing] {
        example.append(part);
    }
    example
}

fn panel(panel: Panel) -> gtk::Box {
    let widget = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .css_classes([format!("{}-panel", panel.key())])
        .build();
    let heading = gtk::Label::builder()
        .label(panel.name())
        .css_classes(["panel-heading"])
        .xalign(0.0)
        .build();
    widget.append(&heading);
    widget
}

/// A row of a list, or the headings above it.
fn cells(class: &str, number: &str, mark: &str, values: [&str; 2]) -> gtk::Box {
    let line = line(class);
    for (value, width) in [(number, 2), (mark, 2), (values[0], 14), (values[1], 14)] {
        let value = text(value);
        value.set_width_chars(width);
        value.set_hexpand(width > 2);
        line.append(&value);
    }
    line
}

fn line(class: &str) -> gtk::Box {
    gtk::Box::builder()
        .spacing(6)
        .css_classes(["line", class])
        .build()
}

fn text(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .build()
}
